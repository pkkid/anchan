//! End-to-end checks of the built `shade` binary.

use std::error::Error;
use std::process::{Command, Output};

type TestResult = Result<(), Box<dyn Error>>;

fn shade(args: &[&str]) -> std::io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_shade"))
        .args(args)
        .output()
}

#[test]
fn version_flag_prints_version() -> TestResult {
    let out = shade(&["--version"])?;
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout)?;
    assert_eq!(stdout, format!("shade {}\n", env!("CARGO_PKG_VERSION")));
    Ok(())
}

#[test]
fn unknown_flag_fails_with_usage() -> TestResult {
    let out = shade(&["--bogus"])?;
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8(out.stderr)?;
    assert!(stderr.contains("Usage: shade"));
    Ok(())
}
