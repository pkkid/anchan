//! What each tool looks like in `tools/list`, and what calling it does.
//!
//! A command tool's `inputSchema` is its params schema. Hints come from the command's
//! `effect`. A `Destructive` command's schema lists `confirm` as required, so a client that
//! checks schemas asks for it; the engine still answers `needs_confirm` without it.
//!
//! Every call result carries the execute envelope twice: as `structuredContent`, and as JSON
//! text in `content` for clients that only read text. `isError` is true when the envelope is
//! not ok.
//!
//! `render_preview` is the exception: its PNG goes out as MCP image content, and the envelope
//! (without the base64 `png`) as text and `structuredContent`.

use anchan_core::{Error, ErrorCode};
use anchan_engine::spec::parse;
use anchan_engine::{CommandSpec, Effect, Envelope, Needs, Session};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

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

/// Params for `doc_inspect`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct InspectArgs {}

/// The default for `render_preview`'s `max_size`.
pub const PREVIEW_DEFAULT_SIZE: u32 = 1024;
/// The largest `max_size` `render_preview` takes.
pub const PREVIEW_MAX_SIZE: u32 = 2048;
/// The longest base64 PNG `render_preview` hands back (about 4.5 MiB of PNG). A larger one
/// is rendered again at a smaller scale.
pub const PREVIEW_MAX_BASE64: usize = 6 * 1024 * 1024;
/// The smallest scale `snap.render` takes.
const MIN_SCALE: f64 = 1.0 / 256.0;
/// Renders `render_preview` tries before it gives up on fitting.
const PREVIEW_TRIES: usize = 6;

/// Params for `render_preview`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PreviewArgs {
    /// The longest side of the preview in pixels, 1 to 2048. Default 1024. The document is
    /// never scaled up.
    #[serde(default)]
    #[schemars(range(min = 1, max = 2048))]
    max_size: Option<u32>,
}

/// The `tools/list` entry for a helper.
pub(crate) fn helper_tool(helper: Helper) -> Value {
    let (title, description, schema, hints) = match helper {
        Helper::List => (
            "List commands",
            "List every Anchan command with its id, label, effect, history, needs and params \
             schema. Each command is also its own tool, named from its id with `.` as `_`.",
            schema_of::<ListArgs>(),
            hints(Effect::Query),
        ),
        Helper::Run => (
            "Run a command",
            "Run one Anchan command by id. Returns the envelope {ok, result} or {ok, error}.",
            schema_of::<RunArgs>(),
            // It can run anything, including destructive commands (which still need confirm).
            hints(Effect::Destructive),
        ),
        Helper::Batch => (
            "Run several commands",
            "Run Anchan commands in order on one session. Stops at the first failure unless \
             keep_going. Returns {ok, steps: [envelope, ...]}, one envelope per step run.",
            schema_of::<BatchArgs>(),
            hints(Effect::Destructive),
        ),
        Helper::Inspect => (
            "Inspect the document",
            "Describe the open Snap document: size, path, dirty, rotation, crop, frame, \
             annotations, selection and undo state (runs `snap.inspect`). Returns the envelope \
             {ok, result} or {ok, error}.",
            schema_of::<InspectArgs>(),
            hints(Effect::Query),
        ),
        Helper::Preview => (
            "Render a preview",
            "Render the open Snap document as it would be exported (runs `snap.render`) and \
             return it as a PNG image, scaled down so its longest side is at most max_size \
             (default 1024). The text holds the envelope: width, height, scale and the \
             transform from document pixels to preview pixels.",
            schema_of::<PreviewArgs>(),
            hints(Effect::Query),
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
        "{}. Runs the Anchan command `{}` (effect: {}, needs: {}). Returns the envelope \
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

/// `hints` with the tool's `title` added, as MCP's `annotations`.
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

fn needs_name(needs: Needs) -> &'static str {
    match needs {
        Needs::Headless => "headless",
        Needs::Display => "display",
        Needs::Window => "window",
    }
}

/// The `inputSchema` of a helper's params type.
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
    envelope_result(&envelope)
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
        Helper::Inspect => match parse::<InspectArgs>(&args) {
            Ok(InspectArgs {}) => session.execute_envelope("snap.inspect", json!({})),
            Err(e) => bad_args(e),
        },
        Helper::Preview => match parse::<PreviewArgs>(&args) {
            Ok(PreviewArgs { max_size }) => match max_size.unwrap_or(PREVIEW_DEFAULT_SIZE) {
                size @ 1..=PREVIEW_MAX_SIZE => return render_preview(session, size),
                size => bad_args(Error::bad_params(format!(
                    "max_size is {size}; it must be 1 to {PREVIEW_MAX_SIZE}"
                ))),
            },
            Err(e) => bad_args(e),
        },
    };
    envelope_result(&envelope)
}

