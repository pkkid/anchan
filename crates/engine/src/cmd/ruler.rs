//! The `ruler` area: orientation, length, style, lock, readout and blur (docs/product.md §4).
//!
//! The ruler's state is its `ruler.*` settings (see [`crate::ruler`]), so every change here is
//! saved at once. Like `settings.set`, these commands have no undo stack (`History::None`):
//! each returns `{ ruler, previous }`, the whole ruler after the change and the fields it
//! replaced with their old values. Setting `previous` again restores them.
//!
//! `ruler.show`, `ruler.hide` and `ruler.keep_on_top` need the UI: they push a window request
//! (see [`crate::view`]) that the UI acts on, and answer `unsupported` headless.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::ruler::{self, Preset};
use crate::session::Session;
use crate::view::{Tool, WindowRequest};
use crate::spec::{
    CmdError, CommandSpec, Context, Effect, History, Needs, NoParams, ParamsSpec, always, parse,
};

pub(crate) static COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "ruler.show",
        label: "Show ruler",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<ShowParams>(),
        effect: Effect::System,
        history: History::None,
        needs: Needs::Window,
        enabled: always,
        run: show,
    },
    CommandSpec {
        id: "ruler.hide",
        label: "Close ruler",
        menu: "",
        keys: &[(Context::Ruler, "Escape")],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::System,
        history: History::None,
        needs: Needs::Window,
        enabled: always,
        run: hide,
    },
    CommandSpec {
        id: "ruler.rotate",
        label: "Rotate",
        menu: "",
        keys: &[(Context::Ruler, "R")],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: rotate,
    },
    CommandSpec {
        id: "ruler.orientation.set",
        label: "Orientation",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<OrientationParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: orientation_set,
    },
    CommandSpec {
        id: "ruler.length.set",
        label: "Length",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<LengthParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: length_set,
    },
    CommandSpec {
        id: "ruler.style.set",
        label: "Appearance",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<StyleParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: style_set,
    },
    CommandSpec {
        id: "ruler.preset.apply",
        label: "Apply preset",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<PresetParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: preset_apply,
    },
    CommandSpec {
        id: "ruler.lock.set",
        label: "Lock position",
        menu: "",
        keys: &[(Context::Ruler, "L")],
        params: ParamsSpec::of::<OnParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: lock_set,
    },
    CommandSpec {
        id: "ruler.keep_on_top",
        label: "Keep on top",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::System,
        history: History::None,
        needs: Needs::Window,
        enabled: always,
        run: keep_on_top,
    },
    CommandSpec {
        id: "ruler.readout.set",
        label: "Cursor readout",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<OnParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: readout_set,
    },
    CommandSpec {
        id: "ruler.blur.set",
        label: "Blur background",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<OnParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: blur_set,
    },
];

/// A ruler orientation.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Orientation {
    Horizontal,
    Vertical,
}

impl Orientation {
    fn id(self) -> &'static str {
        match self {
            Orientation::Horizontal => "horizontal",
            Orientation::Vertical => "vertical",
        }
    }
}

/// A ruler preset name.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum PresetName {
    Paper,
    Ink,
    Highlighter,
    Glass,
}

impl From<PresetName> for Preset {
    fn from(p: PresetName) -> Preset {
        match p {
            PresetName::Paper => Preset::Paper,
            PresetName::Ink => Preset::Ink,
            PresetName::Highlighter => Preset::Highlighter,
            PresetName::Glass => Preset::Glass,
        }
    }
}

/// `ruler.show`. Fields given are saved before the ruler opens.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ShowParams {
    /// horizontal or vertical.
    #[serde(default)]
    orientation: Option<Orientation>,
    /// The length in px, 16 to 16384.
    #[serde(default)]
    length: Option<i64>,
}

/// `ruler.orientation.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OrientationParams {
    /// horizontal or vertical.
    value: Orientation,
}

/// `ruler.length.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LengthParams {
    /// The length in px, 16 to 16384.
    px: i64,
    /// Drag key: lengths sent with the same key in a row are one change, so `previous` is the
    /// length from before the drag. Each is still saved at once.
    #[serde(default)]
    coalesce: Option<String>,
}

/// `ruler.style.set`. Fields left out keep their value.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StyleParams {
    /// Background color, in any format the color parser reads.
    #[serde(default)]
    background: Option<String>,
    /// Tick and number color, in any format the color parser reads.
    #[serde(default)]
    foreground: Option<String>,
    /// Background opacity, 0 to 100 percent.
    #[serde(default)]
    opacity: Option<i64>,
    /// Thickness in px, 16 to 256.
    #[serde(default)]
    thickness: Option<i64>,
    /// Font size in pt, 6 to 48.
    #[serde(default)]
    font_size: Option<i64>,
}

/// `ruler.preset.apply`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PresetParams {
    /// paper, ink, highlighter or glass.
    name: PresetName,
}

/// `ruler.lock.set`, `ruler.readout.set` and `ruler.blur.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OnParams {
    /// On or off. Leave it out to flip the current value.
    #[serde(default)]
    on: Option<bool>,
}

