//! `anchan run <id>` prints the envelope `Session::execute_envelope` gives for the same input.

use anchan_fs::testing::TempDir;
use anchan_platform::RgbaImage;
use serde_json::{Value, json};

use crate::support::{TestResult, anchan, expected_one};

/// Runs `anchan run args...` and checks it prints `expected` for `(id, params)` and exits
/// with `code`.
fn same_as_session(args: &[&str], id: &str, params: Value, code: i32) -> TestResult {
    let mut full = vec!["run"];
    full.extend_from_slice(args);
    let out = anchan(&full)?;
    assert_eq!(out.code, Some(code), "{full:?}: {}", out.stderr);
    assert_eq!(out.json()?, expected_one(id, params)?, "{full:?}");
    assert!(out.stderr.is_empty(), "{}", out.stderr);
    Ok(())
}

#[test]
fn success_prints_the_ok_envelope() -> TestResult {
    same_as_session(&["app.about"], "app.about", Value::Null, 0)?;
    same_as_session(&["app.about", "--params", "{}"], "app.about", json!({}), 0)?;
    same_as_session(
        &["app.about", "--params", "null"],
        "app.about",
        Value::Null,
        0,
    )?;
    same_as_session(
        &["app.commands", "--params", r#"{"filter":"quit"}"#],
        "app.commands",
        json!({"filter": "quit"}),
        0,
    )?;
    let out = anchan(&["run", "app.about"])?;
    assert_eq!(out.json()?["result"]["name"], "Anchan");
    Ok(())
}

#[test]
fn failures_print_the_error_envelope_and_exit_1() -> TestResult {
    same_as_session(&["app.abuot"], "app.abuot", Value::Null, 1)?;
    same_as_session(
        &["app.about", "--params", r#"{"x":1}"#],
        "app.about",
        json!({"x": 1}),
        1,
    )?;
    same_as_session(
        &["app.about", "--params", "[1]"],
        "app.about",
        json!([1]),
        1,
    )?;
    let out = anchan(&["run", "app.abuot"])?;
    let got = out.json()?;
    assert_eq!(got["ok"], false);
    assert_eq!(got["error"]["code"], "unknown_command");
    assert_eq!(got["error"]["suggestions"][0], "app.about");
    Ok(())
}

#[test]
fn confirm_adds_confirm_true_to_the_params() -> TestResult {
    // No Destructive command exists yet; `app.about` rejecting the extra key shows the merge.
    same_as_session(
        &["app.about", "--confirm"],
        "app.about",
        json!({"confirm": true}),
        1,
    )?;
    same_as_session(
        &["app.commands", "--params", r#"{"filter":"x"}"#, "--confirm"],
        "app.commands",
        json!({"filter": "x", "confirm": true}),
        1,
    )?;
    Ok(())
}

#[test]
fn usage_errors_exit_2_with_nothing_on_stdout() -> TestResult {
    let cases: &[&[&str]] = &[
        &["run"],
        &["run", "app.about", "--params", "{"],
        &["run", "app.about", "--params"],
        &["run", "app.about", "app.quit"],
        &["run", "app.about", "--keep-going"],
        &["run", "app.about", "--wat"],
        &["run", "app.about", "--screen", "/no/such/anchan-screen.png"],
    ];
    for args in cases {
        let out = anchan(args)?;
        assert_eq!(out.code, Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {}", out.stdout);
        assert!(out.stderr.starts_with("anchan: "), "{}", out.stderr);
    }
    Ok(())
}

#[test]
fn screen_gives_the_session_a_fixture_screen() -> TestResult {
    let dir = TempDir::new("cli-screen")?;
    let png = dir.path().join("screen.png");
    std::fs::write(
        &png,
        RgbaImage::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255])?.to_png()?,
    )?;
    let png = png.to_str().ok_or("temp path is not UTF-8")?;
    same_as_session(&["app.about", "--screen", png], "app.about", Value::Null, 0)?;

    let not_png = dir.path().join("not.png");
    std::fs::write(&not_png, b"not a png")?;
    let out = anchan(&[
        "run",
        "app.about",
        "--screen",
        not_png.to_str().ok_or("utf-8")?,
    ])?;
    assert_eq!(out.code, Some(2));
    assert!(out.stderr.contains("--screen"), "{}", out.stderr);
    Ok(())
}