/// Tool arguments that do not parse, as a `bad_params` envelope.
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

/// `render_preview`: `snap.render` at the scale that fits `max_size`, as image content.
///
/// The first scale comes from the `snap.inspect` size; a frame or rotation can make the
/// render larger, so each render that is still over `max_size` (or over
/// [`PREVIEW_MAX_BASE64`]) is redone at a smaller scale. A layout too large for `snap.render`
/// at that scale (`bad_params`) is measured once at the smallest scale and scaled up from
/// there. A preview that cannot be made to fit is a `bad_params` envelope, never an
/// oversized image.
fn render_preview(session: &mut Session, max_size: u32) -> Value {
    let inspect = session.execute_envelope("snap.inspect", json!({}));
    let longest = match &inspect {
        Envelope::Ok(result) => side(result, "width").max(side(result, "height")),
        Envelope::Err(_) => 0.0,
    };
    let max = f64::from(max_size);
    let mut scale = fit(longest, max);
    let mut probed = false;
    // The last render that fit, kept in case growing from the probe fails.
    let mut fallback: Option<Value> = None;
    for _ in 0..PREVIEW_TRIES {
        let envelope = session.execute_envelope("snap.render", json!({ "scale": scale }));
        let result = match &envelope {
            Envelope::Ok(result) => result,
            // Only the scale varies, so `bad_params` here means the render is too large.
            Envelope::Err(f) if f.code == ErrorCode::BadParams && !probed && scale > MIN_SCALE => {
                probed = true;
                scale = MIN_SCALE;
                continue;
            }
            Envelope::Err(_) => match fallback {
                Some(result) => return preview_result(&result),
                None => return envelope_result(&envelope),
            },
        };
        let longest = side(result, "width").max(side(result, "height"));
        let png = result
            .get("png")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let factor = if longest > max {
            max / longest
        } else if png.len() > PREVIEW_MAX_BASE64 {
            // PNG bytes grow about with the pixel count; aim a little under the cap.
            0.9 * (PREVIEW_MAX_BASE64 as f64 / png.len() as f64).sqrt()
        } else if std::mem::take(&mut probed) && longest > 0.0 && scale < 1.0 {
            // Measured at the smallest scale: grow once to fit `max_size`.
            fallback = Some(result.clone());
            max / longest
        } else {
            return preview_result(result);
        };
        if factor < 1.0 && scale <= MIN_SCALE {
            break;
        }
        // Floor-ish: a fractional pixel can round the render up, so aim just under.
        scale = (scale * factor * 0.999).clamp(MIN_SCALE, 1.0);
    }
    if let Some(result) = fallback {
        return preview_result(&result);
    }
    envelope_result(&Envelope::err(
        Error::bad_params(format!(
            "the preview does not fit in {max_size} px and {PREVIEW_MAX_BASE64} base64 bytes"
        )),
        Vec::new(),
    ))
}

/// The scale (at most 1, at least [`MIN_SCALE`]) that brings `longest` down to `max`.
fn fit(longest: f64, max: f64) -> f64 {
    if longest > max {
        (max / longest).clamp(MIN_SCALE, 1.0)
    } else {
        1.0
    }
}

/// A numeric field of a `snap.inspect` or `snap.render` result, 0 when missing.
fn side(result: &Value, key: &str) -> f64 {
    result.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

/// The image content plus the `snap.render` envelope without its base64 `png`.
fn preview_result(result: &Value) -> Value {
    let mut result = result.clone();
    let png = match result.as_object_mut().and_then(|m| m.remove("png")) {
        Some(Value::String(png)) => png,
        _ => String::new(),
    };
    let structured = json!({ "ok": true, "result": result });
    json!({
        "content": [
            { "type": "image", "data": png, "mimeType": "image/png" },
            { "type": "text", "text": structured.to_string() },
        ],
        "structuredContent": structured,
        "isError": false,
    })
}

/// A `tools/call` result for one execute envelope.
fn envelope_result(envelope: &Envelope) -> Value {
    call_result(&envelope_value(envelope), envelope.is_ok())
}

/// The envelope as JSON, or an `internal` failure envelope if it cannot be encoded.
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
