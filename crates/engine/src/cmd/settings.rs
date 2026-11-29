//! The `settings` area: read, change and reset preferences (docs/architecture.md §8).
//!
//! Settings have no undo stack of their own (`History::None`). `settings.set` and
//! `settings.reset` are easily reversed instead: each returns the `previous` value, and setting
//! it again restores it. If settings ever join the undo history (#15), record `previous` there.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::session::Session;
use crate::settings::KEYS;
use crate::spec::{CmdError, CommandSpec, Effect, History, Needs, ParamsSpec, always, parse};

pub(crate) static COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "settings.get",
        label: "Get setting",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<GetParams>(),
        effect: Effect::Query,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: get,
    },
    CommandSpec {
        id: "settings.set",
        label: "Set setting",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<SetParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: set,
    },
    CommandSpec {
        id: "settings.reset",
        label: "Reset setting",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<KeyParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: reset,
    },
];

/// Params for `settings.get`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GetParams {
    /// A dotted key such as `general.style`. Leave it out to list every setting.
    #[serde(default)]
    key: Option<String>,
}

/// Params for `settings.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetParams {
    /// A dotted key such as `general.style`.
    key: String,
    /// The new value, of the key's type (see `accepts` in `settings.get`).
    value: Value,
}

/// Params for `settings.reset`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct KeyParams {
    /// A dotted key such as `general.style`.
    key: String,
}

/// With a key: `{ key, value, default, is_default, accepts }`. Without: `{ settings: [...] }`
/// with one such entry per key, plus `problem` when the settings file cannot be used.
fn get(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let GetParams { key } = parse(params)?;
    let settings = session.settings();
    if let Some(key) = key {
        return settings.entry(&key);
    }
    let list = KEYS
        .iter()
        .map(|spec| settings.entry(spec.key))
        .collect::<Result<Vec<Value>, CmdError>>()?;
    let mut out = json!({ "settings": list });
    if let (Some(problem), Some(map)) = (settings.problem(), out.as_object_mut()) {
        map.insert("problem".into(), json!(problem));
    }
    Ok(out)
}

/// `{ key, value, previous }`.
fn set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let SetParams { key, value } = parse(params)?;
    let previous = session.settings_mut().set(&key, &value)?;
    let value = session.settings().get(&key)?;
    Ok(json!({ "key": key, "value": value, "previous": previous }))
}

/// `{ key, value, previous }`, where `value` is now the default.
fn reset(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let KeyParams { key } = parse(params)?;
    let previous = session.settings_mut().reset(&key)?;
    let value = session.settings().get(&key)?;
    Ok(json!({ "key": key, "value": value, "previous": previous }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use shade_core::ErrorCode;
    use shade_fs::AppDirs;
    use shade_fs::testing::TempDir;

    #[test]
    fn get_lists_every_key_with_its_default() {
        let mut s = Session::new().unwrap();
        let v = s.execute("settings.get", Value::Null).unwrap();
        let list = v["settings"].as_array().unwrap();
        assert_eq!(list.len(), KEYS.len());
        let style = list.iter().find(|e| e["key"] == "general.style").unwrap();
        assert_eq!(style["value"], "system");
        assert_eq!(style["accepts"]["values"], json!(["system", "light", "dark"]));
        assert!(v.get("problem").is_none());
        let one = s.execute("settings.get", json!({"key": "ruler.thickness"})).unwrap();
        assert_eq!(one["value"], 40);
        assert_eq!(one["accepts"], json!({"type": "int", "min": 16, "max": 256}));
    }

    #[test]
    fn set_and_reset_report_value_and_previous() {
        let mut s = Session::new().unwrap();
        let v = s
            .execute("settings.set", json!({"key": "pick.after_pick", "value": "copy"}))
            .unwrap();
        assert_eq!(v, json!({"key": "pick.after_pick", "value": "copy", "previous": "copy-show"}));
        let v = s.execute("settings.reset", json!({"key": "pick.after_pick"})).unwrap();
        assert_eq!(v, json!({"key": "pick.after_pick", "value": "copy-show", "previous": "copy"}));
    }

    #[test]
    fn bad_keys_and_values_fail_cleanly() {
        let mut s = Session::new().unwrap();
        let code = |r: Result<Value, CmdError>| r.unwrap_err().code;
        assert_eq!(
            code(s.execute("settings.get", json!({"key": "nope.nope"}))),
            ErrorCode::NotFound
        );
        assert_eq!(
            code(s.execute("settings.set", json!({"key": "general.tray", "value": 1}))),
            ErrorCode::BadParams
        );
        assert_eq!(
            code(s.execute("settings.set", json!({"key": "general.tray"}))),
            ErrorCode::BadParams
        );
        assert_eq!(
            code(s.execute("settings.reset", json!({}))),
            ErrorCode::BadParams
        );
        let v = s.execute("settings.get", json!({"key": "general.tray"})).unwrap();
        assert_eq!(v["value"], true);
    }

    #[test]
    fn settings_persist_across_sessions() {
        let dir = TempDir::new("m1.9-settings-cmd").unwrap();
        let dirs = AppDirs::new(dir.path().join("data"), dir.path().join("config"));
        let open = || {
            Session::new()
                .unwrap()
                .with_settings(Settings::open(dirs.settings_file()).unwrap())
        };
        let mut first = open();
        first
            .execute("settings.set", json!({"key": "general.style", "value": "dark"}))
            .unwrap();
        first
            .execute(
                "settings.set",
                json!({"key": "pick.starred_formats", "value": ["cmyk", "hex"]}),
            )
            .unwrap();
        drop(first);

        let mut second = open();
        let v = second.execute("settings.get", json!({"key": "general.style"})).unwrap();
        assert_eq!(v["value"], "dark");
        assert_eq!(v["is_default"], false);
        let v = second
            .execute("settings.get", json!({"key": "pick.starred_formats"}))
            .unwrap();
        assert_eq!(v["value"], json!(["cmyk", "hex"]));
        second
            .execute("settings.reset", json!({"key": "general.style"}))
            .unwrap();
        let mut third = open();
        let v = third.execute("settings.get", json!({"key": "general.style"})).unwrap();
        assert_eq!(v["value"], "system");
    }

    #[test]
    fn get_reports_an_unusable_file() {
        let dir = TempDir::new("m1.9-settings-cmd").unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "= broken").unwrap();
        let mut s = Session::new()
            .unwrap()
            .with_settings(Settings::open(&path).unwrap());
        let v = s.execute("settings.get", json!({})).unwrap();
        assert!(v["problem"].as_str().unwrap().contains("not valid TOML"));
        let err = s
            .execute("settings.set", json!({"key": "general.tray", "value": false}))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Io);
    }
}
