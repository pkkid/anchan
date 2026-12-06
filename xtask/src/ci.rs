//! The local gate: runs every step in order, prints a pass/fail line per step and reports
//! which steps failed.
//!
//! A step is a name plus `fn(&Ctx) -> StepResult`. Every step runs even after an earlier one
//! fails, so one run shows everything that needs fixing.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What a step reports: `Ok` to pass, `Err` with a one-line reason to fail.
pub type StepResult = Result<(), String>;

/// How much the test step runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Skip heavy tests (those marked `#[ignore = "heavy: ..."]`); property tests use their
    /// small count unless the caller's environment says otherwise.
    Quick,
    /// Heavy tests too, and `ANCHAN_FULL_TESTS=1` (256 cases per property test).
    #[default]
    Full,
    /// Heavy tests and `ANCHAN_DEEP_TESTS=1` too (1024 cases per property test).
    Deep,
}

/// Everything a step needs to know about the run.
#[derive(Debug, Clone)]
pub struct Ctx {
    /// Root of the Cargo workspace being checked.
    pub root: PathBuf,
    /// How much the test step runs.
    pub mode: Mode,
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
            mode: Mode::Full,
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

    /// Runs `cargo <args>`, labelled with the command line.
    fn run_cargo(&self, args: &[&str]) -> StepResult {
        let mut cmd = self.cargo();
        cmd.args(args);
        self.run_cmd(&format!("cargo {}", args.join(" ")), cmd)
    }

    /// The JSON from `cargo metadata --format-version 1` for the workspace. With `no_deps`
    /// it lists only the workspace packages and their declared dependencies; without, it
    /// also has the resolved graph (offline once `Cargo.lock` and the sources exist).
    pub fn metadata(&self, no_deps: bool) -> Result<serde_json::Value, String> {
        let mut cmd = self.cargo();
        cmd.args(["metadata", "--format-version", "1"]);
        if no_deps {
            cmd.arg("--no-deps");
        }
        let out = cmd
            .stdout(Stdio::piped())
            .output()
            .map_err(|e| format!("could not start `cargo metadata`: {e}"))?;
        if !out.status.success() {
            return Err(format!("`cargo metadata` failed ({})", out.status));
        }
        serde_json::from_slice(&out.stdout).map_err(|e| format!("bad `cargo metadata` output: {e}"))
    }
}

/// One named step of the gate.
#[derive(Clone, Copy)]
pub struct Step {
    pub name: &'static str,
    pub run: fn(&Ctx) -> StepResult,
}

impl Step {
    const fn new(name: &'static str, run: fn(&Ctx) -> StepResult) -> Step {
        Step { name, run }
    }
}

/// The full gate, in order.
pub const STEPS: &[Step] = &[
    Step::new("fmt", fmt),
    Step::new("clippy", clippy),
    Step::new("test", test),
    Step::new("layers", crate::layers::run),
    Step::new("deps", crate::deps::run),
    Step::new("test-layout", crate::test_layout::run),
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

    /// True when no step failed.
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
    ctx.run_cargo(&["fmt", "--all", "--", "--check"])
}

fn clippy(ctx: &Ctx) -> StepResult {
    ctx.run_cargo(&[
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ])
}

fn test(ctx: &Ctx) -> StepResult {
    let runner = if has_nextest(ctx) {
        Runner::Nextest
    } else {
        ctx.say(NEXTEST_HINT);
        Runner::CargoTest
    };
    let (label, mut cmd) = test_command(ctx, runner);
    let sandbox = Sandbox::new()?;
    sandbox.apply(&mut cmd);
    ctx.run_cmd(&label, cmd)
}

/// What runs the test binaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runner {
    /// `cargo nextest run`: every test in its own process, all binaries at once.
    Nextest,
    /// `cargo test`: one binary after another. The fallback without nextest.
    CargoTest,
}

/// Printed when the test step falls back to `cargo test`.
pub const NEXTEST_HINT: &str = "test: cargo-nextest not found, so the test binaries run one at a time; \
     `cargo install cargo-nextest --locked` runs them in parallel (docs/development.md)";

