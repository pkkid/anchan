//! Top-level flags and usage errors of the built `shade` binary.

use std::process::Command;

use crate::support::{TestResult, shade};

#[test]
fn version_flag_prints_version() -> TestResult {
    let out = shade(&["--version"])?;
    assert_eq!(out.code, Some(0));
    assert_eq!(
        out.stdout,
        format!(
            "shade {} (io.github.pkkid.Shade)\n",
            env!("CARGO_PKG_VERSION")
        )
    );
    Ok(())
}

#[test]
fn help_lists_the_subcommands() -> TestResult {
    for args in [&[][..], &["--help"][..]] {
        let out = shade(args)?;
        assert_eq!(out.code, Some(0));
        assert!(out.stdout.starts_with("Usage: shade"), "{}", out.stdout);
        assert!(out.stdout.contains("shade commands"));
        assert!(out.stdout.contains("shade run <id>"));
    }
    Ok(())
}

#[test]
fn unknown_flag_fails_with_usage() -> TestResult {
    let out = shade(&["--bogus"])?;
    assert_eq!(out.code, Some(2));
    assert!(out.stderr.contains("Usage: shade"));
    assert!(out.stdout.is_empty());
    Ok(())
}

#[test]
fn shortcut_lines_are_usage_errors_for_now() -> TestResult {
    // `shade pick` (M2.19) and `shade snap` (M3.21) are tested in a private home in `pick.rs`
    // and `snap.rs`, never here, where they would reach the real desktop.
    for args in [&["ruler"][..]] {
        let out = shade(args)?;
        assert_eq!(out.code, Some(2), "{args:?}");
        assert!(out.stderr.contains("unknown command"), "{}", out.stderr);
        assert!(out.stdout.is_empty());
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn non_unicode_argument_is_reported_not_panicked() -> TestResult {
    use std::os::unix::ffi::OsStrExt;
    let bad = std::ffi::OsStr::from_bytes(b"--\xff");
    let out = Command::new(env!("CARGO_BIN_EXE_shade"))
        .arg(bad)
        .output()?;
    assert_eq!(out.status.code(), Some(2));
    Ok(())
}
