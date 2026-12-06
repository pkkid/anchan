//! Settings (docs/architecture.md §8): typed keys with defaults, kept in the `settings`
//! section of the config file (`anchan.json`, see [`crate::config`]).
//!
//! - Every key Anchan knows is listed in [`KEYS`] with its type and default. Reading a key that
//!   is not stored, or whose stored value has the wrong type, gives the default.
//! - A dotted key is a path of nested objects: `snap.after_capture.copy` is
//!   `{"settings": {"snap": {"after_capture": {"copy": true}}}}`.
//! - Keys Anchan does not know (from a newer version, or added by hand) and their order survive
//!   a save. Comments cannot: JSON has none.
//! - Each change goes through [`Config::edit_section`], which re-reads the file, applies one key
//!   and writes it back atomically with the version it read. A file Anchan cannot use is never
//!   overwritten: reads fall back to the defaults and changes fail until it is fixed.

use anchan_color::Format;
use anchan_core::{Error, ErrorCode, Result};
use anchan_doc::AnnotationKind;
use anchan_doc::style::{
    ArrowStyle, HideStyle, LineStyle, NumberStyle, ShapeStyle, StrokeStyle, TextStyle,
};
use serde_json::{Map, Value, json};

use crate::config::Config;

/// The config section settings live in.
pub const SECTION: &str = "settings";

/// The longest text value a setting takes, in characters.
pub const MAX_TEXT_CHARS: usize = 4096;

/// The type of a setting and the values it accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `true` or `false`.
    Bool,
    /// One of a fixed set of words.
    Choice(&'static [&'static str]),
    /// Free text of at most [`MAX_TEXT_CHARS`] characters, with no control characters.
    Text,
    /// A whole number in `min..=max`.
    Int {
        /// The smallest value.
        min: i64,
        /// The largest value.
        max: i64,
    },
    /// Up to `max` distinct words, each from `of`, in order.
    List {
        /// The words allowed.
        of: &'static [&'static str],
        /// The most entries.
        max: usize,
    },
    /// A color in any format the color parser reads (`#3584e4`, `rgb(53, 132, 228)`, a color
    /// copied from a palette). It is stored as uppercase hex, `#RRGGBB` or `#RRGGBBAA`.
    Color,
    /// A screen position `[x, y]` with each coordinate in `min..=max`, or `null` for none.
    Point {
        /// The smallest coordinate.
        min: i64,
        /// The largest coordinate.
        max: i64,
    },
    /// An annotation tool's style: an object of that kind's style type (`anchan_doc::style`),
    /// every field given. Stored as the style serializes.
    Style(AnnotationKind),
}

/// A setting's default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefaultValue {
    /// For [`Kind::Bool`].
    Bool(bool),
    /// For [`Kind::Choice`], [`Kind::Text`] and [`Kind::Color`] (which must be uppercase hex).
    Str(&'static str),
    /// For [`Kind::Int`].
    Int(i64),
    /// For [`Kind::List`].
    List(&'static [&'static str]),
    /// `null`, for [`Kind::Point`]: no value.
    Null,
    /// For [`Kind::Style`]: the built-in style of that kind.
    Style(AnnotationKind),
}

impl DefaultValue {
    fn to_json(self) -> Value {
        match self {
            DefaultValue::Bool(b) => json!(b),
            DefaultValue::Str(s) => json!(s),
            DefaultValue::Int(n) => json!(n),
            DefaultValue::List(l) => json!(l),
            DefaultValue::Null => Value::Null,
            DefaultValue::Style(kind) => default_style(kind),
        }
    }
}

/// One setting: its dotted key, type and default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeySpec {
    /// Dotted key, also its path in the settings section (`snap.close_behaviour` is
    /// `{"snap": {"close_behaviour": ...}}`).
    pub key: &'static str,
    /// What it accepts.
    pub kind: Kind,
    /// Its value when nothing valid is stored.
    pub default: DefaultValue,
}

const STYLES: &[&str] = &["system", "light", "dark"];
const CLOSE: &[&str] = &["ask", "copy-close", "close"];
const AFTER_PICK: &[&str] = &["copy-show", "copy", "show"];
/// The copy format ids, taken from `anchan_color::Format` so settings and the color crate can
/// never disagree.
const FORMATS: &[&str] = &format_ids();

const fn format_ids() -> [&'static str; Format::ALL.len()] {
    let mut ids = [""; Format::ALL.len()];
    let mut i = 0;
    while i < ids.len() {
        ids[i] = Format::ALL[i].id();
        i += 1;
    }
    ids
}
/// The main window's sizes, as `snap.mode` and `pick.mode` store them.
pub const MODES: &[&str] = &["full", "mini"];
/// The ruler orientations, as `ruler.orientation` stores them.
pub const ORIENTATIONS: &[&str] = &["horizontal", "vertical"];
/// The ruler preset ids, as `ruler.preset` stores them.
pub const RULER_PRESETS: &[&str] = &["paper", "ink", "highlighter", "glass"];
/// How far from the origin a stored ruler position may be, in px, either way.
pub const MAX_POSITION: i64 = 65_536;

/// The Snap tools, as `snap.tool` stores them and `snap.tool.set` takes them.
pub const SNAP_TOOLS: &[&str] = &[
    "select",
    "pen",
    "highlighter",
    "line",
    "arrow",
    "rect",
    "oval",
    "text",
    "number",
    "hide",
    "crop",
    "eyedropper",
];

const fn key(key: &'static str, kind: Kind, default: DefaultValue) -> KeySpec {
    KeySpec { key, kind, default }
}

const fn style_key(key: &'static str, kind: AnnotationKind) -> KeySpec {
    KeySpec {
        key,
        kind: Kind::Style(kind),
        default: DefaultValue::Style(kind),
    }
}

