//! The local gate: runs every step in order, prints a pass/fail line per step and reports
//! which steps failed.
//!
//! A step is a name plus `fn(&Ctx) -> StepResult`. Every step runs even after an earlier one
//! fails, so one run shows everything that needs fixing.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// What a step reports: `Ok` to pass, `Err` with a one-line reason to fail.
pub type StepResult = Result<(), String>;

/// Everything a step needs to know about the run.
#[derive(Debug, Clone)]
pub struct Ctx {
    /// Root of the Cargo workspace being checked.
    pub root: PathBuf,
    /// Skip heavy tests (those marked `#[ignore = "heavy: ..."]`).
    pub quick: bool,
    /// Silence child process output and step notes (used by tests).
    pub quiet: bool,
    /// Build directory for nested cargo runs; `None` keeps cargo's default.
    pub target_dir: Option<PathBuf>,
}

impl Ctx {
    /// A context for the given workspace with default settings.
    pub fn new(root: PathBuf) -> Self {
        Ctx {
            root,
            quick: false,
            quiet: false,
            target_dir: None,
        }
    }

    /// Prints a note for the user unless the run is quiet.
    pub fn say(&self, msg: &str) {
        if !self.quiet {
            println!("{msg}");
        }
    }

    /// A `cargo` command that runs in the workspace root and honours `quiet` and `target_dir`.
    pub fn cargo(&self) -> Command {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
        let mut cmd = Command::new(cargo);
        cmd.current_dir(&self.root);
        if let Some(dir) = &self.target_dir {
            cmd.env("CARGO_TARGET_DIR", dir);
        }
        if self.quiet {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
        cmd
    }

    /// Runs `cmd` and turns a non-zero exit into an `Err` that names the command.
    pub fn run_cmd(&self, label: &str, mut cmd: Command) -> StepResult {
        self.say(&format!("$ {label}"));
        match cmd.status() {
            Ok(status) if status.success() => Ok(()),
            Ok(status) => Err(format!("`{label}` failed ({status})")),
            Err(err) => Err(format!("could not start `{label}`: {err}")),
        }
    }
}

/// One named step of the gate.
#[derive(Clone, Copy)]
pub struct Step {
    pub name: &'static str,
    pub run: fn(&Ctx) -> StepResult,
}

/// The full gate, in order.
pub const STEPS: &[Step] = &[
    Step {
        name: "fmt",
        run: fmt,
    },
    Step {
        name: "clippy",
        run: clippy,
    },
    Step {
        name: "test",
        run: test,
    },
    Step {
        name: "layers",
        run: crate::layers::run,
    },
    Step {
        name: "deps",
        run: crate::deps::run,
    },
    Step {
        name: "test-layout",
        run: crate::test_layout::run,
    },
];

/// Looks up a step by name.
pub fn step(name: &str) -> Option<Step> {
    STEPS.iter().copied().find(|s| s.name == name)
}

/// The outcome of a run: each step's name and result, in order.
#[derive(Debug, Default)]
pub struct Report {
    pub results: Vec<(&'static str, StepResult)>,
}

impl Report {
    /// Names of the steps that failed.
    pub fn failed(&self) -> Vec<&'static str> {
        self.results
            .iter()
            .filter(|(_, r)| r.is_err())
            .map(|(n, _)| *n)
            .collect()
    }

    pub fn passed(&self) -> bool {
        self.failed().is_empty()
    }

