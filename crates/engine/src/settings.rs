//! The settings store (docs/architecture.md §8): typed keys with defaults, kept in one TOML
//! file in the config dir and written only through `shade-fs`.
//!
//! - Every key Shade knows is listed in [`KEYS`] with its type and default. Reading a key that
//!   is not stored, or whose stored value has the wrong type, gives the default.
//! - The file is edited in place with `toml_edit`, so keys Shade does not know (from a newer
//!   version, or added by hand), comments and layout all survive a save.
//! - Each change re-reads the file, applies one key and writes it back atomically with the
//!   version it read, so an edit made by hand or by another Shade process is never lost.
//! - A file that is not valid TOML is never overwritten: reads fall back to the defaults and
//!   changes fail until it is fixed or moved away.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use shade_color::Format;
use shade_core::{Error, ErrorCode, Result};
use shade_fs::Version;
use toml_edit::{DocumentMut, Item, Table, TableLike};

/// The largest settings file Shade reads: 1 MiB.
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;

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
}

/// A setting's default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefaultValue {
    /// For [`Kind::Bool`].
    Bool(bool),
    /// For [`Kind::Choice`] and [`Kind::Text`].
    Str(&'static str),
    /// For [`Kind::Int`].
    Int(i64),
    /// For [`Kind::List`].
    List(&'static [&'static str]),
}

impl DefaultValue {
    fn to_json(self) -> Value {
        match self {
            DefaultValue::Bool(b) => json!(b),
            DefaultValue::Str(s) => json!(s),
            DefaultValue::Int(n) => json!(n),
            DefaultValue::List(l) => json!(l),
        }
    }
}

/// One setting: its dotted key, type and default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeySpec {
    /// Dotted key, also its path in the TOML file (`snap.close_behaviour` is
    /// `[snap] close_behaviour`).
    pub key: &'static str,
    /// What it accepts.
    pub kind: Kind,
    /// Its value when nothing valid is stored.
    pub default: DefaultValue,
}

const STYLES: &[&str] = &["system", "light", "dark"];
const CLOSE: &[&str] = &["ask", "copy-close", "close"];
const AFTER_PICK: &[&str] = &["copy-show", "copy", "show"];
/// The copy format ids, taken from `shade_color::Format` so settings and the color crate can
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
const ORIENTATIONS: &[&str] = &["horizontal", "vertical"];
const RULER_PRESETS: &[&str] = &["paper", "ink", "highlighter", "glass"];

const fn key(key: &'static str, kind: Kind, default: DefaultValue) -> KeySpec {
    KeySpec { key, kind, default }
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
    key(
        "pick.after_pick",
        Kind::Choice(AFTER_PICK),
        DefaultValue::Str("copy-show"),
    ),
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
    /// Checks a JSON value and turns it into the TOML value to store.
    fn check(&self, value: &Value) -> Result<toml_edit::Value> {
        let bad =
            |want: String| Error::bad_params(format!("`{}` takes {want}, got {value}", self.key));
        match self.kind {
            Kind::Bool => value
                .as_bool()
                .map(toml_edit::Value::from)
                .ok_or_else(|| bad("true or false".into())),
            Kind::Choice(of) => match value.as_str() {
                Some(s) if of.contains(&s) => Ok(toml_edit::Value::from(s)),
                _ => Err(bad(format!("one of {}", of.join(", ")))),
            },
            Kind::Text => match value.as_str() {
                Some(s)
                    if s.chars().count() <= MAX_TEXT_CHARS && !s.chars().any(char::is_control) =>
                {
                    Ok(toml_edit::Value::from(s))
                }
                _ => Err(bad(format!(
                    "text of at most {MAX_TEXT_CHARS} characters with no control characters"
                ))),
            },
            Kind::Int { min, max } => match value.as_i64() {
                Some(n) if (min..=max).contains(&n) => Ok(toml_edit::Value::from(n)),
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
                Ok(toml_edit::Value::Array(words.into_iter().collect()))
            }
        }
    }

    /// The stored value as JSON, or `None` when it does not fit this key's type.
    fn read_stored(&self, item: &Item) -> Option<Value> {
        let value = item.as_value()?;
        let json = match self.kind {
            Kind::Bool => json!(value.as_bool()?),
            Kind::Choice(_) | Kind::Text => json!(value.as_str()?),
            Kind::Int { .. } => json!(value.as_integer()?),
            Kind::List { .. } => {
                let words: Option<Vec<&str>> =
                    value.as_array()?.iter().map(|v| v.as_str()).collect();
                json!(words?)
            }
        };
        // Stored values are as hostile as params: re-check the range and words.
        self.check(&json).ok().map(|_| json)
    }

    /// What this key accepts, as JSON: `{ type, values?, min?, max? }`.
    pub fn describe(&self) -> Value {
        match self.kind {
            Kind::Bool => json!({ "type": "bool" }),
            Kind::Choice(of) => json!({ "type": "choice", "values": of }),
            Kind::Text => json!({ "type": "text", "max": MAX_TEXT_CHARS }),
            Kind::Int { min, max } => json!({ "type": "int", "min": min, "max": max }),
            Kind::List { of, max } => json!({ "type": "list", "values": of, "max": max }),
        }
    }
}

