//! What each tool looks like in `tools/list`, and what calling it does.
//!
//! A command tool's `inputSchema` is its params schema. Hints come from the command's
//! `effect`. A `Destructive` command's schema lists `confirm` as required, so a client that
//! checks schemas asks for it; the engine still answers `needs_confirm` without it.
//!
//! Every call result carries the execute envelope twice: as `structuredContent`, and as JSON
//! text in `content` for clients that only read text. `isError` is true when the envelope is
//! not ok.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use shade_core::Error;
use shade_engine::spec::parse;
use shade_engine::{CommandSpec, Effect, Envelope, Session};

use crate::names::Helper;

/// Params for `command_list`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    /// Keep only commands whose id or label contains this text (case-insensitive).
    #[serde(default)]
    filter: Option<String>,
}

/// Params for `command_run`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RunArgs {
    /// The command id, such as `app.about`. `command_list` lists them.
    id: String,
    /// The command's params. Leave out for `{}`. Destructive commands need `"confirm": true`.
    #[serde(default)]
    params: Value,
}

/// One step of `command_batch`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Step {
    /// The command id.
    id: String,
    /// The command's params. Leave out for `{}`.
    #[serde(default)]
    params: Value,
}

/// Params for `command_batch`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BatchArgs {
    /// The commands to run, in order, on the same session.
    steps: Vec<Step>,
    /// Run every step even after one fails. By default the batch stops at the first failure.
    #[serde(default)]
    keep_going: bool,
}

/// The `tools/list` entry for a helper.
pub(crate) fn helper_tool(helper: Helper) -> Value {
    let (title, description, schema, hints) = match helper {
        Helper::List => (
            "List commands",
            "List every Shade command with its id, label, effect, history, needs and params \
             schema. Each command is also its own tool, named from its id with `.` as `_`.",
            schema_of::<ListArgs>(),
            hints(Effect::Query),
        ),
        Helper::Run => (
            "Run a command",
            "Run one Shade command by id. Returns the envelope {ok, result} or {ok, error}.",
            schema_of::<RunArgs>(),
            // It can run anything, including destructive commands (which still need confirm).
            hints(Effect::Destructive),
        ),
        Helper::Batch => (
            "Run several commands",
            "Run Shade commands in order on one session. Stops at the first failure unless \
             keep_going. Returns {ok, steps: [envelope, ...]}, one envelope per step run.",
            schema_of::<BatchArgs>(),
            hints(Effect::Destructive),
        ),
    };
    json!({
        "name": helper.name(),
        "title": title,
        "description": description,
        "inputSchema": schema,
        "annotations": with_title(hints, title),
    })
}

/// The `tools/list` entry for a command.
pub(crate) fn command_tool(name: &str, spec: &CommandSpec) -> Value {
    let mut schema = clean_schema(serde_json::to_value((spec.params.schema)()).unwrap_or_default());
    let mut description = format!(
        "{}. Runs the Shade command `{}` (effect: {}, needs: {}). Returns the envelope \
         {{ok, result}} or {{ok, error}}.",
        spec.label,
        spec.id,
        effect_name(spec.effect),
        needs_name(spec.needs),
    );
    if spec.effect == Effect::Destructive {
        require_confirm(&mut schema);
        description.push_str(" This cannot be undone: it needs \"confirm\": true.");
    }
    json!({
        "name": name,
        "title": spec.label,
        "description": description,
        "inputSchema": schema,
        "annotations": with_title(hints(spec.effect), spec.label),
    })
}

/// MCP tool hints for an effect. `Query` is read-only and idempotent; `Destructive` is
/// destructive. Nothing reaches beyond the app's own state, so `openWorldHint` is false.
pub fn hints(effect: Effect) -> Value {
    let read_only = effect == Effect::Query;
    json!({
        "readOnlyHint": read_only,
        "destructiveHint": effect == Effect::Destructive,
        "idempotentHint": read_only,
        "openWorldHint": false,
    })
}

fn with_title(mut hints: Value, title: &str) -> Value {
    if let Value::Object(map) = &mut hints {
        map.insert("title".to_owned(), Value::from(title));
    }
    hints
}

