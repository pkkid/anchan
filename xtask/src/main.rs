//! `cargo xtask`: Anchan's project tooling. `cargo xtask ci` is the local gate.
#![forbid(unsafe_code)]

mod ci;
mod deps;
mod layers;
mod test_layout;
#[cfg(test)]
mod testing;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
usage: cargo xtask <task> [options]

tasks:
  ci [--quick | --deep]
                 the local gate: fmt, clippy, test, layers, deps, test-layout
                 --quick skips heavy tests (#[ignore = \"heavy: ...\"])
                 --deep runs 1024 cases per property test (ANCHAN_DEEP_TESTS=1)
  fmt | clippy | test | layers | deps | test-layout
                 run one step of the gate on its own (test also takes --quick or --deep)
  help           show this message";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse(&args) {
        Ok(Some((steps, mode))) => {
            let ctx = ci::Ctx {
                mode,
                ..ci::Ctx::new(workspace_root())
            };
            let report = ci::run_steps(&ctx, &steps);
            print!("{}", report.summary());
            if report.passed() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Ok(None) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("xtask: {why}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// Turns the arguments into the steps to run and the test mode. `None` means show help.
fn parse(args: &[String]) -> Result<Option<(Vec<ci::Step>, ci::Mode)>, String> {
    let Some((task, rest)) = args.split_first() else {
        return Ok(None);
    };
    let mut mode = None;
    for arg in rest {
        let wanted = match arg.as_str() {
            "--quick" if task == "ci" || task == "test" => ci::Mode::Quick,
            "--deep" if task == "ci" || task == "test" => ci::Mode::Deep,
            other => return Err(format!("unknown option `{other}` for `{task}`")),
        };
        if mode.is_some_and(|m| m != wanted) {
            return Err("--quick and --deep cannot be used together".into());
        }
        mode = Some(wanted);
    }
    let mode = mode.unwrap_or_default();
    match task.as_str() {
        "help" | "-h" | "--help" => Ok(None),
        "ci" => Ok(Some((ci::STEPS.to_vec(), mode))),
        name => match ci::step(name) {
            Some(step) => Ok(Some((vec![step], mode))),
            None => Err(format!("unknown task `{name}`")),
        },
    }
}

/// The workspace root: the folder above this crate.
fn workspace_root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.parent().unwrap_or(here).to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(args: &[&str]) -> Result<Option<(Vec<&'static str>, ci::Mode)>, String> {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        parse(&args).map(|o| o.map(|(s, q)| (s.iter().map(|s| s.name).collect(), q)))
    }

    #[test]
    fn ci_runs_every_step() {
        let (steps, mode) = names(&["ci"]).unwrap().unwrap();
        assert_eq!(
            steps,
            ["fmt", "clippy", "test", "layers", "deps", "test-layout"]
        );
        assert_eq!(mode, ci::Mode::Full);
        assert_eq!(
            names(&["ci", "--quick"]).unwrap().unwrap().1,
            ci::Mode::Quick
        );
        assert_eq!(names(&["ci", "--deep"]).unwrap().unwrap().1, ci::Mode::Deep);
        assert_eq!(
            names(&["test", "--deep"]).unwrap().unwrap().1,
            ci::Mode::Deep
        );
    }

    #[test]
    fn single_checks_are_subcommands() {
        for name in ["layers", "deps", "test-layout", "fmt"] {
            assert_eq!(names(&[name]).unwrap().unwrap().0, [name]);
        }
    }

    #[test]
    fn bad_input_is_rejected() {
        assert!(names(&["nope"]).is_err());
        assert!(names(&["deps", "--quick"]).is_err());
        assert!(names(&["deps", "--deep"]).is_err());
        assert!(names(&["ci", "--quick", "--deep"]).is_err());
        assert!(names(&["ci", "--fast"]).is_err());
        assert_eq!(names(&[]).unwrap(), None);
    }

    #[test]
    fn root_is_the_workspace() {
        assert!(workspace_root().join("Cargo.toml").is_file());
        assert!(workspace_root().join("xtask").is_dir());
    }
}