/// The settings of one session: backed by a TOML file, or in memory only.
#[derive(Debug, Clone)]
pub struct Settings {
    path: Option<PathBuf>,
    doc: DocumentMut,
    problem: Option<String>,
}

impl Settings {
    /// Settings that live in memory and are never saved. Every key starts at its default.
    pub fn in_memory() -> Settings {
        Settings {
            path: None,
            doc: DocumentMut::new(),
            problem: None,
        }
    }

    /// Settings stored at `path` (usually [`shade_fs::AppDirs::settings_file`]).
    ///
    /// A missing file means every key is at its default; it is created on the first change.
    /// A file that is not valid TOML loads as defaults with a [`Settings::problem`], and is
    /// never overwritten. Fails only when the file exists and cannot be read.
    pub fn open(path: impl Into<PathBuf>) -> Result<Settings> {
        let path = path.into();
        let (doc, problem) = match load(&path)? {
            (_, Ok(doc)) => (doc, None),
            (_, Err(e)) => (DocumentMut::new(), Some(e.message)),
        };
        Ok(Settings {
            path: Some(path),
            doc,
            problem,
        })
    }

    /// The file behind these settings, if any.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Why the file could not be used, when it is not valid TOML.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// The current value of `key`: what is stored, or the default.
    pub fn get(&self, key: &str) -> Result<Value> {
        let spec = spec(key)?;
        Ok(self.stored(spec).unwrap_or_else(|| spec.default.to_json()))
    }

    /// `{ key, value, default, is_default, accepts }` for `key`.
    pub fn entry(&self, key: &str) -> Result<Value> {
        let spec = spec(key)?;
        let stored = self.stored(spec);
        let default = spec.default.to_json();
        Ok(json!({
            "key": spec.key,
            "is_default": stored.as_ref().is_none_or(|v| *v == default),
            "value": stored.unwrap_or_else(|| default.clone()),
            "default": default,
            "accepts": spec.describe(),
        }))
    }

    /// Stores `value` for `key` and saves. Returns the value it replaced.
    ///
    /// Bad values fail with `bad_params` and unknown keys with `not_found`, and nothing
    /// changes. A file that changed on disk is re-read first, so its other keys are kept.
    pub fn set(&mut self, key: &str, value: &Value) -> Result<Value> {
        let spec = spec(key)?;
        let new = spec.check(value)?;
        self.edit(|doc| {
            let previous = current(doc, spec);
            insert(doc, spec.key, new)?;
            Ok(previous)
        })
    }

    /// Removes `key` from the file so it reads as its default, and saves. Returns the value it
    /// had.
    pub fn reset(&mut self, key: &str) -> Result<Value> {
        let spec = spec(key)?;
        self.edit(|doc| {
            let previous = current(doc, spec);
            remove(doc, spec.key)?;
            Ok(previous)
        })
    }

    fn stored(&self, spec: &KeySpec) -> Option<Value> {
        stored_in(&self.doc, spec)
    }

    /// Re-reads the file, applies `change` to what is on disk now and writes it back with the
    /// version read.
    fn edit<T>(&mut self, change: impl FnOnce(&mut DocumentMut) -> Result<T>) -> Result<T> {
        let Some(path) = self.path.clone() else {
            return change(&mut self.doc);
        };
        let (version, doc) = load(&path)?;
        let mut doc = doc.map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("{}; fix or move it, Shade will not overwrite it", e.message),
            )
        })?;
        let out = change(&mut doc)?;
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            shade_fs::create_dir_all(dir)?;
        }
        shade_fs::write(&path, doc.to_string().as_bytes(), &version)?;
        self.doc = doc;
        self.problem = None;
        Ok(out)
    }
}

fn stored_in(doc: &DocumentMut, spec: &KeySpec) -> Option<Value> {
    lookup(doc.as_table(), spec.key).and_then(|item| spec.read_stored(item))
}

/// The value `spec` has in `doc`: what is stored, or the default.
fn current(doc: &DocumentMut, spec: &KeySpec) -> Value {
    stored_in(doc, spec).unwrap_or_else(|| spec.default.to_json())
}

