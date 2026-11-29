//! The `app` area: listing commands, about and quit.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use shade_core::app;

use crate::session::Session;
use crate::spec::{
    always, parse, CmdError, CommandSpec, Context, Effect, History, Needs, NoParams, ParamsSpec,
};

pub(crate) static COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "app.quit",
        label: "Quit Shade",
        menu: "",
        keys: &[(Context::Global, "Ctrl+Q")],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::System,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: quit,
    },
    CommandSpec {
        id: "app.about",
        label: "About",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Query,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: about,
    },
    CommandSpec {
        id: "app.commands",
        label: "List commands",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<CommandsParams>(),
        effect: Effect::Query,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: commands,
    },
];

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
            filter.as_deref().is_none_or(|f| {
                spec.id.contains(f) || spec.label.to_lowercase().contains(f)
            })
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
    use shade_core::ErrorCode;

    fn session() -> Session {
        Session::new().unwrap()
    }

    #[test]
    fn about_reports_the_app_identity() {
        let v = session().execute("app.about", json!({})).unwrap();
        assert_eq!(v["name"], "Shade");
        assert_eq!(v["id"], app::APP_ID);
        assert_eq!(v["version"], app::VERSION);
        assert_eq!(v["binary"], "shade");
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
        assert_eq!(quit["keys"], json!([{ "context": "global", "key": "Ctrl+Q" }]));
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
        let by_id = s.execute("app.commands", json!({"filter": "ABOUT"})).unwrap();
        assert_eq!(ids(by_id), ["app.about"]);
        let by_label = s.execute("app.commands", json!({"filter": "quit shade"})).unwrap();
        assert_eq!(ids(by_label), ["app.quit"]);
        let none = s.execute("app.commands", json!({"filter": "zzz"})).unwrap();
        assert!(ids(none).is_empty());
        let err = s.execute("app.commands", json!({"filter": 3})).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams);
    }
}