/// The settings key that holds `kind`'s tool style: `snap.style.<kind>`.
pub fn style_key_of(kind: AnnotationKind) -> &'static str {
    match kind {
        AnnotationKind::Pen => "snap.style.pen",
        AnnotationKind::Highlighter => "snap.style.highlighter",
        AnnotationKind::Line => "snap.style.line",
        AnnotationKind::Arrow => "snap.style.arrow",
        AnnotationKind::Rect => "snap.style.rect",
        AnnotationKind::Oval => "snap.style.oval",
        AnnotationKind::Text => "snap.style.text",
        AnnotationKind::Number => "snap.style.number",
        AnnotationKind::Hide => "snap.style.hide",
    }
}

/// The built-in style of `kind`, as JSON.
pub fn default_style(kind: AnnotationKind) -> Value {
    let v = match kind {
        AnnotationKind::Pen => serde_json::to_value(StrokeStyle::pen()),
        AnnotationKind::Highlighter => serde_json::to_value(StrokeStyle::highlighter()),
        AnnotationKind::Line => serde_json::to_value(LineStyle::default()),
        AnnotationKind::Arrow => serde_json::to_value(ArrowStyle::default()),
        AnnotationKind::Rect | AnnotationKind::Oval => serde_json::to_value(ShapeStyle::default()),
        AnnotationKind::Text => serde_json::to_value(TextStyle::default()),
        AnnotationKind::Number => serde_json::to_value(NumberStyle::default()),
        AnnotationKind::Hide => serde_json::to_value(HideStyle::default()),
    };
    // The style types serialize to plain objects; this cannot fail.
    v.unwrap_or(Value::Null)
}

/// `value` read as a `kind` style and written back in its canonical form, or why not.
pub fn check_style(kind: AnnotationKind, value: &Value) -> std::result::Result<Value, String> {
    fn round<T: serde::de::DeserializeOwned + serde::Serialize>(
        v: &Value,
    ) -> std::result::Result<Value, String> {
        let typed: T = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        serde_json::to_value(typed).map_err(|e| e.to_string())
    }
    match kind {
        AnnotationKind::Pen | AnnotationKind::Highlighter => round::<StrokeStyle>(value),
        AnnotationKind::Line => round::<LineStyle>(value),
        AnnotationKind::Arrow => round::<ArrowStyle>(value),
        AnnotationKind::Rect | AnnotationKind::Oval => round::<ShapeStyle>(value),
        AnnotationKind::Text => round::<TextStyle>(value),
        AnnotationKind::Number => round::<NumberStyle>(value),
        AnnotationKind::Hide => round::<HideStyle>(value),
    }
}

/// Every setting, in the order docs/commands.md lists them.
pub static KEYS: &[KeySpec] = &[
    key("general.background", Kind::Bool, DefaultValue::Bool(false)),
    key("general.tray", Kind::Bool, DefaultValue::Bool(true)),
    key("general.autostart", Kind::Bool, DefaultValue::Bool(false)),
    key(
        "general.style",
        Kind::Choice(STYLES),
        DefaultValue::Str("system"),
    ),
    key(
        "snap.after_capture.copy",
        Kind::Bool,
        DefaultValue::Bool(true),
    ),
    key(
        "snap.after_capture.save",
        Kind::Bool,
        DefaultValue::Bool(false),
    ),
    key(
        "snap.after_capture.open_editor",
        Kind::Bool,
        DefaultValue::Bool(true),
    ),
    key(
        "snap.close_behaviour",
        Kind::Choice(CLOSE),
        DefaultValue::Str("ask"),
    ),
    key("snap.default_look", Kind::Text, DefaultValue::Str("")),
    key("snap.upload_command", Kind::Text, DefaultValue::Str("")),
    key("snap.colors", Kind::Text, DefaultValue::Str("")),
    key(
        "pick.after_pick",
        Kind::Choice(AFTER_PICK),
        DefaultValue::Str("copy-show"),
    ),
    key("pick.magnifier", Kind::Bool, DefaultValue::Bool(true)),
    key(
        "pick.starred_formats",
        Kind::List {
            of: FORMATS,
            max: 3,
        },
        DefaultValue::List(&["hex", "rgb", "hsl"]),
    ),
    key(
        "ruler.orientation",
        Kind::Choice(ORIENTATIONS),
        DefaultValue::Str("horizontal"),
    ),
    key(
        "ruler.length",
        Kind::Int {
            min: 16,
            max: 16384,
        },
        DefaultValue::Int(600),
    ),
    key(
        "ruler.thickness",
        Kind::Int { min: 16, max: 256 },
        DefaultValue::Int(40),
    ),
    key(
        "ruler.preset",
        Kind::Choice(RULER_PRESETS),
        DefaultValue::Str("paper"),
    ),
    // The ruler style defaults are the Paper preset (`crate::ruler::Preset::Paper`).
    key(
        "ruler.background",
        Kind::Color,
        DefaultValue::Str("#FFFFFF"),
    ),
    key(
        "ruler.foreground",
        Kind::Color,
        DefaultValue::Str("#000000"),
    ),
    key(
        "ruler.opacity",
        Kind::Int { min: 0, max: 100 },
        DefaultValue::Int(85),
    ),
    key(
        "ruler.font_size",
        Kind::Int { min: 6, max: 48 },
        DefaultValue::Int(11),
    ),
    key("ruler.lock", Kind::Bool, DefaultValue::Bool(false)),
    key("ruler.readout", Kind::Bool, DefaultValue::Bool(true)),
    key("ruler.blur", Kind::Bool, DefaultValue::Bool(false)),
    key(
        "ruler.position",
        Kind::Point {
            min: -MAX_POSITION,
            max: MAX_POSITION,
        },
        DefaultValue::Null,
    ),
    key(
        "snap.tool",
        Kind::Choice(SNAP_TOOLS),
        DefaultValue::Str("select"),
    ),
    key("snap.mode", Kind::Choice(MODES), DefaultValue::Str("full")),
    key("pick.mode", Kind::Choice(MODES), DefaultValue::Str("full")),
    style_key("snap.style.pen", AnnotationKind::Pen),
    style_key("snap.style.highlighter", AnnotationKind::Highlighter),
    style_key("snap.style.line", AnnotationKind::Line),
    style_key("snap.style.arrow", AnnotationKind::Arrow),
    style_key("snap.style.rect", AnnotationKind::Rect),
    style_key("snap.style.oval", AnnotationKind::Oval),
    style_key("snap.style.text", AnnotationKind::Text),
    style_key("snap.style.number", AnnotationKind::Number),
    style_key("snap.style.hide", AnnotationKind::Hide),
];