/// Refuses to replace or remove a table at a setting's key: it may hold keys Shade does not
/// know.
fn not_a_table(item: Option<&Item>, key: &str) -> Result<()> {
    match item {
        Some(item) if item.is_table_like() || item.is_array_of_tables() => Err(Error::new(
            ErrorCode::Io,
            format!("the settings file has a table at `{key}`, not a value; not changing it"),
        )),
        _ => Ok(()),
    }
}

/// Reads and parses `path`. The outer error is an unreadable file; the inner one is a file
/// that is not valid TOML.
fn load(path: &Path) -> Result<(Version, Result<DocumentMut>)> {
    let contents = match shade_fs::read_limited(path, MAX_FILE_BYTES) {
        Ok(contents) => contents,
        Err(e) if e.code == ErrorCode::NotFound => {
            return Ok((Version::Absent, Ok(DocumentMut::new())));
        }
        // Too large: treat it like any file Shade cannot use, and never overwrite it.
        Err(e) if e.code == ErrorCode::BadParams => {
            let version = shade_fs::version(path)?;
            return Ok((version, Err(Error::new(ErrorCode::Io, e.message))));
        }
        Err(e) => return Err(e),
    };
    let parsed = std::str::from_utf8(&contents.bytes)
        .map_err(|e| e.to_string())
        .and_then(|text| text.parse::<DocumentMut>().map_err(|e| e.to_string()))
        .map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("{} is not valid TOML: {}", path.display(), e.trim()),
            )
        });
    Ok((contents.version, parsed))
}

fn lookup<'a>(root: &'a Table, key: &str) -> Option<&'a Item> {
    let mut parts = key.split('.');
    let mut item = root.get(parts.next()?)?;
    for part in parts {
        item = item.as_table_like()?.get(part)?;
    }
    Some(item)
}

/// Sets `key` (dotted) to `value`, making tables on the way. Fails, changing nothing that
/// matters, when a part of the path already holds a value that is not a table.
fn insert(doc: &mut DocumentMut, key: &str, value: toml_edit::Value) -> Result<()> {
    let parts: Vec<&str> = key.split('.').collect();
    let Some((last, path)) = parts.split_last() else {
        return Err(Error::internal("empty settings key"));
    };
    let mut table: &mut dyn TableLike = doc.as_table_mut();
    for (i, part) in path.iter().enumerate() {
        if table.get(part).is_none() {
            let mut t = Table::new();
            t.set_implicit(true);
            table.insert(part, Item::Table(t));
        }
        table = table
            .get_mut(part)
            .and_then(Item::as_table_like_mut)
            .ok_or_else(|| {
                let at = parts.get(..=i).unwrap_or_default().join(".");
                Error::new(
                    ErrorCode::Io,
                    format!(
                        "the settings file has a value at `{at}`, not a table; cannot set `{key}`"
                    ),
                )
            })?;
    }
    not_a_table(table.get(last), key)?;
    match table.get_mut(last) {
        // Keep the decor (comments, spacing) of a value that is already there.
        Some(Item::Value(old)) => {
            let decor = old.decor().clone();
            *old = value;
            *old.decor_mut() = decor;
        }
        _ => {
            table.insert(last, Item::Value(value));
        }
    }
    Ok(())
}

