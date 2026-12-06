//! Top-level flags and usage errors of the built `anchan` binary.

use std::process::Command;

use crate::support::{TestResult, anchan};

#[test]
fn version_flag_prints_version() -> TestResult {
    let out = anchan(&["--version"])?;
    assert_eq!(out.code, Some(0));
    assert_eq!(
        out.stdout,
        format!(
            "anchan {} (io.github.pkkid.Anchan)\n",
            env!("CARGO_PKG_VERSION")
        )
    );
    Ok(())
}

#[test]
fn help_lists_the_subcommands() -> TestResult {
    for args in [&[][..], &["--help"][..]] {
        let out = anchan(args)?;
        assert_eq!(out.code, Some(0));
        assert!(out.stdout.starts_with("Usage: anchan"), "{}", out.stdout);
        assert!(out.stdout.contains("anchan commands"));
        assert!(out.stdout.contains("anchan run <id>"));
    }
    Ok(())
}

#[test]
fn unknown_flag_fails_with_usage() -> TestResult {
    let out = anchan(&["--bogus"])?;
    assert_eq!(out.code, Some(2));
    assert!(out.stderr.contains("Usage: anchan"));
    assert!(out.stdout.is_empty());
    Ok(())
}

#[test]
fn unknown_command_fails_with_usage() -> TestResult {
    // The shortcut lines `anchan pick`, `anchan snap` and `anchan ruler` are tested in a private
    // home in `pick.rs`, `snap.rs` and `ruler.rs`, never here, where they would reach the
    // real desktop.
    let out = anchan(&["bogus"])?;
    assert_eq!(out.code, Some(2));
    assert!(out.stderr.contains("unknown command"), "{}", out.stderr);
    assert!(out.stdout.is_empty());
    Ok(())
}

#[cfg(unix)]
#[test]
fn non_unicode_argument_is_reported_not_panicked() -> TestResult {
    use std::os::unix::ffi::OsStrExt;
    let bad = std::ffi::OsStr::from_bytes(b"--\xff");
    let out = Command::new(env!("CARGO_BIN_EXE_anchan"))
        .arg(bad)
        .output()?;
    assert_eq!(out.status.code(), Some(2));
    Ok(())
}
