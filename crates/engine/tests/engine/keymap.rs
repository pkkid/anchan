//! The built-in keymap against docs/commands.md (Keys), and the Ctrl+Z split between the Pick
//! color and the palettes library.

#![cfg(test)]

use serde_json::Value;
use shade_engine::keymap::{EXTRA, ExtraBinding};
use shade_engine::{Context, Keymap, Registry, Session};

const DOC: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/commands.md"
));

/// One row of the Keys table: context, key, command id, params.
#[derive(Debug)]
struct KeyRow {
    line: usize,
    context: Context,
    key: String,
    id: String,
    params: Value,
}

fn context(name: &str) -> Option<Context> {
    Context::ALL.into_iter().find(|c| c.as_str() == name)
}

/// The rows of the table under `## Keys`.
fn key_rows() -> Vec<KeyRow> {
    let mut rows = Vec::new();
    let mut in_section = false;
    for (n, line) in DOC.lines().enumerate() {
        if line.starts_with("## ") {
            in_section = line == "## Keys";
            continue;
        }
        if !in_section || !line.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = line
            .trim()
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if cells.first() == Some(&"Context") || cells.first().is_some_and(|c| c.starts_with("---"))
        {
            continue;
        }
        assert_eq!(cells.len(), 4, "line {}: {line}", n + 1);
        let ctx = context(cells[0])
            .unwrap_or_else(|| panic!("line {}: unknown context `{}`", n + 1, cells[0]));
        let params = serde_json::from_str(cells[3].trim_matches('`'))
            .unwrap_or_else(|e| panic!("line {}: params: {e}", n + 1));
        rows.push(KeyRow {
            line: n + 1,
            context: ctx,
            key: cells[1].to_owned(),
            id: cells[2].trim_matches('`').to_owned(),
            params,
        });
    }
    rows
}

#[test]
fn the_builtin_keymap_builds() {
    let map = Keymap::builtin().unwrap();
    assert!(!map.bindings().is_empty());
}

#[test]
fn every_key_in_the_catalogue_resolves_to_its_command() {
    let map = Keymap::builtin().unwrap();
    let rows = key_rows();
    assert!(rows.len() >= 5, "parsed only {} key rows", rows.len());
    for row in &rows {
        let b = map
            .resolve(row.context, &row.key)
            .unwrap_or_else(|| panic!("line {}: {} binds nothing", row.line, row.key));
        assert_eq!(b.id, row.id, "line {}", row.line);
        assert_eq!(b.params, row.params, "line {}", row.line);
        assert_eq!(
            b.context, row.context,
            "line {}: resolved via global",
            row.line
        );
    }
    // And every binding is listed, so the table is the whole keymap.
    for b in map.bindings() {
        assert!(
            rows.iter().any(|r| r.context == b.context
                && r.id == b.id
                && r.params == b.params
                && map.resolve(r.context, &r.key) == Some(b)),
            "{} in {} (`{}`) is missing from docs/commands.md Keys",
            b.accel,
            b.context.as_str(),
            b.id
        );
    }
}

#[test]
fn ctrl_z_is_palette_undo_only_in_the_palettes_library() {
    let map = Keymap::builtin().unwrap();
    let id = |c, k| map.resolve(c, k).map(|b| b.id);
    assert_eq!(id(Context::Palettes, "Ctrl+Z"), Some("palette.undo"));
    assert_eq!(id(Context::Palettes, "Ctrl+Shift+Z"), Some("palette.redo"));
    assert_eq!(id(Context::Palettes, "shift+ctrl+z"), Some("palette.redo"));
    assert_eq!(id(Context::Pick, "Ctrl+Z"), Some("pick.undo"));
    assert_eq!(id(Context::Pick, "Ctrl+Shift+Z"), Some("pick.redo"));
    for c in Context::ALL {
        if c != Context::Palettes {
            assert_ne!(id(c, "Ctrl+Z"), Some("palette.undo"), "{}", c.as_str());
        }
    }
    // Global keys reach every context.
    for c in Context::ALL {
        assert_eq!(id(c, "Ctrl+Q"), Some("app.quit"), "{}", c.as_str());
    }
}

#[test]
fn the_resolved_binding_runs_through_execute() {
    let map = Keymap::builtin().unwrap();
    let mut s = Session::new().unwrap();
    s.execute("pick.set", serde_json::json!({"value": "#ff0000"}))
        .unwrap();
    let b = map.resolve(Context::Pick, "Ctrl+Z").unwrap();
    s.execute(b.id, b.params.clone()).unwrap();
    assert_eq!(s.pick().color().to_rgba8(), [0x35, 0x84, 0xe4, 255]);
}

#[test]
fn a_duplicate_accel_in_one_context_fails_the_build() {
    let clash = [
        EXTRA.to_vec(),
        vec![ExtraBinding {
            context: Context::Palettes,
            accel: "CONTROL+z",
            id: "pick.undo",
            params: "{}",
        }],
    ]
    .concat();
    let err = Keymap::new(&Registry::builtin().unwrap(), &clash).unwrap_err();
    assert!(err.message.contains("bound twice"), "{}", err.message);
}