/// Sets ruler fields in one save and returns `{ ruler, previous }`. Ends any length drag.
fn change(session: &mut Session, fields: Vec<(&str, Value)>) -> Result<Value, CmdError> {
    if fields.is_empty() {
        // Nothing to save, so a config that cannot be written is no reason to fail.
        let state = ruler::state(&session.settings())?;
        return Ok(json!({ "ruler": state, "previous": {} }));
    }
    let (out, _) = commit(session, fields)?;
    session.ruler_mut().end();
    Ok(out)
}

/// Sets one ruler field to `next(current)`, reading the current value in the same save, and
/// returns `{ ruler, previous }`. Ends any length drag.
fn flip(
    session: &mut Session,
    field: &str,
    next: impl FnOnce(&Value) -> Value,
) -> Result<Value, CmdError> {
    let previous = session.settings_mut().update(&ruler::key(field), next)?;
    session.ruler_mut().end();
    let state = ruler::state(&session.settings())?;
    Ok(json!({ "ruler": state, "previous": { field: previous } }))
}

/// Sets ruler fields in one save. Returns `{ ruler, previous }` and the replaced values.
fn commit(session: &mut Session, fields: Vec<(&str, Value)>) -> Result<(Value, Vec<Value>), CmdError> {
    let keys: Vec<String> = fields.iter().map(|(f, _)| ruler::key(f)).collect();
    let values: Vec<(&str, Value)> = keys
        .iter()
        .zip(&fields)
        .map(|(k, (_, v))| (k.as_str(), v.clone()))
        .collect();
    let replaced = session.settings_mut().set_many(&values)?;
    let mut previous = Map::new();
    for ((field, _), old) in fields.iter().zip(&replaced) {
        previous.insert((*field).to_owned(), old.clone());
    }
    let state = ruler::state(&session.settings())?;
    Ok((json!({ "ruler": state, "previous": previous }), replaced))
}

/// Swaps horizontal and vertical. The length stays.
fn rotate(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse(params)?;
    flip(session, "orientation", |now| {
        json!(ruler::rotated(now.as_str().unwrap_or("horizontal")))
    })
}

fn orientation_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: OrientationParams = parse(params)?;
    change(session, vec![("orientation", json!(p.value.id()))])
}

/// Sets the length. A drag (one `coalesce` key in a row) reports the length from before it.
fn length_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: LengthParams = parse(params)?;
    let (mut out, replaced) = commit(session, vec![("length", json!(p.px))])?;
    let replaced = replaced.into_iter().next().unwrap_or(Value::Null);
    let saved = out["ruler"]["length"].clone();
    let previous = session
        .ruler_mut()
        .previous(p.coalesce.as_deref(), replaced, saved);
    out["previous"] = json!({ "length": previous });
    Ok(out)
}

/// Sets the style fields given, all or none.
fn style_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: StyleParams = parse(params)?;
    let mut fields = Vec::new();
    if let Some(v) = p.background {
        fields.push(("background", json!(v)));
    }
    if let Some(v) = p.foreground {
        fields.push(("foreground", json!(v)));
    }
    if let Some(v) = p.opacity {
        fields.push(("opacity", json!(v)));
    }
    if let Some(v) = p.thickness {
        fields.push(("thickness", json!(v)));
    }
    if let Some(v) = p.font_size {
        fields.push(("font_size", json!(v)));
    }
    change(session, fields)
}

/// Sets every style field to the preset's values and records the preset.
fn preset_apply(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: PresetParams = parse(params)?;
    let preset = Preset::from(p.name);
    let mut fields: Vec<(&str, Value)> = preset.style().fields().into_iter().collect();
    fields.push(("preset", json!(preset.id())));
    change(session, fields)
}

/// Sets a bool field, or flips it when `on` is left out.
fn toggle(session: &mut Session, params: &Value, field: &'static str) -> Result<Value, CmdError> {
    let OnParams { on } = parse(params)?;
    match on {
        Some(on) => change(session, vec![(field, json!(on))]),
        None => flip(session, field, |now| json!(!now.as_bool().unwrap_or(false))),
    }
}

fn lock_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    toggle(session, params, "lock")
}

fn readout_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    toggle(session, params, "readout")
}

fn blur_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    toggle(session, params, "blur")
}

/// Saves the orientation and length given, then asks the UI to open (or raise) the ruler.
fn show(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: ShowParams = parse(params)?;
    let mut fields = Vec::new();
    if let Some(o) = p.orientation {
        fields.push(("orientation", json!(o.id())));
    }
    if let Some(px) = p.length {
        fields.push(("length", json!(px)));
    }
    let out = change(session, fields)?;
    session.push_window_request(WindowRequest::OpenTool { tool: Tool::Ruler });
    Ok(out)
}

/// Asks the UI to close the ruler. Returns `{ tool }`.
fn hide(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse(params)?;
    session.ruler_mut().end();
    session.push_window_request(WindowRequest::CloseTool { tool: Tool::Ruler });
    Ok(json!({ "tool": Tool::Ruler }))
}

/// Asks the UI to show the compositor's window menu for the ruler, where GNOME offers
/// "Always on Top" (Wayland apps cannot raise themselves above others). Returns `{ tool }`.
fn keep_on_top(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse(params)?;
    session.push_window_request(WindowRequest::ShowWindowMenu { tool: Tool::Ruler });
    Ok(json!({ "tool": Tool::Ruler }))
}