fn effect_name(effect: Effect) -> &'static str {
    match effect {
        Effect::Query => "query",
        Effect::Write => "write",
        Effect::System => "system",
        Effect::Destructive => "destructive",
    }
}

fn needs_name(needs: shade_engine::Needs) -> &'static str {
    match needs {
        shade_engine::Needs::Headless => "headless",
        shade_engine::Needs::Display => "display",
        shade_engine::Needs::Window => "window",
    }
}

fn schema_of<T: JsonSchema>() -> Value {
    clean_schema(serde_json::to_value(schemars::schema_for!(T)).unwrap_or_default())
}

/// A params schema as an `inputSchema`: an object schema, without the `$schema` and `title`
/// keys (2020-12 is MCP's default dialect, and the title is a Rust type name).
fn clean_schema(schema: Value) -> Value {
    let mut map = match schema {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    map.remove("$schema");
    map.remove("title");
    map.entry("type").or_insert_with(|| Value::from("object"));
    Value::Object(map)
}

/// Marks `confirm` as a required `true` in a destructive command's schema.
fn require_confirm(schema: &mut Value) {
    let Value::Object(map) = schema else { return };
    let properties = map
        .entry("properties")
        .or_insert_with(|| Value::Object(Map::new()));
    if let Value::Object(properties) = properties {
        properties.insert(
            "confirm".to_owned(),
            json!({
                "type": "boolean",
                "const": true,
                "description": "Must be true: this command cannot be undone.",
            }),
        );
    }
    let required = map
        .entry("required")
        .or_insert_with(|| Value::Array(Vec::new()));
    if let Value::Array(required) = required
        && !required.iter().any(|r| r == "confirm")
    {
        required.push(Value::from("confirm"));
    }
}

/// Runs a command tool: the arguments are the command's params.
pub(crate) fn call_command(session: &mut Session, spec: &CommandSpec, args: Value) -> Value {
    let envelope = session.execute_envelope(spec.id, args);
    call_result(&envelope_value(&envelope), envelope.is_ok())
}

/// Runs a helper tool.
pub(crate) fn call_helper(session: &mut Session, helper: Helper, args: Value) -> Value {
    let envelope = match helper {
        Helper::List => match parse::<ListArgs>(&args) {
            Ok(ListArgs { filter }) => {
                let params = match filter {
                    Some(filter) => json!({ "filter": filter }),
                    None => Value::Null,
                };
                session.execute_envelope("app.commands", params)
            }
            Err(e) => bad_args(e),
        },
        Helper::Run => match parse::<RunArgs>(&args) {
            Ok(RunArgs { id, params }) => session.execute_envelope(&id, params),
            Err(e) => bad_args(e),
        },
        Helper::Batch => match parse::<BatchArgs>(&args) {
            Ok(batch) => return run_batch(session, batch),
            Err(e) => bad_args(e),
        },
    };
    call_result(&envelope_value(&envelope), envelope.is_ok())
}

fn bad_args(error: Error) -> Envelope {
    Envelope::err(
        Error::bad_params(format!("tool arguments: {}", error.message)),
        Vec::new(),
    )
}

/// `{ok, steps: [envelope, ...]}`: one envelope per step run, stopping at the first failure
/// unless `keep_going`, and after `app.quit`.
fn run_batch(session: &mut Session, batch: BatchArgs) -> Value {
    let mut all_ok = true;
    let mut steps = Vec::new();
    for Step { id, params } in batch.steps {
        let envelope = session.execute_envelope(&id, params);
        let ok = envelope.is_ok();
        steps.push(envelope_value(&envelope));
        all_ok &= ok;
        if (!ok && !batch.keep_going) || session.quit_requested() {
            break;
        }
    }
    call_result(&json!({ "ok": all_ok, "steps": steps }), all_ok)
}

fn envelope_value(envelope: &Envelope) -> Value {
    serde_json::to_value(envelope).unwrap_or_else(
        |e| json!({"ok": false, "error": {"code": "internal", "message": e.to_string()}}),
    )
}

/// A `tools/call` result carrying `structured` as both structured content and text.
fn call_result(structured: &Value, ok: bool) -> Value {
    json!({
        "content": [{ "type": "text", "text": structured.to_string() }],
        "structuredContent": structured,
        "isError": !ok,
    })
}
