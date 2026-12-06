//! The protocol: the legacy handshake, the stateless revision, tools/list and tools/call,
//! driven by the scripted client.

use anchan_engine::Session;
use anchan_mcp::server::{
    INVALID_PARAMS, LEGACY_VERSIONS, META_CLIENT_CAPABILITIES, META_SERVER_INFO, META_VERSION,
    METHOD_NOT_FOUND, UNSUPPORTED_VERSION,
};
use anchan_mcp::testing::{Client, transcript};
use serde_json::{Value, json};

use crate::support::{TestResult, ask, assert_response, builtin, error_code, req};

#[test]
fn initialize_negotiates_the_version() {
    for (asked, answered) in [
        ("2025-11-25", "2025-11-25"),
        ("2025-06-18", "2025-06-18"),
        ("2025-03-26", LEGACY_VERSIONS[0]),
        ("1999-01-01", LEGACY_VERSIONS[0]),
        ("2026-07-28", LEGACY_VERSIONS[0]),
    ] {
        let r = ask(
            &mut builtin(),
            "initialize",
            json!({"protocolVersion": asked, "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}),
        );
        let result = &r["result"];
        assert_eq!(result["protocolVersion"], answered, "{asked}");
        assert_eq!(result["capabilities"]["tools"]["listChanged"], false);
        assert_eq!(result["serverInfo"]["name"], "anchan");
        assert_eq!(result["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
        assert!(result["instructions"].as_str().unwrap().contains("confirm"));
    }
    let r = ask(&mut builtin(), "initialize", json!({"capabilities": {}}));
    assert_eq!(error_code(&r), INVALID_PARAMS);
}

fn modern_meta(version: &str) -> Value {
    json!({ META_VERSION: version, META_CLIENT_CAPABILITIES: {} })
}

#[test]
fn discover_and_stateless_requests() {
    let r = ask(
        &mut builtin(),
        "server/discover",
        json!({"_meta": modern_meta("2026-07-28")}),
    );
    let result = &r["result"];
    assert_eq!(result["supportedVersions"], json!(["2026-07-28"]));
    assert_eq!(result["resultType"], "complete");
    assert_eq!(result["capabilities"]["tools"]["listChanged"], false);
    assert_eq!(result["_meta"][META_SERVER_INFO]["name"], "anchan");

    // Any request carrying the version in `_meta` is served without a handshake.
    let r = ask(
        &mut builtin(),
        "tools/list",
        json!({"_meta": modern_meta("2026-07-28")}),
    );
    assert_eq!(r["result"]["resultType"], "complete");
    assert!(!r["result"]["tools"].as_array().unwrap().is_empty());

    // Legacy requests have no resultType or server `_meta`.
    let r = ask(&mut builtin(), "tools/list", json!({}));
    assert!(r["result"].get("resultType").is_none());
}

#[test]
fn unsupported_or_incomplete_meta_is_refused() {
    let r = ask(
        &mut builtin(),
        "tools/list",
        json!({"_meta": modern_meta("1900-01-01")}),
    );
    assert_eq!(error_code(&r), UNSUPPORTED_VERSION);
    assert_eq!(r["error"]["data"]["requested"], "1900-01-01");
    let supported = r["error"]["data"]["supported"].as_array().unwrap();
    assert!(supported.contains(&json!("2026-07-28")));
    assert!(supported.contains(&json!("2025-11-25")));

    let r = ask(
        &mut builtin(),
        "tools/list",
        json!({"_meta": { META_VERSION: "2026-07-28" }}),
    );
    assert_eq!(error_code(&r), INVALID_PARAMS);
    let r = ask(
        &mut builtin(),
        "tools/list",
        json!({"_meta": { META_VERSION: 7 }}),
    );
    assert_eq!(error_code(&r), INVALID_PARAMS);
}

#[test]
fn ping_unknown_methods_and_cursors() {
    assert_eq!(ask(&mut builtin(), "ping", json!({}))["result"], json!({}));
    let r = ask(&mut builtin(), "resources/list", json!({}));
    assert_eq!(error_code(&r), METHOD_NOT_FOUND);
    let r = ask(&mut builtin(), "tools/list", json!({"cursor": "x"}));
    assert_eq!(error_code(&r), INVALID_PARAMS);
}

#[test]
fn notifications_get_no_answer() -> TestResult {
    let input = [
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 1}})
            .to_string(),
        json!({"jsonrpc": "2.0", "method": "tools/call", "params": {"name": "app_quit"}})
            .to_string(),
        // A response from the client: we never send requests, so it is ignored.
        json!({"jsonrpc": "2.0", "id": 9, "result": {}}).to_string(),
        String::new(),
        req(2, "ping", json!({})),
    ]
    .join("\n");
    let mut server = builtin();
    let (lines, _) = transcript(&mut server, input.as_bytes())?;
    assert_eq!(lines, [json!({"jsonrpc": "2.0", "id": 2, "result": {}})]);
    // A notification is never run, even when it names a tool.
    assert!(!server.quit_requested());
    Ok(())
}

#[test]
fn a_scripted_session_matches_the_engine() -> TestResult {
    // The client over in-process pipes: the server runs on its own thread.
    let (from_client, to_server) = std::io::pipe()?;
    let (from_server, to_client) = std::io::pipe()?;
    let thread = std::thread::spawn(move || {
        let mut server = builtin();
        let mut input = std::io::BufReader::new(from_client);
        let mut output = to_client;
        let mut log = Vec::new();
        server
            .serve(&mut input, &mut output, &mut log)
            .map(|()| log)
    });
    let mut client = Client::new(to_server, std::io::BufReader::new(from_server));
    let init = client.initialize()?;
    assert_eq!(init["protocolVersion"], LEGACY_VERSIONS[0]);
    let tools = client.tools()?;
    assert!(tools.iter().any(|t| t["name"] == "app_about"));

    let mut session = Session::new()?;
    let steps = [
        ("app.about", json!({})),
        ("settings.get", json!({"key": "nope.nope"})),
        ("app.commands", json!({"filter": "settings"})),
    ];
    for (id, params) in steps {
        let expected = serde_json::to_value(session.execute_envelope(id, params.clone()))?;
        assert_eq!(client.run(id, params)?, expected, "{id}");
    }
    let quit = client.run("app.quit", json!({}))?;
    assert_eq!(quit, json!({"ok": true, "result": {}}));
    // The server stops after app.quit, so the pipe closes.
    assert!(client.read_message().is_err());
    let log = thread.join().map_err(|_| "server thread panicked")??;
    assert!(String::from_utf8(log)?.contains("app.quit"));
    Ok(())
}

#[test]
fn every_output_line_is_a_response() -> TestResult {
    let input = [
        req(
            1,
            "initialize",
            json!({"protocolVersion": "2025-11-25", "capabilities": {}}),
        ),
        req(2, "tools/list", json!({})),
        req(3, "tools/call", json!({"name": "app_about"})),
        req(4, "tools/call", json!({"name": "nope"})),
    ]
    .join("\n");
    let (lines, _) = transcript(&mut builtin(), input.as_bytes())?;
    assert_eq!(lines.len(), 4);
    for (i, line) in lines.iter().enumerate() {
        assert_response(line);
        assert_eq!(line["id"], json!(i + 1));
    }
    Ok(())
}