/// The spec for `key`, or `not_found` naming the keys in the same area.
pub fn spec(key: &str) -> Result<&'static KeySpec> {
    if let Some(spec) = KEYS.iter().find(|s| s.key == key) {
        return Ok(spec);
    }
    let area = key.split('.').next().unwrap_or("");
    let near: Vec<String> = KEYS
        .iter()
        .filter(|s| s.key.split('.').next() == Some(area))
        .map(|s| format!("`{}`", s.key))
        .collect();
    let mut message = format!("no setting `{key}`");
    if !near.is_empty() {
        message.push_str(&format!("; `{area}` has {}", near.join(", ")));
    }
    Err(Error::new(ErrorCode::NotFound, message))
}

impl KeySpec {
    /// Checks a JSON value and returns the value to store.
    fn check(&self, value: &Value) -> Result<Value> {
        let bad =
            |want: String| Error::bad_params(format!("`{}` takes {want}, got {value}", self.key));
        match self.kind {
            Kind::Bool => value
                .as_bool()
                .map(Value::from)
                .ok_or_else(|| bad("true or false".into())),
            Kind::Choice(of) => match value.as_str() {
                Some(s) if of.contains(&s) => Ok(json!(s)),
                _ => Err(bad(format!("one of {}", of.join(", ")))),
            },
            Kind::Text => match value.as_str() {
                Some(s)
                    if s.chars().count() <= MAX_TEXT_CHARS && !s.chars().any(char::is_control) =>
                {
                    Ok(json!(s))
                }
                _ => Err(bad(format!(
                    "text of at most {MAX_TEXT_CHARS} characters with no control characters"
                ))),
            },
            Kind::Int { min, max } => match value.as_i64() {
                Some(n) if (min..=max).contains(&n) => Ok(json!(n)),
                _ => Err(bad(format!("a whole number from {min} to {max}"))),
            },
            Kind::List { of, max } => {
                let want = || {
                    bad(format!(
                        "a list of at most {max} distinct of {}",
                        of.join(", ")
                    ))
                };
                let items = value.as_array().ok_or_else(want)?;
                if items.len() > max {
                    return Err(want());
                }
                let mut words: Vec<&str> = Vec::with_capacity(items.len());
                for item in items {
                    match item.as_str() {
                        Some(s) if of.contains(&s) && !words.contains(&s) => words.push(s),
                        _ => return Err(want()),
                    }
                }
                Ok(json!(words))
            }
            Kind::Color => {
                let want = || bad("a color, such as #3584e4 or rgb(53, 132, 228)".into());
                let text = value.as_str().ok_or_else(want)?;
                // The parser refuses text over its own size limit.
                let parsed = anchan_color::parse(text).map_err(|_| want())?;
                Ok(json!(Format::Hex.write(parsed.color)))
            }
            Kind::Point { min, max } => {
                if value.is_null() {
                    return Ok(Value::Null);
                }
                let want = || {
                    bad(format!(
                        "null or [x, y] with whole numbers from {min} to {max}"
                    ))
                };
                match value.as_array().map(Vec::as_slice) {
                    Some([x, y]) => match (x.as_i64(), y.as_i64()) {
                        (Some(x), Some(y))
                            if (min..=max).contains(&x) && (min..=max).contains(&y) =>
                        {
                            Ok(json!([x, y]))
                        }
                        _ => Err(want()),
                    },
                    _ => Err(want()),
                }
            }
            Kind::Style(kind) => {
                check_style(kind, value).map_err(|e| bad(format!("a {kind:?} style ({e})")))
            }
        }
    }

    /// What this key accepts, as JSON: `{ type, values?, min?, max? }`.
    pub fn describe(&self) -> Value {
        match self.kind {
            Kind::Bool => json!({ "type": "bool" }),
            Kind::Choice(of) => json!({ "type": "choice", "values": of }),
            Kind::Text => json!({ "type": "text", "max": MAX_TEXT_CHARS }),
            Kind::Int { min, max } => json!({ "type": "int", "min": min, "max": max }),
            Kind::List { of, max } => json!({ "type": "list", "values": of, "max": max }),
            Kind::Color => json!({ "type": "color" }),
            Kind::Point { min, max } => json!({ "type": "point", "min": min, "max": max }),
            Kind::Style(kind) => json!({ "type": "style", "kind": kind }),
        }
    }
}

/// Read access to the settings in a [`Config`].
#[derive(Debug, Clone, Copy)]
pub struct Settings<'a> {
    config: &'a Config,
}

impl<'a> Settings<'a> {
    /// The settings stored in `config`.
    pub fn of(config: &'a Config) -> Settings<'a> {
        Settings { config }
    }

    /// Why the config file cannot be used, when it cannot.
    pub fn problem(&self) -> Option<&'a str> {
        self.config.problem()
    }

    /// The current value of `key`: what is stored, or the default.
    pub fn get(&self, key: &str) -> Result<Value> {
        let spec = spec(key)?;
        Ok(current(self.section(), spec))
    }