/// Whether `cargo nextest` is installed. `ANCHAN_NO_NEXTEST=1` answers no, to try the
/// fallback.
fn has_nextest(ctx: &Ctx) -> bool {
    if std::env::var_os("ANCHAN_NO_NEXTEST").is_some_and(|v| v == "1") {
        return false;
    }
    let mut cmd = ctx.cargo();
    cmd.args(["nextest", "--version"])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.status().is_ok_and(|s| s.success())
}

/// Variables that lead to the live desktop session. The test step runs without them.
pub const LIVE_VARS: &[&str] = &[
    "WAYLAND_DISPLAY",
    "WAYLAND_SOCKET",
    "DISPLAY",
    "XAUTHORITY",
    "XDG_SESSION_TYPE",
    "PIPEWIRE_RUNTIME_DIR",
    "PIPEWIRE_REMOTE",
    "PULSE_SERVER",
    "AT_SPI_BUS_ADDRESS",
];

/// A scratch folder that stands in for the user's session while the tests run: a dead
/// session bus, an empty runtime dir and fresh home and XDG dirs. Removed when dropped.
pub struct Sandbox {
    dir: PathBuf,
}

impl Sandbox {
    /// Creates the folder, with a runtime dir only the user can read, as the XDG spec asks.
    pub fn new() -> Result<Sandbox, String> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let dir = std::env::temp_dir().join(format!("anchan-gate-{}-{nanos}", std::process::id()));
        // `create_dir` fails on a leftover folder, so a stale one is never reused or removed.
        std::fs::create_dir(&dir)
            .map_err(|err| format!("could not make the test sandbox: {err}"))?;
        let made = std::fs::create_dir(dir.join("run"))
            .and_then(|()| std::fs::create_dir(dir.join("home")))
            .and_then(|()| private(&dir.join("run")));
        match made {
            Ok(()) => Ok(Sandbox { dir }),
            Err(err) => {
                let _ = std::fs::remove_dir_all(&dir);
                Err(format!("could not make the test sandbox: {err}"))
            }
        }
    }

    /// Points `cmd` at this sandbox instead of the live session (see [`sandbox_env`]).
    pub fn apply(&self, cmd: &mut Command) {
        for (key, value) in sandbox_env(&self.dir, |k| std::env::var_os(k)) {
            match value {
                Some(value) => cmd.env(key, value),
                None => cmd.env_remove(key),
            };
        }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[cfg(unix)]
fn private(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn private(_dir: &Path) -> std::io::Result<()> {
    Ok(())
}

/// The environment changes that cut a test run off from the live desktop, given the
/// sandbox folder and the current environment. `None` removes the variable.
///
/// The display variables go, the session bus address leads to a socket nobody listens on,
/// the runtime, home and XDG dirs are fresh folders in `dir`, and GLib keeps settings in
/// memory. Cargo and rustup are pinned to the folders they use now, since `HOME` moves.
/// Tests that need a bus or a compositor start a private one, as `scripts/headless-run.sh`
/// does.
pub fn sandbox_env(
    dir: &Path,
    env: impl Fn(&str) -> Option<OsString>,
) -> Vec<(&'static str, Option<OsString>)> {
    let mut out: Vec<(&'static str, Option<OsString>)> =
        LIVE_VARS.iter().map(|key| (*key, None)).collect();
    let home = dir.join("home");
    let real_home = env("HOME").map(PathBuf::from);
    // Pin before moving HOME, so cargo and rustup still find their toolchains.
    for (key, default) in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")] {
        let value =
            env(key).or_else(|| real_home.as_ref().map(|h| h.join(default).into_os_string()));
        if value.is_some() {
            out.push((key, value));
        }
    }
    let path = |p: PathBuf| Some(p.into_os_string());
    let mut bus = OsString::from("unix:path=");
    bus.push(dir.join("no-bus"));
    out.extend([
        ("DBUS_SESSION_BUS_ADDRESS", Some(bus)),
        ("XDG_RUNTIME_DIR", path(dir.join("run"))),
        ("HOME", path(home.clone())),
        ("XDG_CONFIG_HOME", path(home.join("config"))),
        ("XDG_DATA_HOME", path(home.join("data"))),
        ("XDG_CACHE_HOME", path(home.join("cache"))),
        ("XDG_STATE_HOME", path(home.join("state"))),
        ("GSETTINGS_BACKEND", Some("memory".into())),
        ("GIO_USE_VFS", Some("local".into())),
        ("GVFS_DISABLE_FUSE", Some("1".into())),
    ]);
    out
}

/// The test step's command. The full gate also runs heavy tests and sets
/// `ANCHAN_FULL_TESTS=1`, so property tests use their larger case count; the deep gate sets
/// `ANCHAN_DEEP_TESTS=1` too. The workspace has no doc-tests, so neither runner looks for them
/// (nextest never does, and `cargo test` is limited to `--lib --bins --tests`).
fn test_command(ctx: &Ctx, runner: Runner) -> (String, Command) {
    let mut cmd = ctx.cargo();
    let mut words: Vec<&str> = match runner {
        // Fail-fast off: like the gate, one run shows every failure.
        Runner::Nextest => vec![
            "nextest",
            "run",
            "--workspace",
            "--no-fail-fast",
            "--status-level",
            "fail",
            "--final-status-level",
            "slow",
        ],
        Runner::CargoTest => vec![
            "test",
            "--workspace",
            "--lib",
            "--bins",
            "--tests",
            "--no-fail-fast",
        ],
    };
    if ctx.mode != Mode::Quick {
        words.extend(match runner {
            Runner::Nextest => ["--run-ignored", "all"].as_slice(),
            Runner::CargoTest => ["--", "--include-ignored"].as_slice(),
        });
    }
    cmd.args(&words);
    let mut label = format!("cargo {}", words.join(" "));
    let vars: &[&str] = match ctx.mode {
        Mode::Quick => &[],
        Mode::Full => &["ANCHAN_FULL_TESTS"],
        Mode::Deep => &["ANCHAN_FULL_TESTS", "ANCHAN_DEEP_TESTS"],
    };
    for var in vars.iter().rev() {
        cmd.env(var, "1");
        label = format!("{var}=1 {label}");
    }
    (label, cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Scratch, quiet};

    fn pass(_: &Ctx) -> StepResult {
        Ok(())
    }

    fn fail(_: &Ctx) -> StepResult {
        Err("broken".into())
    }

    /// How `cmd` sets `key`: `None` if untouched, `Some(None)` if removed.
    fn env_of(cmd: &Command, key: &str) -> Option<Option<OsString>> {
        cmd.get_envs()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.map(OsString::from))
    }

    fn args_of(cmd: &Command) -> Vec<String> {
        cmd.get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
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
            Step::new("a", pass),
            Step::new("b", fail),
            Step::new("c", pass),
        ];
        let report = run_steps(&quiet(".".into()), &steps);
        assert_eq!(report.results.len(), 3);
        assert_eq!(report.failed(), ["b"]);
        assert!(!report.passed());
        let summary = report.summary();
        assert!(summary.contains("PASS  a"));
        assert!(summary.contains("FAIL  b: broken"));
        assert!(summary.contains("result: FAILED (b)"));
    }

    #[test]
    fn each_mode_sets_the_case_count_and_heavy_tests_for_both_runners() {
        let one = Some(Some(OsString::from("1")));
        for runner in [Runner::Nextest, Runner::CargoTest] {
            // The cargo test fallback skips doc-tests too.
            let (start, heavy): (&[&str], &[&str]) = match runner {
                Runner::Nextest => (
                    &["nextest", "run", "--workspace"],
                    &["--run-ignored", "all"],
                ),
                Runner::CargoTest => (
                    &["test", "--workspace", "--lib", "--bins", "--tests"],
                    &["--", "--include-ignored"],
                ),
            };
            for (mode, full, deep, prefix) in [
                // Quick runs leave the case count to the caller's environment.
                (Mode::Quick, None, None, ""),
                (Mode::Full, one.clone(), None, "ANCHAN_FULL_TESTS=1 "),
                (
                    Mode::Deep,
                    one.clone(),
                    one.clone(),
                    "ANCHAN_FULL_TESTS=1 ANCHAN_DEEP_TESTS=1 ",
                ),
            ] {
                let ctx = Ctx {
                    mode,
                    ..quiet(".".into())
                };
                let (label, cmd) = test_command(&ctx, runner);
                assert_eq!(env_of(&cmd, "ANCHAN_FULL_TESTS"), full, "{label}");
                assert_eq!(env_of(&cmd, "ANCHAN_DEEP_TESTS"), deep, "{label}");
                let args = args_of(&cmd);
                assert_eq!(label, format!("{prefix}cargo {}", args.join(" ")));
                assert_eq!(args[..start.len()], *start, "{label}");
                let runs_heavy = args.windows(2).any(|w| w == heavy);
                assert_eq!(runs_heavy, mode != Mode::Quick, "{label}");
                assert!(args.iter().any(|a| a == "--no-fail-fast"), "{label}");
            }
        }
    }

    /// A live session's environment, as the gate would see it from a GNOME terminal.
    fn live_env(key: &str) -> Option<OsString> {
        let value = match key {
            "HOME" => "/home/someone",
            "WAYLAND_DISPLAY" => "wayland-0",
            "WAYLAND_SOCKET" => "3",
            "DISPLAY" => ":0",
            "XAUTHORITY" => "/run/user/1000/.mutter-Xwaylandauth",
            "XDG_SESSION_TYPE" => "wayland",
            "PIPEWIRE_RUNTIME_DIR" => "/run/user/1000",
            "PIPEWIRE_REMOTE" => "pipewire-0",
            "PULSE_SERVER" => "unix:/run/user/1000/pulse/native",
            "AT_SPI_BUS_ADDRESS" => "unix:path=/run/user/1000/at-spi/bus",
            "DBUS_SESSION_BUS_ADDRESS" => "unix:path=/run/user/1000/bus",
            "XDG_RUNTIME_DIR" => "/run/user/1000",
            "XDG_CONFIG_HOME" => "/home/someone/.config",
            "XDG_DATA_HOME" => "/home/someone/.local/share",
            "XDG_CACHE_HOME" => "/home/someone/.cache",
            "XDG_STATE_HOME" => "/home/someone/.local/state",
            _ => return None,
        };
        Some(value.into())
    }

    /// How a [`sandbox_env`] result sets `key`: `None` if untouched, `Some(None)` if removed.
    fn lookup<'a>(
        env: &'a [(&'static str, Option<OsString>)],
        key: &str,
    ) -> Option<&'a Option<OsString>> {
        env.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
    }

    const SANDBOX: &str = "/tmp/anchan-gate-sandbox";

    #[test]
    fn no_live_session_variable_passes_through_the_sandbox() {
        let env = sandbox_env(Path::new(SANDBOX), live_env);
        for key in LIVE_VARS {
            assert_eq!(lookup(&env, key), Some(&None), "{key} must be removed");
        }
        // Everything the live env sets is either removed or replaced by a value in the sandbox.
        let moved = [
            "HOME",
            "DBUS_SESSION_BUS_ADDRESS",
            "XDG_RUNTIME_DIR",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_CACHE_HOME",
            "XDG_STATE_HOME",
        ];
        for key in LIVE_VARS.iter().chain(&moved) {
            let live = live_env(key);
            assert!(live.is_some(), "{key} missing from the live fixture");
            match lookup(&env, key) {
                Some(None) => {}
                Some(Some(value)) => {
                    assert_ne!(Some(value), live.as_ref(), "{key} passed through");
                    let text = value.to_string_lossy();
                    assert!(text.contains(SANDBOX), "{key}={text}");
                }
                None => panic!("{key} is left as the live session has it"),
            }
        }
        assert_eq!(
            lookup(&env, "DBUS_SESSION_BUS_ADDRESS"),
            Some(&Some(format!("unix:path={SANDBOX}/no-bus").into()))
        );
        assert_eq!(
            lookup(&env, "GSETTINGS_BACKEND"),
            Some(&Some("memory".into()))
        );
    }

    #[test]
    fn cargo_and_rustup_keep_their_folders_when_home_moves() {
        let dir = Path::new(SANDBOX);
        let env = sandbox_env(dir, live_env);
        assert_eq!(
            lookup(&env, "CARGO_HOME"),
            Some(&Some("/home/someone/.cargo".into()))
        );
        assert_eq!(
            lookup(&env, "RUSTUP_HOME"),
            Some(&Some("/home/someone/.rustup".into()))
        );
        let set = |key: &str| match key {
            "CARGO_HOME" => Some("/opt/cargo".into()),
            other => live_env(other),
        };
        let env = sandbox_env(dir, set);
        assert_eq!(lookup(&env, "CARGO_HOME"), Some(&Some("/opt/cargo".into())));
        // With no HOME and nothing set, there is nothing to pin.
        let env = sandbox_env(dir, |_| None);
        assert_eq!(lookup(&env, "CARGO_HOME"), None);
        assert_eq!(lookup(&env, "RUSTUP_HOME"), None);
    }

    #[test]
    fn the_test_step_runs_in_a_private_sandbox() {
        let sandbox = Sandbox::new().unwrap();
        let (_, mut cmd) = test_command(&quiet(".".into()), Runner::Nextest);
        sandbox.apply(&mut cmd);
        for key in LIVE_VARS {
            assert_eq!(env_of(&cmd, key), Some(None), "{key} must be removed");
        }
        let get = |key: &str| PathBuf::from(env_of(&cmd, key).flatten().unwrap());
        let run = get("XDG_RUNTIME_DIR");
        assert!(run.starts_with(&sandbox.dir) && run.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&run).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        assert!(get("HOME").starts_with(&sandbox.dir));
        let dir = sandbox.dir.clone();
        drop(sandbox);
        assert!(!dir.exists(), "the sandbox is removed after the run");
    }

    /// A one-crate workspace in a scratch folder. `lib` is the crate's `src/lib.rs`.
    fn workspace(name: &str, lib: &str) -> Scratch {
        let scratch = Scratch::new(name);
        scratch
            .write(
                "Cargo.toml",
                "[package]\nname = \"fixture\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n",
            )
            .write("src/lib.rs", lib);
        scratch
    }

    /// Runs the whole gate on `scratch` in `mode`, building into its own target dir.
    fn gate(scratch: &Scratch, mode: Mode) -> Report {
        let ctx = Ctx {
            mode,
            target_dir: Some(scratch.root.join("target")),
            ..scratch.ctx()
        };
        run_steps(&ctx, STEPS)
    }

    /// Asserts that exactly `steps` failed, each with a reason in the summary.
    fn assert_failed(report: &Report, steps: &[&str]) {
        assert_eq!(report.failed(), steps, "{}", report.summary());
        for step in steps {
            assert!(report.summary().contains(&format!("FAIL  {step}: ")));
        }
    }

    /// A workspace with a formatting error, a clippy warning and a failing test: each fails
    /// its own step, and the rest pass.
    #[test]
    #[ignore = "heavy: builds a scratch workspace"]
    fn each_broken_check_fails_its_own_step() {
        let lib = "pub fn empty(v: &[u8]) -> bool {\n    v.len() == 0\n}\n\n\
                   #[test]\nfn broken() {\n    assert_eq!(1 + 1, 3);\n}\n\n\
                   pub fn one()->u8{1}\n";
        let report = gate(&workspace("gate-broken", lib), Mode::Full);
        assert_failed(&report, &["fmt", "clippy", "test"]);
    }

    /// A clean workspace with one failing heavy test: the quick gate passes every step, and
    /// the full gate fails only the test step.
    #[test]
    #[ignore = "heavy: builds a scratch workspace"]
    fn quick_passes_a_clean_workspace_and_skips_heavy_tests() {
        let lib = "pub fn one() -> u8 {\n    1\n}\n\n#[test]\nfn one_is_one() {\n    \
                   assert_eq!(one(), 1);\n}\n\n#[test]\n#[ignore = \"heavy\"]\nfn heavy() {\n    \
                   assert_eq!(1 + 1, 3);\n}\n";
        let scratch = workspace("gate-quick", lib);
        let quick = gate(&scratch, Mode::Quick);
        assert!(quick.passed(), "{}", quick.summary());
        assert_failed(&gate(&scratch, Mode::Full), &["test"]);
    }
}