fn remove(doc: &mut DocumentMut, key: &str) -> Result<()> {
    let parts: Vec<&str> = key.split('.').collect();
    let Some((last, path)) = parts.split_last() else {
        return Ok(());
    };
    let mut table: &mut dyn TableLike = doc.as_table_mut();
    for part in path {
        match table.get_mut(part).and_then(Item::as_table_like_mut) {
            Some(t) => table = t,
            None => return Ok(()),
        }
    }
    not_a_table(table.get(last), key)?;
    table.remove(last);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use shade_fs::testing::TempDir;

    fn temp() -> (TempDir, PathBuf) {
        let dir = TempDir::new("m1.9-settings").unwrap();
        let path = dir.path().join("config").join("settings.toml");
        (dir, path)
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
        let s = Settings::in_memory();
        for spec in KEYS {
            assert_eq!(s.get(spec.key).unwrap(), spec.default.to_json());
            assert_eq!(s.entry(spec.key).unwrap()["is_default"], true);
        }
        assert_eq!(s.get("general.style").unwrap(), "system");
        assert_eq!(s.get("ruler.thickness").unwrap(), 40);
    }

    #[test]
    fn unknown_keys_are_not_found_and_name_the_area() {
        let mut s = Settings::in_memory();
        let err = s.get("general.nope").unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
        assert!(err.message.contains("`general.tray`"), "{}", err.message);
        assert_eq!(
            s.set("zzz", &json!(1)).unwrap_err().code,
            ErrorCode::NotFound
        );
        assert_eq!(s.reset("").unwrap_err().code, ErrorCode::NotFound);
    }

    #[test]
    fn bad_values_are_rejected_and_change_nothing() {
        let mut s = Settings::in_memory();
        let cases = [
            ("general.tray", json!("yes")),
            ("general.tray", json!(null)),
            ("general.style", json!("purple")),
            ("general.style", json!(1)),
            ("snap.upload_command", json!("a\nb")),
            ("snap.upload_command", json!("x".repeat(MAX_TEXT_CHARS + 1))),
            ("ruler.thickness", json!(15)),
            ("ruler.thickness", json!(257)),
            ("ruler.thickness", json!(40.5)),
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
            assert_eq!(s.get(key).unwrap(), spec(key).unwrap().default.to_json());
        }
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
        let mut s = Settings::in_memory();
        s.set("pick.starred_formats", &json!(["rgb_percent", "rgb_unit"]))
            .unwrap();
        assert_eq!(
            s.get("pick.starred_formats").unwrap(),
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
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            "[pick]\nstarred_formats = [\"hex\", \"rgb-percent\"]\n",
        )
        .unwrap();
        let s = Settings::open(&path).unwrap();
        assert_eq!(
            s.get("pick.starred_formats").unwrap(),
            json!(["hex", "rgb", "hsl"])
        );
    }

    #[test]
    fn set_returns_the_previous_value_and_reset_restores_the_default() {
        let mut s = Settings::in_memory();
        assert_eq!(s.set("general.style", &json!("dark")).unwrap(), "system");
        assert_eq!(s.get("general.style").unwrap(), "dark");
        assert_eq!(s.entry("general.style").unwrap()["is_default"], false);
        assert_eq!(s.set("general.style", &json!("light")).unwrap(), "dark");
        assert_eq!(s.reset("general.style").unwrap(), "light");
        assert_eq!(s.get("general.style").unwrap(), "system");
        // Resetting a key that is not stored is fine.
        assert_eq!(s.reset("general.style").unwrap(), "system");
    }

    #[test]
    fn changes_persist_across_opens() {
        let (_dir, path) = temp();
        let mut s = Settings::open(&path).unwrap();
        assert!(!path.exists(), "opening must not create the file");
        s.set("snap.close_behaviour", &json!("close")).unwrap();
        s.set("pick.starred_formats", &json!(["oklch"])).unwrap();
        s.set("ruler.length", &json!(1200)).unwrap();
        s.set("general.tray", &json!(false)).unwrap();

        let again = Settings::open(&path).unwrap();
        assert_eq!(again.get("snap.close_behaviour").unwrap(), "close");
        assert_eq!(again.get("pick.starred_formats").unwrap(), json!(["oklch"]));
        assert_eq!(again.get("ruler.length").unwrap(), 1200);
        assert_eq!(again.get("general.tray").unwrap(), false);

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("[snap]"), "{text}");
        assert!(text.contains("close_behaviour = \"close\""), "{text}");

        let mut again = again;
        again.reset("ruler.length").unwrap();
        assert_eq!(
            Settings::open(&path).unwrap().get("ruler.length").unwrap(),
            600
        );
    }

    #[test]
    fn unknown_keys_comments_and_layout_survive_a_save() {
        let (_dir, path) = temp();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = "\
# my settings
future = { mode = 3 }

[general]
style = \"dark\" # I like it dark
from_newer_shade = [1, 2]

[snap.after_capture]
copy = false
";
        std::fs::write(&path, original).unwrap();
        let mut s = Settings::open(&path).unwrap();
        assert_eq!(s.get("general.style").unwrap(), "dark");
        assert_eq!(s.get("snap.after_capture.copy").unwrap(), false);

        s.set("general.style", &json!("light")).unwrap();
        s.set("snap.after_capture.save", &json!(true)).unwrap();
        s.reset("snap.after_capture.copy").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# my settings"), "{text}");
        assert!(text.contains("future = { mode = 3 }"), "{text}");
        assert!(
            text.contains("style = \"light\" # I like it dark"),
            "{text}"
        );
        assert!(text.contains("from_newer_shade = [1, 2]"), "{text}");
        assert!(text.contains("save = true"), "{text}");
        assert!(!text.contains("copy = false"), "{text}");
    }

    #[test]
    fn stored_values_of_the_wrong_type_read_as_defaults() {
        let (_dir, path) = temp();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            "[general]\ntray = \"yes\"\nstyle = \"purple\"\n[ruler]\nthickness = 9000\n\
             [pick]\nstarred_formats = [\"hex\", 3]\n",
        )
        .unwrap();
        let mut s = Settings::open(&path).unwrap();
        assert_eq!(s.get("general.tray").unwrap(), true);
        assert_eq!(s.get("general.style").unwrap(), "system");
        assert_eq!(s.get("ruler.thickness").unwrap(), 40);
        assert_eq!(
            s.get("pick.starred_formats").unwrap(),
            json!(["hex", "rgb", "hsl"])
        );
        // A set replaces the bad value.
        s.set("general.tray", &json!(false)).unwrap();
        assert_eq!(
            Settings::open(&path).unwrap().get("general.tray").unwrap(),
            false
        );
    }

    #[test]
    fn an_invalid_file_loads_as_defaults_and_is_never_overwritten() {
        let (_dir, path) = temp();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let broken = "[general\nstyle = ";
        std::fs::write(&path, broken).unwrap();
        let mut s = Settings::open(&path).unwrap();
        assert!(s.problem().unwrap().contains("not valid TOML"));
        assert_eq!(s.get("general.style").unwrap(), "system");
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
        assert!(Settings::open(&path).unwrap().problem().is_some());
    }

    #[test]
    fn an_edit_made_on_disk_meanwhile_is_kept() {
        let (_dir, path) = temp();
        let mut s = Settings::open(&path).unwrap();
        s.set("general.tray", &json!(false)).unwrap();
        // Another process (or a person) edits the file after this session read it.
        let mut text = std::fs::read_to_string(&path).unwrap();
        text.push_str("\n[ruler]\nthickness = 80\n");
        std::fs::write(&path, text).unwrap();
        s.set("general.autostart", &json!(true)).unwrap();
        assert_eq!(s.get("ruler.thickness").unwrap(), 80);
        let again = Settings::open(&path).unwrap();
        assert_eq!(again.get("ruler.thickness").unwrap(), 80);
        assert_eq!(again.get("general.autostart").unwrap(), true);
        assert_eq!(again.get("general.tray").unwrap(), false);
    }

    #[test]
    fn previous_is_what_was_on_disk_not_the_cached_value() {
        let (_dir, path) = temp();
        let mut s = Settings::open(&path).unwrap();
        s.set("general.style", &json!("dark")).unwrap();
        std::fs::write(&path, "[general]\nstyle = \"light\"\n").unwrap();
        assert_eq!(s.set("general.style", &json!("system")).unwrap(), "light");
        std::fs::write(&path, "[general]\nstyle = \"dark\"\n").unwrap();
        assert_eq!(s.reset("general.style").unwrap(), "dark");
    }

    #[test]
    fn a_table_at_a_settings_key_is_never_replaced_or_removed() {
        let (_dir, path) = temp();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        for text in [
            "[general.style]\nfuture_option = true\n",
            "general.style = { future_option = true }\n",
            "[[general.style]]\nfuture_option = true\n",
        ] {
            std::fs::write(&path, text).unwrap();
            let mut s = Settings::open(&path).unwrap();
            assert_eq!(s.get("general.style").unwrap(), "system");
            let err = s.set("general.style", &json!("dark")).unwrap_err();
            assert!(
                err.message.contains("table at `general.style`"),
                "{}",
                err.message
            );
            assert_eq!(s.reset("general.style").unwrap_err().code, ErrorCode::Io);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        }
    }

    #[test]
    fn a_value_where_a_table_belongs_blocks_only_that_key() {
        let (_dir, path) = temp();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "snap = 3\n").unwrap();
        let mut s = Settings::open(&path).unwrap();
        assert_eq!(s.get("snap.close_behaviour").unwrap(), "ask");
        let err = s.set("snap.close_behaviour", &json!("close")).unwrap_err();
        assert!(err.message.contains("`snap`"), "{}", err.message);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "snap = 3\n");
        s.set("general.tray", &json!(false)).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("snap = 3"));
    }

    #[test]
    fn oversized_files_load_as_defaults_and_are_never_overwritten() {
        let (_dir, path) = temp();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let big = format!(
            "x = \"{}\"\n",
            "a".repeat(usize::try_from(MAX_FILE_BYTES).unwrap())
        );
        std::fs::write(&path, big).unwrap();
        let mut s = Settings::open(&path).unwrap();
        assert!(s.problem().unwrap().contains("larger than"));
        assert_eq!(
            s.set("general.tray", &json!(false)).unwrap_err().code,
            ErrorCode::Io
        );
    }
}