    /// The current value of a [`Kind::Bool`] key; `false` for a key that is not one.
    pub fn get_bool(&self, key: &str) -> bool {
        self.get(key)
            .ok()
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    /// The current value of a text or choice key; empty for a key that is not one.
    pub fn get_str(&self, key: &str) -> String {
        match self.get(key) {
            Ok(Value::String(s)) => s,
            _ => String::new(),
        }
    }

    /// `{ key, value, default, is_default, accepts }` for `key`.
    pub fn entry(&self, key: &str) -> Result<Value> {
        let spec = spec(key)?;
        let stored = stored_in(self.section(), spec);
        let default = spec.default.to_json();
        Ok(json!({
            "key": spec.key,
            "is_default": stored.as_ref().is_none_or(|v| *v == default),
            "value": stored.unwrap_or_else(|| default.clone()),
            "default": default,
            "accepts": spec.describe(),
        }))
    }

    fn section(&self) -> Option<&'a Map<String, Value>> {
        self.config.section(SECTION).and_then(Value::as_object)
    }
}

/// Write access to the settings in a [`Config`]. Each change saves at once.
#[derive(Debug)]
pub struct SettingsMut<'a> {
    config: &'a mut Config,
}

impl<'a> SettingsMut<'a> {
    /// The settings stored in `config`, to change.
    pub fn of(config: &'a mut Config) -> SettingsMut<'a> {
        SettingsMut { config }
    }

    /// Read access.
    pub fn read(&self) -> Settings<'_> {
        Settings::of(self.config)
    }

    /// Stores `value` for `key` and saves. Returns the value it replaced.
    ///
    /// Bad values fail with `bad_params` and unknown keys with `not_found`, and nothing
    /// changes. A file that changed on disk is re-read first, so its other keys are kept.
    pub fn set(&mut self, key: &str, value: &Value) -> Result<Value> {
        let spec = spec(key)?;
        let new = spec.check(value)?;
        self.config.edit_section(SECTION, |section| {
            let previous = current(Some(section), spec);
            insert(section, spec, new)?;
            Ok(previous)
        })
    }

    /// Stores several values in one save, all or none. Returns the value each replaced, in
    /// order. Fails like [`SettingsMut::set`] on the first bad key or value, changing nothing.
    pub fn set_many(&mut self, values: &[(&str, Value)]) -> Result<Vec<Value>> {
        let mut checked = Vec::with_capacity(values.len());
        for (key, value) in values {
            let spec = spec(key)?;
            checked.push((spec, spec.check(value)?));
        }
        self.config.edit_section(SECTION, |section| {
            // Change a copy, so a failure partway leaves the section as it was.
            let mut next = section.clone();
            let mut previous = Vec::with_capacity(checked.len());
            for (spec, new) in checked {
                previous.push(current(Some(&next), spec));
                insert(&mut next, spec, new)?;
            }
            *section = next;
            Ok(previous)
        })
    }

    /// Stores `next(current)` for `key` and saves, reading the current value from the file in
    /// the same edit, so a change another process made meanwhile is what `next` sees. Returns
    /// the value it replaced. Fails like [`SettingsMut::set`] when `next` gives a bad value.
    pub fn update(&mut self, key: &str, next: impl FnOnce(&Value) -> Value) -> Result<Value> {
        let spec = spec(key)?;
        self.config.edit_section(SECTION, |section| {
            let previous = current(Some(section), spec);
            let new = spec.check(&next(&previous))?;
            insert(section, spec, new)?;
            Ok(previous)
        })
    }

    /// Removes `key` so it reads as its default, and saves. Returns the value it had.
    pub fn reset(&mut self, key: &str) -> Result<Value> {
        let spec = spec(key)?;
        self.config.edit_section(SECTION, |section| {
            let previous = current(Some(section), spec);
            remove(section, spec)?;
            Ok(previous)
        })
    }
}

/// The value stored for `spec` in `section`, or `None` when it does not fit the key's type.
/// Stored values are as hostile as params, so they get the same check.
fn stored_in(section: Option<&Map<String, Value>>, spec: &KeySpec) -> Option<Value> {
    lookup(section?, spec.key).and_then(|value| spec.check(value).ok())
}

/// The value `spec` has in `section`: what is stored, or the default.
fn current(section: Option<&Map<String, Value>>, spec: &KeySpec) -> Value {
    stored_in(section, spec).unwrap_or_else(|| spec.default.to_json())
}

/// Refuses to replace or remove an object at a setting's key: it may hold keys Anchan does not
/// know.
fn not_an_object(value: Option<&Value>, key: &str) -> Result<()> {
    match value {
        Some(Value::Object(_)) => Err(Error::new(
            ErrorCode::Io,
            format!("the config file has an object at `{key}`, not a value; not changing it"),
        )),
        _ => Ok(()),
    }
}

/// Whether `spec`'s value is itself an object (a style), so the object at its key is the
/// value and not a group of unknown keys.
fn holds_object(spec: &KeySpec) -> bool {
    matches!(spec.kind, Kind::Style(_))
}

fn lookup<'a>(section: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    let mut parts = key.split('.');
    let mut value = section.get(parts.next()?)?;
    for part in parts {
        value = value.as_object()?.get(part)?;
    }
    Some(value)
}

