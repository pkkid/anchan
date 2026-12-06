//! The M1 exit check (docs/plan.md): an agent creates a palette, adds and adjusts colors and
//! exports a `.gpl` purely through MCP, driving the real `anchan mcp` binary.
//!
//! The export is compared byte for byte with `golden/acceptance.gpl`. After an intended change
//! to the palette or the `.gpl` writer, regenerate it with
//! `ANCHAN_BLESS=1 cargo test -p anchan --test anchan acceptance`, then review the diff. Without
//! `ANCHAN_BLESS` the test only compares and never writes the golden file.

use std::path::{Path, PathBuf};
use std::process::Command;

use anchan_fs::testing::TempDir;
use anchan_fs::{CONFIG_DIR_ENV, CONFIG_FILE, DATA_DIR_ENV};
use anchan_mcp::testing::{Client, Spawned, spawn};
use serde_json::{Value, json};

use crate::support::TestResult;

type McpResult<T> = Result<T, Box<dyn std::error::Error>>;

/// Where the checked-in golden export lives.
fn golden_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("anchan")
        .join("golden")
        .join("acceptance.gpl")
}

/// Calls `tool` by name and returns its result, failing on a protocol error or `isError`.
fn call<W: std::io::Write, R: std::io::BufRead>(
    client: &mut Client<W, R>,
    tool: &str,
    arguments: Value,
) -> McpResult<Value> {
    let result = client.call(tool, arguments).map_err(|e| e.to_string())?;
    if result["isError"] != false {
        return Err(format!("{tool} failed: {result}").into());
    }
    let envelope = &result["structuredContent"];
    // The text content mirrors the structured envelope.
    let text: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap_or(""))?;
    assert_eq!(
        &text, envelope,
        "{tool}: text and structured content differ"
    );
    Ok(envelope.clone())
}

