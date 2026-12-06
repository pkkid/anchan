//! docs/commands.md lists exactly the registered commands, marked `available`.

use std::collections::{BTreeSet, HashMap};

use anchan_engine::Session;

const DOC: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/commands.md"
));

#[derive(Debug)]
struct Row {
    line: usize,
    ids: Vec<String>,
    label: String,
    effect: String,
    needs: Option<String>,
    status: String,
}

/// Splits a Markdown table row on `|`, keeping escaped `\|` inside cells.
fn cells(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = line.trim().trim_start_matches('|').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cur.push('|');
                chars.next();
            }
            '|' => out.push(std::mem::take(&mut cur).trim().to_owned()),
            _ => cur.push(c),
        }
    }
    out
}

fn backticked(cell: &str) -> Vec<String> {
    cell.split('`')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect()
}

/// Every row of every table whose header starts with `Id`.
fn rows() -> Vec<Row> {
    let mut rows = Vec::new();
    let mut header: Option<HashMap<String, usize>> = None;
    let mut lines = DOC.lines().enumerate().peekable();
    while let Some((n, line)) = lines.next() {
        if !line.starts_with('|') {
            header = None;
            continue;
        }
        let c = cells(line);
        if c.first().map(String::as_str) == Some("Id") {
            header = Some(c.iter().cloned().enumerate().map(|(i, h)| (h, i)).collect());
            lines.next(); // the |---| separator
            continue;
        }
        let Some(h) = &header else { continue };
        let get = |name: &str| h.get(name).and_then(|&i| c.get(i)).cloned();
        rows.push(Row {
            line: n + 1,
            ids: backticked(&c[0]),
            label: get("Label").unwrap_or_default(),
            effect: get("Effect").unwrap_or_default(),
            needs: get("Needs"),
            status: get("Status").unwrap_or_default(),
        });
    }
    rows
}

#[test]
fn every_row_has_a_known_status_and_valid_unique_ids() {
    let rows = rows();
    assert!(rows.len() > 50, "parsed only {} rows", rows.len());
    let mut seen = BTreeSet::new();
    for row in &rows {
        assert!(
            row.status == "available" || row.status == "planned",
            "line {}: status `{}`",
            row.line,
            row.status
        );
        assert!(!row.ids.is_empty(), "line {}: no id", row.line);
        for id in &row.ids {
            assert!(
                anchan_engine::registry::is_valid_id(id),
                "line {}: `{id}`",
                row.line
            );
            let area = id.split('.').next().unwrap_or_default();
            assert!(
                ["app", "snap", "pick", "palette", "ruler", "settings"].contains(&area),
                "line {}: area of `{id}`",
                row.line
            );
            assert!(
                seen.insert(id.clone()),
                "line {}: `{id}` listed twice",
                row.line
            );
        }
    }
}

#[test]
fn available_rows_are_exactly_the_registry() {
    let session = Session::new().unwrap();
    let registry = session.registry();
    let rows = rows();

    let mut available = BTreeSet::new();
    for row in rows.iter().filter(|r| r.status == "available") {
        for id in &row.ids {
            available.insert(id.as_str());
            let Some(spec) = registry.get(id) else {
                panic!(
                    "line {}: `{id}` is marked available but not registered",
                    row.line
                );
            };
            if row.ids.len() == 1 {
                assert_eq!(row.label, spec.label, "line {}: label of `{id}`", row.line);
            }
            let effect = row.effect.split_whitespace().next().unwrap_or_default();
            assert_eq!(
                effect,
                spec.effect.letter(),
                "line {}: effect of `{id}`",
                row.line
            );
            if let Some(needs) = &row.needs {
                assert_eq!(
                    needs,
                    spec.needs.abbrev(),
                    "line {}: needs of `{id}`",
                    row.line
                );
            }
        }
    }

    let registered: BTreeSet<&str> = registry.iter().map(|s| s.id).collect();
    let missing: Vec<_> = registered.difference(&available).collect();
    assert!(
        missing.is_empty(),
        "registered but not `available` in docs/commands.md: {missing:?}"
    );
}

#[test]
fn table_parser_handles_escaped_pipes() {
    let c = cells(r"| `app.open` | Open tool | `{ tool: snap \| pick }` | S | Wn | planned |");
    assert_eq!(c.len(), 6);
    assert_eq!(c[2], "`{ tool: snap | pick }`");
    assert_eq!(
        backticked("`snap.undo` / `snap.redo`"),
        ["snap.undo", "snap.redo"]
    );
}
