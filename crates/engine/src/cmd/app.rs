//! The `app` area: listing commands, about and quit, opening tools, the desktop's appearance
//! and the file chooser.

use anchan_core::{Error, ErrorCode, app};
use anchan_platform::{ColorScheme, FileFilter, FileRequest};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::pick::color_json;
use crate::session::Session;
use crate::spec::{CmdError, CommandSpec, Context, Effect, Needs, NoParams, parse};
use crate::view::{Mode, Tool, WindowRequest};

pub(crate) static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new::<NoParams>("app.quit", "Quit Anchan", Effect::System, quit)
        .with_keys(&[(Context::Global, "Ctrl+Q")]),
    CommandSpec::new::<NoParams>("app.about", "About", Effect::Query, about),
    CommandSpec::new::<CommandsParams>("app.commands", "List commands", Effect::Query, commands),
    CommandSpec::new::<OpenParams>("app.open", "Open tool", Effect::System, open)
        .with_needs(Needs::Window),
    CommandSpec::new::<ModeParams>("app.mode", "Switch window size", Effect::Write, mode),
    CommandSpec::new::<NoParams>("app.appearance", "Appearance", Effect::Query, appearance),
    CommandSpec::new::<ChooseFileParams>(
        "app.choose_file",
        "Choose file",
        Effect::System,
        choose_file,
    )
    .with_needs(Needs::Display),
];

/// Params for `app.open`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OpenParams {
    /// The window to open or raise.
    tool: Tool,
    /// The size to show Snap or Pick in, saved as with `app.mode`. Omitted keeps the last one.
    #[serde(default)]
    mode: Option<Mode>,
}

/// Asks the UI to open (or raise) a tool's window, first saving `mode` when given. Returns
/// `{ tool }`, plus `mode` for Snap and Pick.
fn open(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let OpenParams { tool, mode } = parse(params)?;
    if let Some(mode) = mode {
        set_mode(session, tool, mode)?;
    }
    session.push_window_request(WindowRequest::OpenTool { tool });
    Ok(match tool.mode_key() {
        Some(_) => json!({ "tool": tool, "mode": session.mode(tool) }),
        None => json!({ "tool": tool }),
    })
}

/// Params for `app.mode`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ModeParams {
    /// Snap or Pick.
    tool: Tool,
    /// The size to show it in. Omitted switches to the other one.
    #[serde(default)]
    mode: Option<Mode>,
}

/// Sets the size the main window shows a tool in. Returns `{ tool, mode, previous }`.
fn mode(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let ModeParams { tool, mode } = parse(params)?;
    let previous = session.mode(tool);
    let mode = mode.unwrap_or(previous.other());
    set_mode(session, tool, mode)?;
    Ok(json!({ "tool": tool, "mode": mode, "previous": previous }))
}

/// Saves `tool`'s size; the ruler has only one, so any mode for it is `bad_params`.
fn set_mode(session: &mut Session, tool: Tool, mode: Mode) -> Result<(), CmdError> {
    let key = tool
        .mode_key()
        .ok_or_else(|| Error::bad_params("the ruler has only one size"))?;
    session.settings_mut().set(key, &json!(mode.id()))?;
    Ok(())
}

/// `{ style: light | dark, accent: color | null }`: `general.style` when it is `light` or
/// `dark`, else the desktop's preference (light when it states none); the desktop's accent
/// color. A desktop that cannot say reads as no preference and no accent, so this never fails
/// on the platform.
fn appearance(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse(params)?;
    let setting = session.settings().get("general.style")?;
    let style = match setting.as_str() {
        Some(s @ ("light" | "dark")) => s,
        _ => match session.platform().appearance().color_scheme() {
            Ok(ColorScheme::Dark) => "dark",
            Ok(ColorScheme::Light | ColorScheme::NoPreference) | Err(_) => "light",
        },
    };
    let accent = session.platform().appearance().accent().ok().flatten();
    Ok(json!({ "style": style, "accent": accent.map(color_json) }))
}

/// Whether the chooser opens an existing file or picks where to save one.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum FileMode {
    /// Choose an existing file.
    Open,
    /// Choose where to save.
    Save,
}

/// One file-type filter.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FilterParams {
    /// The label shown, such as "GIMP palette".
    name: String,
    /// Glob patterns, such as "*.gpl".
    patterns: Vec<String>,
}

/// Params for `app.choose_file`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ChooseFileParams {
    /// Open an existing file, or choose where to save.
    mode: FileMode,
    /// The dialog title.
    title: String,
    /// File-type filters, the first one selected. None means every file.
    #[serde(default)]
    filters: Vec<FilterParams>,
    /// The file name suggested when saving.
    #[serde(default)]
    suggested_name: Option<String>,
}

/// The longest title, filter name or suggested name, in characters.
const MAX_TEXT: usize = 256;
/// The most filters, and the most patterns in one filter.
const MAX_FILTERS: usize = 32;
/// The longest glob pattern, in characters.
const MAX_PATTERN: usize = 64;

fn check_text(what: &str, text: &str, max: usize) -> Result<(), CmdError> {
    if text.chars().count() > max {
        return Err(Error::bad_params(format!(
            "{what} is longer than {max} characters"
        )));
    }
    if text.chars().any(char::is_control) {
        return Err(Error::bad_params(format!(
            "{what} holds a control character"
        )));
    }
    Ok(())
}