/// `(name, hex)` for each color of a palette result.
fn colors(palette: &Value) -> Vec<(String, String)> {
    palette["colors"]
        .as_array()
        .map(|colors| {
            colors
                .iter()
                .map(|c| {
                    let name = c["name"].as_str().unwrap_or_default().to_owned();
                    let hex = c["color"]["hex"].as_str().unwrap_or_default().to_owned();
                    (name, hex)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn path_text(path: &Path) -> McpResult<&str> {
    path.to_str()
        .ok_or_else(|| format!("temp path is not UTF-8: {}", path.display()).into())
}

/// Starts `anchan mcp` with its data dir in `dirs` and its config dir at `config_dir`.
fn start(dirs: &TempDir, config_dir: &Path) -> McpResult<Spawned> {
    Ok(spawn(
        Command::new(env!("CARGO_BIN_EXE_anchan"))
            .arg("mcp")
            .env(DATA_DIR_ENV, dirs.path().join("data"))
            .env(CONFIG_DIR_ENV, config_dir),
    )
    .map_err(|e| e.to_string())?)
}

#[test]
fn palette_workflow_over_mcp() -> TestResult {
    let dirs = TempDir::new("acceptance")?;
    let config_dir = dirs.path().join("config");
    let mut server = start(&dirs, &config_dir)?;
    let client = &mut server.client;
    client.initialize().map_err(|e| e.to_string())?;

    // The agent discovers the per-command tools it is about to use.
    let tools = client.tools().map_err(|e| e.to_string())?;
    for name in [
        "palette_create",
        "palette_color_add",
        "palette_color_set",
        "palette_color_rename",
        "palette_export",
        "palette_import",
        "palette_get",
        "command_batch",
    ] {
        assert!(
            tools.iter().any(|t| t["name"] == name),
            "{name} is not in tools/list"
        );
    }

    // Create a palette with one color, then add more one by one and in a batch.
    let created = call(
        client,
        "palette_create",
        json!({"name": "Brand", "colors": ["#1e66f5"]}),
    )?;
    assert_eq!(created["result"]["name"], "Brand");
    assert_eq!(created["result"]["active"], true);
    call(
        client,
        "palette_color_add",
        json!({"palette": "Brand", "color": "#d20f39", "name": "Danger"}),
    )?;
    call(
        client,
        "palette_color_add",
        json!({"palette": "Brand", "color": "rgb(64 160 43)"}),
    )?;
    let batch = call(
        client,
        "command_batch",
        json!({"steps": [
            {"id": "palette.color.add", "params": {"color": "#fe640b", "name": "Warning"}},
            {"id": "palette.color.add", "params": {"color": "hsl(266 85% 58%)"}},
        ]}),
    )?;
    assert_eq!(batch["ok"], true, "{batch}");

    // Adjust the third color in OKLCH and rename the first.
    let set = call(
        client,
        "palette_color_set",
        json!({"palette": "Brand", "index": 2, "color": "oklch(70% 0.15 145)"}),
    )?;
    assert_eq!(set["result"]["index"], 2);
    let renamed = call(
        client,
        "palette_color_rename",
        json!({"palette": "Brand", "index": 0, "name": "Primary"}),
    )?;
    let palette = &renamed["result"]["palette"];
    let want = colors(palette);
    assert_eq!(want.len(), 5, "{palette}");
    assert_eq!(want[0].0, "Primary");
    assert_eq!(want[1], ("Danger".to_owned(), "#D20F39".to_owned()));
    assert_ne!(
        want[2].1, "#40A02B",
        "the OKLCH adjustment changed the color"
    );
    assert_eq!(want[3].0, "Warning");

    // Export, and compare the bytes with the golden file.
    let export_path = dirs.path().join("acceptance.gpl");
    let exported = call(
        client,
        "palette_export",
        json!({"name": "Brand", "path": path_text(&export_path)?}),
    )?;
    assert_eq!(exported["result"]["format"], "gpl");
    assert_eq!(exported["result"]["colors"], 5);
    let bytes = std::fs::read(&export_path)?;
    assert_eq!(exported["result"]["bytes"], bytes.len());
    let golden = golden_path();
    if std::env::var_os("ANCHAN_BLESS").is_some_and(|v| v == "1") {
        std::fs::write(&golden, &bytes)?;
    }
    let want_bytes = std::fs::read(&golden).map_err(|e| {
        format!(
            "{}: {e} (run with ANCHAN_BLESS=1 to create it)",
            golden.display()
        )
    })?;
    assert!(
        bytes == want_bytes,
        "export differs from {}\n--- got ---\n{}\n--- golden ---\n{}",
        golden.display(),
        String::from_utf8_lossy(&bytes),
        String::from_utf8_lossy(&want_bytes),
    );

    // Re-import under a new name; it matches the original color for color.
    let imported = call(
        client,
        "palette_import",
        json!({"path": path_text(&export_path)?, "name": "Brand again"}),
    )?;
    assert_eq!(imported["result"]["format"], "gpl");
    assert_eq!(imported["result"]["name"], "Brand again");
    assert_eq!(colors(&imported["result"]), want);
    let original = call(client, "palette_get", json!({"name": "Brand"}))?;
    assert_eq!(colors(&original["result"]), want);

    let done = server.finish().map_err(|e| e.to_string())?;
    assert_eq!(done.status.code(), Some(0), "{}", done.stderr);
    assert_eq!(done.rest, "", "stdout holds only answered responses");

    // anchan.json on disk holds both palettes, with the names given over MCP.
    let config: Value = serde_json::from_slice(&std::fs::read(config_dir.join(CONFIG_FILE))?)?;
    let items = config["palettes"]["items"]
        .as_array()
        .ok_or_else(|| format!("no palettes in anchan.json: {config}"))?;
    let names: Vec<&str> = items.iter().filter_map(|p| p["name"].as_str()).collect();
    assert_eq!(names, ["Brand", "Brand again"]);
    for item in items {
        let saved: Vec<&str> = item["colors"]
            .as_array()
            .map(|c| c.iter().filter_map(|c| c["name"].as_str()).collect())
            .unwrap_or_default();
        let given: Vec<&str> = want.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(saved, given, "{item}");
    }

    // A new server on the same dirs reads the palette back from that file.
    let mut again = start(&dirs, &config_dir)?;
    again.client.initialize().map_err(|e| e.to_string())?;
    let reloaded = call(&mut again.client, "palette_get", json!({"name": "Brand"}))?;
    assert_eq!(colors(&reloaded["result"]), want);
    assert_eq!(reloaded["result"]["active"], true);
    let done = again.finish().map_err(|e| e.to_string())?;
    assert_eq!(done.status.code(), Some(0), "{}", done.stderr);
    Ok(())
}