/// Sets `key` (dotted) to `value`, making objects on the way. Fails, changing nothing, when a
/// part of the path already holds something that is not an object.
fn insert(section: &mut Map<String, Value>, spec: &KeySpec, value: Value) -> Result<()> {
    let key = spec.key;
    let parts: Vec<&str> = key.split('.').collect();
    let Some((last, path)) = parts.split_last() else {
        return Err(Error::internal("empty settings key"));
    };
    // Check the whole path first so a failure leaves no empty objects behind.
    let mut at: Option<&Map<String, Value>> = Some(&*section);
    for (i, part) in path.iter().enumerate() {
        match at.and_then(|m| m.get(*part)) {
            None => at = None,
            Some(Value::Object(m)) => at = Some(m),
            Some(_) => {
                let at = parts.get(..=i).unwrap_or_default().join(".");
                return Err(Error::new(
                    ErrorCode::Io,
                    format!(
                        "the config file has a value at `settings.{at}`, not an object; \
                         cannot set `{key}`"
                    ),
                ));
            }
        }
    }
    if !holds_object(spec) {
        not_an_object(at.and_then(|m| m.get(*last)), key)?;
    }
    let mut map = section;
    for part in path {
        let entry = map
            .entry(*part)
            .or_insert_with(|| Value::Object(Map::new()));
        map = entry
            .as_object_mut()
            .ok_or_else(|| Error::internal("settings path changed while setting"))?;
    }
    match map.get_mut(*last) {
        // Replace in place so the key keeps its position.
        Some(old) => *old = value,
        None => {
            map.insert((*last).to_owned(), value);
        }
    }
    Ok(())
}

