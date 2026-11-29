//! `shade run script.jsonl`: one envelope line per step, the same as running the steps in
//! order on one `Session`.
//!
//! A workflow is a list of `(id, params)` steps. [`check_workflow`] writes it as a script,
//! runs it, and compares every line with an in-process `Session`, so a new workflow (such as
//! the palette one, once the palette commands land) is one more list of steps.

use serde_json::{Value, json};
use shade_fs::testing::TempDir;

use crate::support::{Run, TestResult, expected, shade, shade_with_stdin};

type Step = (&'static str, Value);

fn script_text(steps: &[Step]) -> Result<String, serde_json::Error> {
    let mut text = String::new();
    for (id, params) in steps {
        text.push_str(&serde_json::to_string(
            &json!({"id": id, "params": params}),
        )?);
        text.push('\n');
    }
    Ok(text)
}

/// Runs `script` from a `.jsonl` file with `flags`.
fn run_file(script: impl AsRef<[u8]>, flags: &[&str]) -> Result<Run, Box<dyn std::error::Error>> {
    let dir = TempDir::new("cli-script")?;
    let path = dir.path().join("steps.jsonl");
    std::fs::write(&path, script.as_ref())?;
    let mut args = vec!["run", path.to_str().ok_or("temp path is not UTF-8")?];
    args.extend_from_slice(flags);
    shade(&args)
}

/// Runs the steps as a script and checks each printed line matches a `Session` running the
/// first `printed` steps, and the exit code.
fn check_script(steps: &[Step], flags: &[&str], printed: usize, code: i32) -> TestResult {
    let out = run_file(&script_text(steps)?, flags)?;
    assert_eq!(out.code, Some(code), "{}", out.stderr);
    let want = expected(&steps[..printed])?;
    assert_eq!(out.lines()?, want);
    Ok(())
}

/// A workflow that must succeed end to end.
fn check_workflow(steps: &[Step]) -> TestResult {
    check_script(steps, &[], steps.len(), 0)
}

#[test]
fn app_workflow_end_to_end() -> TestResult {
    // #17 (palette commands) and #22/#23 extend this with a palette workflow.
    check_workflow(&[
        ("app.about", json!({})),
        ("app.commands", json!({"filter": "about"})),
        ("app.commands", Value::Null),
        ("app.quit", json!({})),
    ])
}

#[test]
fn stops_on_the_first_error() -> TestResult {
    let steps = [
        ("app.about", Value::Null),
        ("app.nope", Value::Null),
        ("app.about", json!({"x": 1})),
        ("app.about", Value::Null),
    ];
    check_script(&steps, &[], 2, 1)?;
    check_script(&steps, &["--keep-going"], 4, 1)
}

#[test]
fn stops_after_quit() -> TestResult {
    let steps = [("app.quit", Value::Null), ("app.about", Value::Null)];
    check_script(&steps, &[], 1, 0)
}

#[test]
fn reads_stdin_and_skips_blank_lines() -> TestResult {
    let script = "{\"id\": \"app.about\"}\n\n   \n{\"id\": \"app.commands\", \"params\": {\"filter\": \"quit\"}}\n";
    let out = shade_with_stdin(&["run", "-"], script)?;
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    let want = expected(&[
        ("app.about", Value::Null),
        ("app.commands", json!({"filter": "quit"})),
    ])?;
    assert_eq!(out.lines()?, want);
    Ok(())
}

#[test]
fn bad_lines_print_bad_params() -> TestResult {
    let script = b"{\"id\": \"app.about\"}\nnot json\n{\"params\": {}}\n{\"id\": \"app.about\", \"extra\": 1}\n{\"id\": \"\xff\"}\n";
    let out = run_file(script, &["--keep-going"])?;
    assert_eq!(out.code, Some(1));
    let lines = out.lines()?;
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[0]["ok"], true);
    for (n, line) in lines.iter().enumerate().skip(1) {
        assert_eq!(line["ok"], false);
        assert_eq!(line["error"]["code"], "bad_params");
        let message = line["error"]["message"].as_str().unwrap_or("");
        assert!(
            message.starts_with(&format!("script line {}:", n + 1)),
            "{message}"
        );
    }

    let out = run_file("not json\n{\"id\": \"app.about\"}\n", &[])?;
    assert_eq!(out.code, Some(1));
    assert_eq!(out.lines()?.len(), 1);
    Ok(())
}

#[test]
fn empty_script_succeeds_with_no_output() -> TestResult {
    let out = run_file("", &[])?;
    assert_eq!(out.code, Some(0));
    assert!(out.stdout.is_empty());
    Ok(())
}

#[test]
fn missing_script_is_a_usage_error() -> TestResult {
    let dir = TempDir::new("cli-script-missing")?;
    let path = dir.path().join("absent.jsonl");
    let out = shade(&["run", path.to_str().ok_or("utf-8")?])?;
    assert_eq!(out.code, Some(2));
    assert!(out.stderr.contains("cannot read script"), "{}", out.stderr);
    assert!(out.stdout.is_empty());
    Ok(())
}

#[test]
fn undo_and_redo_with_empty_history_match_the_session() -> TestResult {
    // Nothing to undo yet, so each step is `disabled`; the palette workflow (#17) will undo
    // real edits.
    let steps = [
        ("palette.undo", Value::Null),
        ("palette.redo", Value::Null),
        ("pick.undo", Value::Null),
        ("pick.redo", Value::Null),
    ];
    check_script(&steps, &["--keep-going"], steps.len(), 1)
}
