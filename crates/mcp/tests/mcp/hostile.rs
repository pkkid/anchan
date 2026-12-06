//! Hostile input: the server answers or ignores every line, never panics, and writes only
//! JSON-RPC responses.

use anchan_mcp::server::{INVALID_PARAMS, INVALID_REQUEST, MAX_LINE, PARSE_ERROR};
use anchan_mcp::testing::transcript;
use proptest::prelude::*;
use serde_json::{Value, json};

use crate::support::{TestResult, assert_response, builtin, req};

/// Runs `line` then a ping, and returns the answers to `line` (the ping must still work).
fn answers(line: &[u8]) -> Vec<Value> {
    let mut input = line.to_vec();
    input.push(b'\n');
    input.extend_from_slice(req(99, "ping", json!({})).as_bytes());
    let (mut lines, _) = transcript(&mut builtin(), &input).unwrap();
    for l in &lines {
        assert_response(l);
    }
    let ping = lines.pop().unwrap();
    assert_eq!(ping, json!({"jsonrpc": "2.0", "id": 99, "result": {}}));
    lines
}

fn code_of(line: &[u8]) -> Option<i64> {
    let lines = answers(line);
    assert!(lines.len() <= 1, "{lines:?}");
    lines.first().map(|l| l["error"]["code"].as_i64().unwrap())
}

#[test]
fn malformed_lines_get_errors() {
    let table: &[(&[u8], i64)] = &[
        (b"{", PARSE_ERROR),
        (b"not json", PARSE_ERROR),
        (b"\xff\xfe{}", PARSE_ERROR),
        (b"[]", INVALID_REQUEST),
        (
            br#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#,
            INVALID_REQUEST,
        ),
        (b"null", INVALID_REQUEST),
        (b"42", INVALID_REQUEST),
        (br#""ping""#, INVALID_REQUEST),
        (
            br#"{"jsonrpc":"2.0","id":{},"method":"ping"}"#,
            INVALID_REQUEST,
        ),
        (
            br#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#,
            INVALID_REQUEST,
        ),
        (
            br#"{"jsonrpc":"2.0","id":true,"method":"ping"}"#,
            INVALID_REQUEST,
        ),
        (br#"{"jsonrpc":"2.0","id":1,"method":7}"#, INVALID_REQUEST),
        (br#"{"jsonrpc":"2.0","id":1}"#, INVALID_REQUEST),
        (
            br#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#,
            INVALID_REQUEST,
        ),
        (br#"{"id":1,"method":"ping"}"#, INVALID_REQUEST),
        (
            br#"{"jsonrpc":"2.0","id":1,"method":"ping","params":[1]}"#,
            INVALID_PARAMS,
        ),
        (
            br#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":"x"}"#,
            INVALID_PARAMS,
        ),
    ];
    for (line, code) in table {
        assert_eq!(
            code_of(line),
            Some(*code),
            "{}",
            String::from_utf8_lossy(line)
        );
    }
}

#[test]
fn unanswerable_lines_are_ignored() {
    for line in [
        &b""[..],
        b"   ",
        b"\r",
        br#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"app_quit"}}"#,
        br#"{"jsonrpc":"2.0","id":5,"error":{"code":1,"message":"x"}}"#,
        br#"{"jsonrpc":"2.0"}"#,
        br#"{}"#,
    ] {
        assert_eq!(code_of(line), None, "{}", String::from_utf8_lossy(line));
    }
}

#[test]
fn ids_are_echoed() {
    let lines = answers(br#"{"jsonrpc":"2.0","id":"abc","method":"nope"}"#);
    assert_eq!(lines[0]["id"], "abc");
    let lines = answers(br#"{"jsonrpc":"2.0","id":-1.5,"method":"ping"}"#);
    assert_eq!(lines[0]["id"], -1.5);
}

#[test]
fn deep_nesting_is_a_parse_error() {
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    assert_eq!(code_of(deep.as_bytes()), Some(PARSE_ERROR));
    let deep_params = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"app_about","arguments":{{"a":{}1{}}}}}}}"#,
        "[".repeat(10_000),
        "]".repeat(10_000)
    );
    assert_eq!(code_of(deep_params.as_bytes()), Some(PARSE_ERROR));
}

#[test]
fn huge_lines_are_skipped() -> TestResult {
    let mut huge = vec![b' '; MAX_LINE + 10];
    huge.extend_from_slice(b"{}");
    assert_eq!(code_of(&huge), Some(INVALID_REQUEST));
    // A huge line with no newline at the end of input is also dropped.
    let (lines, log) = transcript(&mut builtin(), &huge)?;
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["error"]["code"], INVALID_REQUEST);
    assert!(log.contains("skipped"), "{log}");
    Ok(())
}

#[test]
fn big_but_allowed_arguments_are_answered() {
    let filter = "x".repeat(1024 * 1024);
    let line = req(
        1,
        "tools/call",
        json!({"name": "command_list", "arguments": {"filter": filter}}),
    );
    let lines = answers(line.as_bytes());
    assert_eq!(
        lines[0]["result"]["structuredContent"]["result"]["commands"],
        json!([])
    );
}

fn arb_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<f64>()
            .prop_map(|f| serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number)),
        "[a-z_/.]{0,12}".prop_map(Value::from),
        prop_oneof![
            Just("initialize"),
            Just("tools/list"),
            Just("tools/call"),
            Just("ping"),
            Just("server/discover"),
            Just("app_about"),
            Just("command_batch"),
            Just("2.0"),
        ]
        .prop_map(Value::from),
    ];
    leaf.prop_recursive(4, 32, 6, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
            prop::collection::btree_map(
                prop_oneof![
                    Just("jsonrpc".to_owned()),
                    Just("id".to_owned()),
                    Just("method".to_owned()),
                    Just("params".to_owned()),
                    Just("name".to_owned()),
                    Just("arguments".to_owned()),
                    Just("_meta".to_owned()),
                    Just("protocolVersion".to_owned()),
                    Just("steps".to_owned()),
                    "[a-z]{1,6}",
                ],
                inner,
                0..6,
            )
            .prop_map(|m| Value::Object(m.into_iter().collect())),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(anchan_core::testing::proptest_cases()))]

    /// Random bytes: at most one answer, always a well-formed response, and the server keeps
    /// going.
    #[test]
    fn random_bytes_never_break_the_server(line in prop::collection::vec(any::<u8>(), 0..256)) {
        let line: Vec<u8> = line.into_iter().filter(|&b| b != b'\n').collect();
        prop_assert!(answers(&line).len() <= 1);
    }

    /// Random JSON shaped like messages, sent as `jsonrpc` 2.0 requests and as they are.
    #[test]
    fn random_messages_never_break_the_server(message in arb_json(), method in arb_json(), params in arb_json()) {
        prop_assert!(answers(message.to_string().as_bytes()).len() <= 1);
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        prop_assert!(answers(request.to_string().as_bytes()).len() <= 1);
        let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "command_batch", "arguments": params}});
        prop_assert!(answers(call.to_string().as_bytes()).len() <= 1);
    }
}