    /// The summary block printed at the end of a run.
    pub fn summary(&self) -> String {
        let mut out = String::from("\nsummary\n");
        for (name, result) in &self.results {
            match result {
                Ok(()) => out.push_str(&format!("  PASS  {name}\n")),
                Err(why) => out.push_str(&format!("  FAIL  {name}: {why}\n")),
            }
        }
        let failed = self.failed();
        if failed.is_empty() {
            out.push_str("result: passed\n");
        } else {
            out.push_str(&format!("result: FAILED ({})\n", failed.join(", ")));
        }
        out
    }
}

/// Runs `steps` in order and collects the results. Every step runs even if one fails.
pub fn run_steps(ctx: &Ctx, steps: &[Step]) -> Report {
    let mut report = Report::default();
    for step in steps {
        ctx.say(&format!("\n== {} ==", step.name));
        report.results.push((step.name, (step.run)(ctx)));
    }
    report
}

fn fmt(ctx: &Ctx) -> StepResult {
    let mut cmd = ctx.cargo();
    cmd.args(["fmt", "--all", "--", "--check"]);
    ctx.run_cmd("cargo fmt --all -- --check", cmd)
}

fn clippy(ctx: &Ctx) -> StepResult {
    let mut cmd = ctx.cargo();
    cmd.args([
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ]);
    ctx.run_cmd("cargo clippy --workspace --all-targets -- -D warnings", cmd)
}

fn test(ctx: &Ctx) -> StepResult {
    let (label, cmd) = test_command(ctx);
    ctx.run_cmd(label, cmd)
}

/// The test step's command. The full gate also runs heavy tests and sets
/// `SHADE_FULL_TESTS=1`, so property tests use their large case count.
fn test_command(ctx: &Ctx) -> (&'static str, Command) {
    let mut cmd = ctx.cargo();
    cmd.args(["test", "--workspace"]);
    if ctx.quick {
        ("cargo test --workspace", cmd)
    } else {
        cmd.args(["--", "--include-ignored"]);
        cmd.env("SHADE_FULL_TESTS", "1");
        (
            "SHADE_FULL_TESTS=1 cargo test --workspace -- --include-ignored",
            cmd,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn pass(_: &Ctx) -> StepResult {
        Ok(())
    }

    fn fail(_: &Ctx) -> StepResult {
        Err("broken".into())
    }

    fn quiet_ctx(root: PathBuf) -> Ctx {
        Ctx {
            quiet: true,
            ..Ctx::new(root)
        }
    }

    #[test]
    fn steps_run_in_the_documented_order() {
        let names: Vec<_> = STEPS.iter().map(|s| s.name).collect();
        assert_eq!(
            names,
            ["fmt", "clippy", "test", "layers", "deps", "test-layout"]
        );
    }

    #[test]
    fn every_step_runs_and_failures_are_named() {
        let steps = [
            Step {
                name: "a",
                run: pass,
            },
            Step {
                name: "b",
                run: fail,
            },
            Step {
                name: "c",
                run: pass,
            },
        ];
        let report = run_steps(&quiet_ctx(PathBuf::from(".")), &steps);
        assert_eq!(report.results.len(), 3);
        assert_eq!(report.failed(), ["b"]);
        assert!(!report.passed());
        let summary = report.summary();
        assert!(summary.contains("PASS  a"));
        assert!(summary.contains("FAIL  b: broken"));
        assert!(summary.contains("result: FAILED (b)"));
    }

    fn full_tests_env(ctx: &Ctx) -> Option<Option<OsString>> {
        let (_, cmd) = test_command(ctx);
        cmd.get_envs()
            .find(|(k, _)| *k == "SHADE_FULL_TESTS")
            .map(|(_, v)| v.map(OsString::from))
    }

    #[test]
    fn full_gate_turns_property_tests_up_and_quick_does_not() {
        let full = quiet_ctx(PathBuf::from("."));
        assert_eq!(full_tests_env(&full), Some(Some(OsString::from("1"))));
        let (_, cmd) = test_command(&full);
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args, ["test", "--workspace", "--", "--include-ignored"]);

        let quick = Ctx {
            quick: true,
            ..full
        };
        // Quick runs leave it to the caller's environment.
        assert_eq!(full_tests_env(&quick), None);
        let (_, cmd) = test_command(&quick);
        assert_eq!(cmd.get_args().collect::<Vec<_>>(), ["test", "--workspace"]);
    }

    /// A one-crate workspace in a scratch folder. `lib` is the crate's `src/lib.rs`.
    struct Fixture {
        dir: PathBuf,
    }

    impl Fixture {
        fn new(name: &str, lib: &str) -> Fixture {
            let dir = std::env::temp_dir()
                .join(format!("shade-m0.2-xtask-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("src")).unwrap();
            fs::write(
                dir.join("Cargo.toml"),
                "[package]\nname = \"fixture\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n",
            )
            .unwrap();
            fs::write(dir.join("src/lib.rs"), lib).unwrap();
            Fixture { dir }
        }

        fn gate(&self) -> Report {
            let ctx = Ctx {
                target_dir: Some(self.dir.join("target")),
                ..quiet_ctx(self.dir.clone())
            };
            run_steps(&ctx, STEPS)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    const CLEAN: &str = "pub fn one() -> u8 {\n    1\n}\n\n#[test]\nfn one_is_one() {\n    assert_eq!(one(), 1);\n}\n";

    fn assert_only_failure(report: &Report, step: &str) {
        assert_eq!(report.failed(), [step], "{}", report.summary());
        assert!(report.summary().contains(&format!("FAIL  {step}: ")));
    }

    #[test]
    #[ignore = "heavy: builds a scratch workspace"]
    fn clean_workspace_passes() {
        let report = Fixture::new("clean", CLEAN).gate();
        assert!(report.passed(), "{}", report.summary());
    }

    #[test]
    #[ignore = "heavy: builds a scratch workspace"]
    fn formatting_error_fails_the_fmt_step() {
        let report = Fixture::new("fmt", "pub fn one()->u8{1}\n").gate();
        assert_only_failure(&report, "fmt");
    }

    #[test]
    #[ignore = "heavy: builds a scratch workspace"]
    fn clippy_warning_fails_the_clippy_step() {
        let lib = "pub fn empty(v: &[u8]) -> bool {\n    v.len() == 0\n}\n";
        let report = Fixture::new("clippy", lib).gate();
        assert_only_failure(&report, "clippy");
    }

    #[test]
    #[ignore = "heavy: builds a scratch workspace"]
    fn failing_test_fails_the_test_step() {
        let lib = "#[test]\nfn broken() {\n    assert_eq!(1 + 1, 3);\n}\n";
        let report = Fixture::new("test", lib).gate();
        assert_only_failure(&report, "test");
    }

    #[test]
    #[ignore = "heavy: builds a scratch workspace"]
    fn quick_mode_skips_heavy_tests() {
        let lib = "#[test]\n#[ignore = \"heavy\"]\nfn heavy() {\n    assert_eq!(1 + 1, 3);\n}\n";
        let fixture = Fixture::new("quick", lib);
        let ctx = Ctx {
            quick: true,
            target_dir: Some(fixture.dir.join("target")),
            ..quiet_ctx(fixture.dir.clone())
        };
        assert!(run_steps(&ctx, &STEPS[2..3]).passed());
        assert_only_failure(&fixture.gate(), "test");
    }
}