fn remove(section: &mut Map<String, Value>, spec: &KeySpec) -> Result<()> {
    let key = spec.key;
    let parts: Vec<&str> = key.split('.').collect();
    let Some((last, path)) = parts.split_last() else {
        return Ok(());
    };
    let mut map = section;
    for part in path {
        match map.get_mut(*part).and_then(Value::as_object_mut) {
            Some(m) => map = m,
            None => return Ok(()),
        }
    }
    if !holds_object(spec) {
        not_an_object(map.get(*last), key)?;
    }
    // `shift_remove` keeps the order of the keys that remain.
    map.shift_remove(*last);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use anchan_fs::testing::TempDir;
    use std::path::{Path, PathBuf};

    fn temp() -> (TempDir, PathBuf) {
        let dir = TempDir::new("m1.9-settings").unwrap();
        let path = dir.path().join("config").join("anchan.json");
        (dir, path)
    }

    /// The config at `path`, opened fresh as a new session would.
    fn open(path: &Path) -> Config {
        Config::open(path).unwrap()
    }

    fn get(config: &Config, key: &str) -> Value {
        Settings::of(config).get(key).unwrap()
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn on_disk(path: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn keys_are_unique_and_defaults_fit_their_kind() {
        for (i, spec) in KEYS.iter().enumerate() {
            assert!(
                KEYS.iter().skip(i + 1).all(|s| s.key != spec.key),
                "duplicate {}",
                spec.key
            );
            assert!(spec.key.split('.').count() >= 2, "{}", spec.key);
            let default = spec.default.to_json();
            assert!(spec.check(&default).is_ok(), "default of {}", spec.key);
        }
    }

    #[test]
    fn every_key_reads_its_default_when_nothing_is_stored() {
        let c = Config::in_memory();
        let s = Settings::of(&c);
        for spec in KEYS {
            assert_eq!(s.get(spec.key).unwrap(), spec.default.to_json());
            assert_eq!(s.entry(spec.key).unwrap()["is_default"], true);
        }
        assert_eq!(s.get("general.style").unwrap(), "system");
        assert_eq!(s.get("ruler.thickness").unwrap(), 40);
    }

    #[test]
    fn typed_getters_read_the_value_or_fall_back() {
        let mut c = Config::in_memory();
        let mut s = SettingsMut::of(&mut c);
        s.set("general.tray", &json!(false)).unwrap();
        s.set("snap.upload_command", &json!(" up ")).unwrap();
        let s = Settings::of(&c);
        assert!(!s.get_bool("general.tray"));
        assert!(s.get_bool("snap.after_capture.copy"));
        assert_eq!(s.get_str("snap.upload_command"), " up ");
        assert_eq!(s.get_str("pick.after_pick"), "copy-show");
        // The wrong type, or an unknown key, gives false or empty.
        assert!(!s.get_bool("general.style"));
        assert!(!s.get_bool("nope.nope"));
        assert_eq!(s.get_str("ruler.length"), "");
        assert_eq!(s.get_str("nope.nope"), "");
    }

    #[test]
    fn unknown_keys_are_not_found_and_name_the_area() {
        let mut c = Config::in_memory();
        let err = Settings::of(&c).get("general.nope").unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
        assert!(err.message.contains("`general.tray`"), "{}", err.message);
        let mut s = SettingsMut::of(&mut c);
        assert_eq!(
            s.set("zzz", &json!(1)).unwrap_err().code,
            ErrorCode::NotFound
        );
        assert_eq!(s.reset("").unwrap_err().code, ErrorCode::NotFound);
    }

    #[test]
    fn bad_values_are_rejected_and_change_nothing() {
        let mut c = Config::in_memory();
        let mut s = SettingsMut::of(&mut c);
        let cases = [
            ("general.tray", json!("yes")),
            ("general.tray", json!(null)),
            ("general.tray", json!(1)),
            ("general.style", json!("purple")),
            ("general.style", json!(1)),
            ("snap.upload_command", json!("a\nb")),
            ("snap.upload_command", json!("x".repeat(MAX_TEXT_CHARS + 1))),
            ("ruler.thickness", json!(15)),
            ("ruler.thickness", json!(257)),
            ("ruler.thickness", json!(40.5)),
            ("ruler.thickness", json!("40")),
            ("ruler.length", json!(u64::MAX)),
            ("pick.starred_formats", json!(["hex", "hex"])),
            ("pick.starred_formats", json!(["hex", "rgb", "hsl", "hsv"])),
            ("pick.starred_formats", json!(["css"])),
            ("pick.starred_formats", json!("hex")),
        ];
        for (key, value) in cases {
            let err = s.set(key, &value).unwrap_err();
            assert_eq!(err.code, ErrorCode::BadParams, "{key} = {value}");
            assert!(err.message.contains(key), "{}", err.message);
            assert_eq!(
                s.read().get(key).unwrap(),
                spec(key).unwrap().default.to_json()
            );
        }
        assert!(c.section(SECTION).is_none());
    }

    #[test]
    fn starred_formats_take_exactly_the_color_format_ids() {
        let Kind::List { of, .. } = spec("pick.starred_formats").unwrap().kind else {
            panic!("pick.starred_formats is not a list");
        };
        let ids: Vec<&str> = Format::ALL.iter().map(|f| f.id()).collect();
        assert_eq!(of, ids.as_slice());
        // Every id round-trips through the color crate and its serde form.
        for id in of {
            let format = Format::from_id(id).unwrap();
            assert_eq!(serde_json::to_value(format).unwrap(), json!(id));
        }
        let mut c = Config::in_memory();
        let mut s = SettingsMut::of(&mut c);
        s.set("pick.starred_formats", &json!(["rgb_percent", "rgb_unit"]))
            .unwrap();
        assert_eq!(
            s.read().get("pick.starred_formats").unwrap(),
            json!(["rgb_percent", "rgb_unit"])
        );
        for old in ["rgb-percent", "rgb-float"] {
            let err = s.set("pick.starred_formats", &json!([old])).unwrap_err();
            assert_eq!(err.code, ErrorCode::BadParams, "{old}");
        }
    }

    #[test]
    fn stored_pre_release_format_ids_read_as_the_default() {
        let (_dir, path) = temp();
        write(
            &path,
            r#"{"settings": {"pick": {"starred_formats": ["hex", "rgb-percent"]}}}"#,
        );
        assert_eq!(
            get(&open(&path), "pick.starred_formats"),
            json!(["hex", "rgb", "hsl"])
        );
    }

    #[test]
    fn set_returns_the_previous_value_and_reset_restores_the_default() {
        let mut c = Config::in_memory();
        let mut s = SettingsMut::of(&mut c);
        assert_eq!(s.set("general.style", &json!("dark")).unwrap(), "system");
        assert_eq!(s.read().get("general.style").unwrap(), "dark");
        assert_eq!(
            s.read().entry("general.style").unwrap()["is_default"],
            false
        );
        assert_eq!(s.set("general.style", &json!("light")).unwrap(), "dark");
        assert_eq!(s.reset("general.style").unwrap(), "light");
        assert_eq!(s.read().get("general.style").unwrap(), "system");
        // Resetting a key that is not stored is fine.
        assert_eq!(s.reset("general.style").unwrap(), "system");
    }

    #[test]
    fn changes_persist_across_opens() {
        let (_dir, path) = temp();
        let mut c = open(&path);
        assert!(!path.exists(), "opening must not create the file");
        let mut s = SettingsMut::of(&mut c);
        s.set("snap.close_behaviour", &json!("close")).unwrap();
        s.set("pick.starred_formats", &json!(["oklch"])).unwrap();
        s.set("ruler.length", &json!(1200)).unwrap();
        s.set("general.tray", &json!(false)).unwrap();
        s.set("snap.after_capture.save", &json!(true)).unwrap();

        let mut again = open(&path);
        assert_eq!(get(&again, "snap.close_behaviour"), "close");
        assert_eq!(get(&again, "pick.starred_formats"), json!(["oklch"]));
        assert_eq!(get(&again, "ruler.length"), 1200);
        assert_eq!(get(&again, "general.tray"), false);
        assert_eq!(get(&again, "snap.after_capture.save"), true);

        assert_eq!(
            on_disk(&path),
            json!({
                "version": 1,
                "settings": {
                    "snap": {"close_behaviour": "close", "after_capture": {"save": true}},
                    "pick": {"starred_formats": ["oklch"]},
                    "ruler": {"length": 1200},
                    "general": {"tray": false},
                },
            })
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("\n      \"close_behaviour\": \"close\",\n"),
            "{text}"
        );
        assert!(text.ends_with("}\n"), "{text}");

        SettingsMut::of(&mut again).reset("ruler.length").unwrap();
        assert_eq!(get(&open(&path), "ruler.length"), 600);
    }

    #[test]
    fn unknown_keys_and_their_order_survive_a_save() {
        let (_dir, path) = temp();
        let original = r#"{
  "future": {"mode": 3},
  "settings": {
    "general": {"style": "dark", "from_newer_anchan": [1, 2.5, "x", null]},
    "snap": {"after_capture": {"copy": false, "flash": true}},
    "plugin": {"z": 1, "a": 2}
  },
  "version": 1
}"#;
        write(&path, original);
        let mut c = open(&path);
        assert_eq!(get(&c, "general.style"), "dark");
        assert_eq!(get(&c, "snap.after_capture.copy"), false);

        let mut s = SettingsMut::of(&mut c);
        s.set("general.style", &json!("light")).unwrap();
        s.set("snap.after_capture.save", &json!(true)).unwrap();
        s.reset("snap.after_capture.copy").unwrap();
        let back = on_disk(&path);
        assert_eq!(
            back,
            json!({
                "future": {"mode": 3},
                "settings": {
                    "general": {"style": "light", "from_newer_anchan": [1, 2.5, "x", null]},
                    "snap": {"after_capture": {"flash": true, "save": true}},
                    "plugin": {"z": 1, "a": 2},
                },
                "version": 1,
            })
        );
        let keys = |v: &Value| -> Vec<String> { v.as_object().unwrap().keys().cloned().collect() };
        assert_eq!(keys(&back), ["future", "settings", "version"]);
        assert_eq!(keys(&back["settings"]), ["general", "snap", "plugin"]);
        assert_eq!(
            keys(&back["settings"]["general"]),
            ["style", "from_newer_anchan"]
        );
        assert_eq!(keys(&back["settings"]["plugin"]), ["z", "a"]);
    }

    #[test]
    fn the_retired_remember_default_key_is_unknown_but_kept() {
        // Anchan before "Save as default" stored a `snap.remember_default` switch. An old file
        // still loads, its tool styles still read, and the old key stays as it was.
        let (_dir, path) = temp();
        write(
            &path,
            r#"{"settings": {"snap": {"remember_default": false, "style": {"rect": {"color": {"r": 0, "g": 0, "b": 1, "a": 1}, "width": 9, "dash": "solid", "fill": null, "radius": 0}}}}, "version": 1}"#,
        );
        let mut c = open(&path);
        assert!(spec("snap.remember_default").is_err());
        assert_eq!(get(&c, "snap.style.rect")["width"].as_f64(), Some(9.0));
        SettingsMut::of(&mut c)
            .set("snap.tool", &json!("rect"))
            .unwrap();
        let back = on_disk(&path);
        assert_eq!(back["settings"]["snap"]["remember_default"], false);
        assert_eq!(back["settings"]["snap"]["tool"], "rect");
    }

    #[test]
    fn a_sibling_section_written_by_another_writer_survives_a_settings_change() {
        let (_dir, path) = temp();
        let mut mine = open(&path);
        SettingsMut::of(&mut mine)
            .set("general.tray", &json!(false))
            .unwrap();
        // The palette store, in another process, adds its section after this session read.
        let mut theirs = open(&path);
        theirs
            .edit_section("palettes", |p| {
                p.insert("Brand".into(), json!({"colors": ["#3584e4", "#e01b24"]}));
                Ok(())
            })
            .unwrap();
        SettingsMut::of(&mut mine)
            .set("general.style", &json!("dark"))
            .unwrap();
        let back = on_disk(&path);
        assert_eq!(
            back["palettes"],
            json!({"Brand": {"colors": ["#3584e4", "#e01b24"]}})
        );
        assert_eq!(
            back["settings"]["general"],
            json!({"tray": false, "style": "dark"})
        );
    }

    #[test]
    fn stored_values_of_the_wrong_type_read_as_defaults() {
        let (_dir, path) = temp();
        write(
            &path,
            r#"{"settings": {"general": {"tray": "yes", "style": "purple"},
                "ruler": {"thickness": 9000, "length": 600.5},
                "pick": {"starred_formats": ["hex", 3]}}}"#,
        );
        let mut c = open(&path);
        assert_eq!(get(&c, "general.tray"), true);
        assert_eq!(get(&c, "general.style"), "system");
        assert_eq!(get(&c, "ruler.thickness"), 40);
        assert_eq!(get(&c, "ruler.length"), 600);
        assert_eq!(
            get(&c, "pick.starred_formats"),
            json!(["hex", "rgb", "hsl"])
        );
        // A set replaces the bad value.
        SettingsMut::of(&mut c)
            .set("general.tray", &json!(false))
            .unwrap();
        assert_eq!(get(&open(&path), "general.tray"), false);
    }

    #[test]
    fn a_settings_section_that_is_not_an_object_reads_as_defaults_and_is_kept() {
        let (_dir, path) = temp();
        write(&path, r#"{"settings": [1, 2]}"#);
        let mut c = open(&path);
        assert_eq!(get(&c, "general.style"), "system");
        let err = SettingsMut::of(&mut c)
            .set("general.style", &json!("dark"))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Io);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            r#"{"settings": [1, 2]}"#
        );
    }

    #[test]
    fn an_invalid_file_loads_as_defaults_and_is_never_overwritten() {
        let (_dir, path) = temp();
        let broken = "{\"settings\": {\"general\": {\"style\": ";
        write(&path, broken);
        let mut c = open(&path);
        assert!(
            Settings::of(&c)
                .problem()
                .unwrap()
                .contains("not valid JSON")
        );
        assert_eq!(get(&c, "general.style"), "system");
        let mut s = SettingsMut::of(&mut c);
        let err = s.set("general.style", &json!("dark")).unwrap_err();
        assert_eq!(err.code, ErrorCode::Io);
        assert!(
            err.message.contains("will not overwrite"),
            "{}",
            err.message
        );
        assert_eq!(s.reset("general.style").unwrap_err().code, ErrorCode::Io);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);

        std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        assert!(Settings::of(&open(&path)).problem().is_some());
    }

    #[test]
    fn an_edit_made_on_disk_meanwhile_is_kept() {
        let (_dir, path) = temp();
        let mut c = open(&path);
        SettingsMut::of(&mut c)
            .set("general.tray", &json!(false))
            .unwrap();
        // Another process (or a person) edits the file after this session read it.
        let mut doc = on_disk(&path);
        doc["settings"]["ruler"] = json!({"thickness": 80});
        std::fs::write(&path, serde_json::to_string(&doc).unwrap()).unwrap();
        SettingsMut::of(&mut c)
            .set("general.autostart", &json!(true))
            .unwrap();
        assert_eq!(get(&c, "ruler.thickness"), 80);
        let again = open(&path);
        assert_eq!(get(&again, "ruler.thickness"), 80);
        assert_eq!(get(&again, "general.autostart"), true);
        assert_eq!(get(&again, "general.tray"), false);
    }

    #[test]
    fn previous_is_what_was_on_disk_not_the_cached_value() {
        let (_dir, path) = temp();
        let mut c = open(&path);
        let mut s = SettingsMut::of(&mut c);
        s.set("general.style", &json!("dark")).unwrap();
        std::fs::write(&path, r#"{"settings": {"general": {"style": "light"}}}"#).unwrap();
        assert_eq!(s.set("general.style", &json!("system")).unwrap(), "light");
        std::fs::write(&path, r#"{"settings": {"general": {"style": "dark"}}}"#).unwrap();
        assert_eq!(s.reset("general.style").unwrap(), "dark");
    }

    #[test]
    fn an_object_at_a_settings_key_is_never_replaced_or_removed() {
        let (_dir, path) = temp();
        let text = r#"{"settings": {"general": {"style": {"future_option": true}}}}"#;
        write(&path, text);
        let mut c = open(&path);
        assert_eq!(get(&c, "general.style"), "system");
        let mut s = SettingsMut::of(&mut c);
        let err = s.set("general.style", &json!("dark")).unwrap_err();
        assert!(
            err.message.contains("object at `general.style`"),
            "{}",
            err.message
        );
        assert_eq!(s.reset("general.style").unwrap_err().code, ErrorCode::Io);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn a_value_where_an_object_belongs_blocks_only_that_key() {
        let (_dir, path) = temp();
        let text = r#"{"settings": {"snap": 3}}"#;
        write(&path, text);
        let mut c = open(&path);
        assert_eq!(get(&c, "snap.close_behaviour"), "ask");
        let mut s = SettingsMut::of(&mut c);
        let err = s.set("snap.close_behaviour", &json!("close")).unwrap_err();
        assert!(err.message.contains("`settings.snap`"), "{}", err.message);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        // Resetting under it is a no-op, not an error.
        assert_eq!(s.reset("snap.close_behaviour").unwrap(), "ask");
        s.set("general.tray", &json!(false)).unwrap();
        assert_eq!(on_disk(&path)["settings"]["snap"], 3);
    }

    #[test]
    fn colors_are_parsed_and_stored_as_uppercase_hex() {
        let mut c = Config::in_memory();
        let mut s = SettingsMut::of(&mut c);
        for (text, hex) in [
            ("#3584e4", "#3584E4"),
            ("rgb(53, 132, 228)", "#3584E4"),
            (" fff ", "#FFFFFF"),
            ("rgba(0, 0, 0, 0.5)", "#00000080"),
        ] {
            s.set("ruler.background", &json!(text)).unwrap();
            assert_eq!(s.read().get("ruler.background").unwrap(), hex, "{text}");
        }
        for bad in [
            json!(""),
            json!("nope"),
            json!(3),
            json!(null),
            json!(["#fff"]),
        ] {
            let err = s.set("ruler.background", &bad).unwrap_err();
            assert_eq!(err.code, ErrorCode::BadParams, "{bad}");
            assert!(err.message.contains("ruler.background"), "{}", err.message);
        }
    }

    #[test]
    fn points_take_two_whole_numbers_in_range_or_null() {
        let mut c = Config::in_memory();
        let mut s = SettingsMut::of(&mut c);
        assert_eq!(s.read().get("ruler.position").unwrap(), Value::Null);
        assert_eq!(
            s.set("ruler.position", &json!([MAX_POSITION, -MAX_POSITION]))
                .unwrap(),
            Value::Null
        );
        assert_eq!(
            s.read().get("ruler.position").unwrap(),
            json!([MAX_POSITION, -MAX_POSITION])
        );
        assert_eq!(
            s.read().entry("ruler.position").unwrap()["is_default"],
            false
        );
        for bad in [
            json!([MAX_POSITION + 1, 0]),
            json!([0]),
            json!([0, 0, 0]),
            json!([0, 1.5]),
            json!({"x": 0, "y": 0}),
            json!(0),
        ] {
            let err = s.set("ruler.position", &bad).unwrap_err();
            assert_eq!(err.code, ErrorCode::BadParams, "{bad}");
        }
        s.set("ruler.position", &Value::Null).unwrap();
        assert_eq!(
            s.read().entry("ruler.position").unwrap()["is_default"],
            true
        );
    }

    #[test]
    fn set_many_saves_all_or_nothing() {
        let (_dir, path) = temp();
        let mut c = open(&path);
        let mut s = SettingsMut::of(&mut c);
        let previous = s
            .set_many(&[
                ("ruler.opacity", json!(50)),
                ("ruler.background", json!("#000")),
            ])
            .unwrap();
        assert_eq!(previous, vec![json!(85), json!("#FFFFFF")]);
        assert_eq!(
            on_disk(&path)["settings"]["ruler"],
            json!({"opacity": 50, "background": "#000000"})
        );
        // A bad value anywhere stores nothing.
        let err = s
            .set_many(&[("ruler.opacity", json!(60)), ("ruler.lock", json!("yes"))])
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams);
        let err = s
            .set_many(&[("ruler.opacity", json!(60)), ("ruler.nope", json!(1))])
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
        assert_eq!(get(&open(&path), "ruler.opacity"), 50);
        // So does a key the file blocks, even after an earlier key was applied.
        let text = r#"{"settings": {"ruler": {"lock": {"future": 1}}}}"#;
        write(&path, text);
        let mut c = open(&path);
        let err = SettingsMut::of(&mut c)
            .set_many(&[("ruler.opacity", json!(60)), ("ruler.lock", json!(true))])
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Io);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        // In memory too.
        let mut m = Config::in_memory();
        let mut s = SettingsMut::of(&mut m);
        s.set_many(&[("snap.upload_command", json!("x"))]).unwrap();
        assert!(
            s.set_many(&[("ruler.opacity", json!(1)), ("ruler.lock", json!(2))])
                .is_err()
        );
        assert_eq!(s.read().get("ruler.opacity").unwrap(), 85);
    }

    #[test]
    fn oversized_files_load_as_defaults_and_are_never_overwritten() {
        let (_dir, path) = temp();
        let big = format!(
            "{{\"x\": \"{}\"}}",
            "a".repeat(usize::try_from(crate::config::MAX_FILE_BYTES).unwrap())
        );
        write(&path, &big);
        let mut c = open(&path);
        assert!(Settings::of(&c).problem().unwrap().contains("larger than"));
        assert_eq!(
            SettingsMut::of(&mut c)
                .set("general.tray", &json!(false))
                .unwrap_err()
                .code,
            ErrorCode::Io
        );
    }
}
