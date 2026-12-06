//! Servers over the built-in registry and over a small test registry with a destructive
//! command, plus helpers to drive them in process.

use anchan_core::Error;
use anchan_engine::spec::{NoParams, always, parse};
use anchan_engine::{CommandSpec, Effect, History, Needs, ParamsSpec, Registry, Session};
use anchan_mcp::Server;
use anchan_mcp::testing::{ClientError, transcript};
use serde::Deserialize;
use serde_json::{Value, json};

pub type TestResult = Result<(), ClientError>;

/// A server over the built-in commands.
pub fn builtin() -> Server {
    Server::new(Session::new().unwrap()).unwrap()
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WipeParams {
    /// Must be true.
    #[serde(default)]
    pub confirm: bool,
}

fn ok(_: &mut Session, params: &Value) -> Result<Value, Error> {
    let NoParams {} = parse(params)?;
    Ok(json!({"done": true}))
}

fn wipe(_: &mut Session, params: &Value) -> Result<Value, Error> {
    let WipeParams { confirm } = parse(params)?;
    Ok(json!({"wiped": confirm}))
}

pub const fn spec(id: &'static str) -> CommandSpec {
    CommandSpec {
        id,
        label: "Test",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: ok,
    }
}

pub static TEST_SPECS: [CommandSpec; 3] = [
    CommandSpec {
        effect: Effect::Query,
        ..spec("test.look")
    },
    spec("test.write_it"),
    CommandSpec {
        params: ParamsSpec::of::<WipeParams>(),
        effect: Effect::Destructive,
        run: wipe,
        ..spec("test.wipe")
    },
];

/// A server over [`TEST_SPECS`].
pub fn test_server() -> Server {
    let registry = Registry::from_specs(&TEST_SPECS).unwrap();
    Server::new(Session::with_registry(registry)).unwrap()
}

/// One request line.
pub fn req(id: u64, method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

/// Sends one request to a server and returns the one response.
pub fn ask(server: &mut Server, method: &str, params: Value) -> Value {
    let (lines, _) = transcript(server, req(1, method, params).as_bytes()).unwrap();
    assert_eq!(lines.len(), 1, "{lines:?}");
    lines.into_iter().next().unwrap()
}

/// Calls a tool and returns the `tools/call` result.
pub fn call(server: &mut Server, tool: &str, arguments: Value) -> Value {
    let response = ask(
        server,
        "tools/call",
        json!({"name": tool, "arguments": arguments}),
    );
    assert!(response.get("error").is_none(), "{response}");
    response["result"].clone()
}

/// Checks a `tools/call` result is an error envelope with `code`.
pub fn assert_fails(result: &Value, code: &str) {
    assert_eq!(result["isError"], true, "{result}");
    assert_eq!(
        result["structuredContent"]["error"]["code"], code,
        "{result}"
    );
}

/// The JSON-RPC error code of a response.
pub fn error_code(response: &Value) -> i64 {
    response["error"]["code"]
        .as_i64()
        .unwrap_or_else(|| panic!("not an error: {response}"))
}

/// Checks a line is a JSON-RPC 2.0 response: an id (string, number or null) and exactly one
/// of `result` or `error`.
pub fn assert_response(line: &Value) {
    assert_eq!(line["jsonrpc"], "2.0", "{line}");
    assert!(
        matches!(
            line.get("id"),
            Some(Value::String(_) | Value::Number(_) | Value::Null)
        ),
        "{line}"
    );
    assert!(
        line.get("result").is_some() != line.get("error").is_some(),
        "{line}"
    );
    if let Some(error) = line.get("error") {
        assert!(error["code"].is_i64(), "{line}");
        assert!(error["message"].is_string(), "{line}");
    }
}
