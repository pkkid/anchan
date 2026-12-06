//! `anchan mcp` run as a subprocess and driven by the scripted MCP client.

use std::process::Command;

use anchan_engine::Session;
use anchan_fs::testing::TempDir;
use anchan_fs::{CONFIG_DIR_ENV, DATA_DIR_ENV};
use anchan_mcp::testing::{Spawned, spawn};
use anchan_mcp::tool_name;
use serde_json::json;

use crate::support::{TestResult, anchan};

/// Starts `anchan mcp` with its data and config dirs in `dirs`.
fn start(dirs: &TempDir) -> Result<Spawned, Box<dyn std::error::Error + Send + Sync>> {
    spawn(
        Command::new(env!("CARGO_BIN_EXE_anchan"))
            .arg("mcp")
            .env(DATA_DIR_ENV, dirs.path().join("data"))
            .env(CONFIG_DIR_ENV, dirs.path().join("config")),
    )
}

#[test]
fn mcp_serves_every_command_over_stdio() -> TestResult {
    let dirs = TempDir::new("mcp-test")?;
    let mut server = start(&dirs).map_err(|e| e.to_string())?;
    let client = &mut server.client;
    let init = client.initialize().map_err(|e| e.to_string())?;
    assert_eq!(init["serverInfo"]["name"], "anchan");

    let tools = client.tools().map_err(|e| e.to_string())?;
    let session = Session::new().map_err(|e| e.message)?;
    for spec in session.registry().iter() {
        assert!(
            tools.iter().any(|t| t["name"] == tool_name(spec.id)),
            "{} is not a tool",
            spec.id
        );
    }

    // A hostile line gets an error and the server carries on.
    client.send_line("{not json").map_err(|e| e.to_string())?;
    let error = client.read_message().map_err(|e| e.to_string())?;
    assert_eq!(error["error"]["code"], -32700);

    // Same envelopes as an in-process session given the same steps.
    let mut expected = Session::new().map_err(|e| e.message)?;
    for (id, params) in [
        ("app.about", json!({})),
        ("settings.set", json!({"key": "nope", "value": 1})),
    ] {
        let want = serde_json::to_value(expected.execute_envelope(id, params.clone()))?;
        let got = client.run(id, params).map_err(|e| e.to_string())?;
        assert_eq!(got, want, "{id}");
    }

    let done = server.finish().map_err(|e| e.to_string())?;
    assert_eq!(done.status.code(), Some(0), "{}", done.stderr);
    assert_eq!(done.rest, "", "stdout holds only answered responses");
    assert!(done.stderr.contains("not JSON"), "{}", done.stderr);
    Ok(())
}

#[test]
fn mcp_with_no_input_exits_cleanly() -> TestResult {
    let run = anchan(&["mcp"])?;
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stdout, "");
    Ok(())
}

#[test]
fn mcp_usage_errors() -> TestResult {
    let run = anchan(&["mcp", "--bogus"])?;
    assert_eq!(run.code, Some(2));
    assert_eq!(run.stdout, "");
    assert!(run.stderr.contains("unknown option '--bogus' for mcp"));
    let run = anchan(&["mcp", "--screen", "/nonexistent/anchan-m1-14.png"])?;
    assert_eq!(run.code, Some(2));
    assert_eq!(run.stdout, "");
    Ok(())
}