impl ChooseFileParams {
    fn request(self) -> Result<FileRequest, CmdError> {
        check_text("title", &self.title, MAX_TEXT)?;
        if self.filters.len() > MAX_FILTERS {
            return Err(Error::bad_params(format!("at most {MAX_FILTERS} filters")));
        }
        let mut filters = Vec::with_capacity(self.filters.len());
        for f in self.filters {
            check_text("a filter name", &f.name, MAX_TEXT)?;
            if f.patterns.is_empty() || f.patterns.len() > MAX_FILTERS {
                return Err(Error::bad_params(format!(
                    "filter `{}` needs 1 to {MAX_FILTERS} patterns",
                    f.name
                )));
            }
            for p in &f.patterns {
                check_text("a filter pattern", p, MAX_PATTERN)?;
                if p.is_empty() {
                    return Err(Error::bad_params("a filter pattern is empty"));
                }
            }
            filters.push(FileFilter {
                name: f.name,
                patterns: f.patterns,
            });
        }
        if let Some(name) = &self.suggested_name {
            check_text("suggested_name", name, MAX_TEXT)?;
            if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) {
                return Err(Error::bad_params(
                    "suggested_name must be a plain file name, without folders",
                ));
            }
        }
        Ok(FileRequest {
            title: self.title,
            filters,
            suggested_name: self.suggested_name,
        })
    }
}

/// Runs the desktop's file chooser and returns `{ path }`, the chosen file. A dismissed dialog
/// is `cancelled`. Nothing is read or written; the caller passes `path` to the command that
/// opens or saves.
fn choose_file(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: ChooseFileParams = parse(params)?;
    let mode = p.mode;
    let request = p.request()?;
    let files = session.platform().files();
    let path = match mode {
        FileMode::Open => files.open(request)?,
        FileMode::Save => files.save(request)?,
    };
    let Some(text) = path.to_str() else {
        return Err(Error::new(
            ErrorCode::Io,
            format!("the chosen path {} is not valid UTF-8", path.display()),
        ));
    };
    Ok(json!({ "path": text }))
}

/// Asks every surface to shut down. Returns `{}`; surfaces then see
/// [`Session::quit_requested`].
fn quit(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse(params)?;
    session.request_quit();
    Ok(json!({}))
}

/// `{ name, id, version, binary }`.
fn about(_: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse(params)?;
    Ok(json!({
        "name": app::APP_NAME,
        "id": app::APP_ID,
        "version": app::VERSION,
        "binary": app::BIN_NAME,
    }))
}

/// Params for `app.commands`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CommandsParams {
    /// Keep only commands whose id or label contains this text (case-insensitive).
    #[serde(default)]
    filter: Option<String>,
}

/// `{ commands: [{ id, label, menu, keys, effect, history, needs, params }] }`, in
/// registration order. `params` is the JSON schema of the command's params.
fn commands(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let CommandsParams { filter } = parse(params)?;
    let filter = filter.map(|f| f.to_lowercase());
    let list: Vec<Value> = session
        .registry()
        .iter()
        .filter(|spec| {
            filter
                .as_deref()
                .is_none_or(|f| spec.id.contains(f) || spec.label.to_lowercase().contains(f))
        })
        .map(|spec| {
            let keys: Vec<Value> = spec
                .keys
                .iter()
                .map(|(context, key)| json!({ "context": context, "key": key }))
                .collect();
            json!({
                "id": spec.id,
                "label": spec.label,
                "menu": spec.menu,
                "keys": keys,
                "effect": spec.effect,
                "history": spec.history,
                "needs": spec.needs,
                "params": (spec.params.schema)(),
            })
        })
        .collect();
    Ok(json!({ "commands": list }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use anchan_core::ErrorCode;

    fn session() -> Session {
        Session::new().unwrap()
    }

    #[test]
    fn about_reports_the_app_identity() {
        let v = session().execute("app.about", json!({})).unwrap();
        assert_eq!(v["name"], "Anchan");
        assert_eq!(v["id"], app::APP_ID);
        assert_eq!(v["version"], app::VERSION);
        assert_eq!(v["binary"], "anchan");
    }

    #[test]
    fn quit_sets_the_flag() {
        let mut s = session();
        assert!(!s.quit_requested());
        assert_eq!(s.execute("app.quit", json!({})).unwrap(), json!({}));
        assert!(s.quit_requested());
    }

    #[test]
    fn commands_lists_every_registered_command_with_schema() {
        let mut s = session();
        let v = s.execute("app.commands", Value::Null).unwrap();
        let list = v["commands"].as_array().unwrap();
        assert_eq!(list.len(), s.registry().len());
        let about = list.iter().find(|c| c["id"] == "app.about").unwrap();
        assert_eq!(about["effect"], "query");
        assert_eq!(about["needs"], "headless");
        assert_eq!(about["history"], "none");
        assert_eq!(about["params"]["type"], "object");
        let quit = list.iter().find(|c| c["id"] == "app.quit").unwrap();
        assert_eq!(
            quit["keys"],
            json!([{ "context": "global", "key": "Ctrl+Q" }])
        );
    }

    #[test]
    fn commands_filters_by_id_or_label() {
        let mut s = session();
        let ids = |v: Value| -> Vec<String> {
            v["commands"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["id"].as_str().unwrap().to_owned())
                .collect()
        };
        let by_id = s
            .execute("app.commands", json!({"filter": "ABOUT"}))
            .unwrap();
        assert_eq!(ids(by_id), ["app.about"]);
        let by_label = s
            .execute("app.commands", json!({"filter": "quit anchan"}))
            .unwrap();
        assert_eq!(ids(by_label), ["app.quit"]);
        let none = s.execute("app.commands", json!({"filter": "zzz"})).unwrap();
        assert!(ids(none).is_empty());
        let err = s.execute("app.commands", json!({"filter": 3})).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams);
    }
}
