//! The Shade desktop binary and CLI in one executable.
#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::io::Write;
use std::process::ExitCode;

use shade_core::app;

/// What the command line asked for.
#[derive(Debug, PartialEq, Eq)]
enum Action {
    Version,
    Help,
    Unknown(String),
}

fn parse<I: IntoIterator<Item = OsString>>(args: I) -> Action {
    let first = args.into_iter().next();
    match first.as_ref().map(|arg| arg.to_string_lossy()).as_deref() {
        Some("--version" | "-V") => Action::Version,
        None | Some("--help" | "-h") => Action::Help,
        Some(other) => Action::Unknown(other.to_owned()),
    }
}

fn version_line() -> String {
    format!("{} {} ({})", app::BIN_NAME, app::VERSION, app::APP_ID)
}

const USAGE: &str = "Usage: shade [--version | --help]";

fn main() -> ExitCode {
    let action = parse(std::env::args_os().skip(1));
    let (text, code, to_stderr) = match action {
        Action::Version => (version_line(), ExitCode::SUCCESS, false),
        Action::Help => (USAGE.to_owned(), ExitCode::SUCCESS, false),
        Action::Unknown(arg) => (
            format!("shade: unknown argument '{arg}'\n{USAGE}"),
            ExitCode::from(2),
            true,
        ),
    };
    let written = if to_stderr {
        writeln!(std::io::stderr(), "{text}")
    } else {
        writeln!(std::io::stdout(), "{text}")
    };
    // A closed pipe is not worth a panic; report it through the exit code.
    match written {
        Ok(()) => code,
        Err(_) => ExitCode::FAILURE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn parses_version_flags() {
        assert_eq!(parse(args(&["--version"])), Action::Version);
        assert_eq!(parse(args(&["-V"])), Action::Version);
    }

    #[test]
    fn no_args_or_help_shows_usage() {
        assert_eq!(parse(args(&[])), Action::Help);
        assert_eq!(parse(args(&["--help"])), Action::Help);
    }

    #[test]
    fn unknown_args_are_reported() {
        assert_eq!(
            parse(args(&["--bogus"])),
            Action::Unknown("--bogus".to_owned())
        );
    }

    #[test]
    fn version_line_uses_app_constants() {
        assert_eq!(
            version_line(),
            format!(
                "shade {} (io.github.pkkid.Shade)",
                env!("CARGO_PKG_VERSION")
            )
        );
    }
}
