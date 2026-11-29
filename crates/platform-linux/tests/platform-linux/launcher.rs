//! `LinuxLauncher`: the upload command run through `/bin/sh` with scripted commands, and
//! "Open with..." over a fake `Opener`. No desktop, bus or real app is touched.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use shade_core::{Error, ErrorCode};
use shade_fs::testing::TempDir;
use shade_platform::{Launcher, MAX_RUN_OUTPUT, RUN_TIMEOUT};
use shade_platform_linux::launcher::{MAX_STDERR, run};
use shade_platform_linux::{Failure, LinuxLauncher, OpenFileCall, Opener, Parent};

/// An opener that answers from a script and records every call. Clones share state.
#[derive(Debug, Clone, Default)]
struct Fake {
    state: Arc<Mutex<State>>,
}

#[derive(Debug, Default)]
struct State {
    answer: Option<Failure>,
    calls: Vec<OpenFileCall>,
}

impl Fake {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Opener for Fake {
    fn open_file(&mut self, call: &OpenFileCall) -> Result<(), Failure> {
        let mut s = self.lock();
        s.calls.push(call.clone());
        match s.answer.clone() {
            Some(failure) => Err(failure),
            None => Ok(()),
        }
    }
}

const SHORT: Duration = Duration::from_millis(300);

fn launcher() -> LinuxLauncher<Fake> {
    LinuxLauncher::new(Fake::default())
}

fn shot(dir: &TempDir) -> std::io::Result<PathBuf> {
    let path = dir.path().join("shot M3.3.png");
    std::fs::write(&path, b"png")?;
    Ok(path)
}

fn run_short(cmdline: &str, cap: usize) -> (Result<String, Error>, Duration) {
    let started = Instant::now();
    let result = run(cmdline, Path::new("/tmp/x.png"), SHORT, cap);
    (result, started.elapsed())
}

#[test]
fn the_command_gets_the_file_and_its_output_comes_back() {
    let dir = TempDir::new("m3.3-run").unwrap();
    let file = shot(&dir).unwrap();
    let mut l = launcher();
    let out = l
        .run_command(r#"printf '%s|%s|' "$1" "$SHADE_FILE"; wc -c < "$1""#, &file)
        .unwrap();
    let f = file.display();
    assert_eq!(out.trim(), format!("{f}|{f}|3"));
    // Output is returned as printed, trailing newline and all.
    assert_eq!(
        l.run_command("echo https://example.com/a.png", &file)
            .unwrap(),
        "https://example.com/a.png\n"
    );
}

#[test]
fn the_command_reads_no_input_and_its_bad_utf8_is_replaced() {
    let (out, elapsed) = run_short("cat; printf 'a\\377b'", 1024);
    assert_eq!(out.unwrap(), "a\u{fffd}b");
    assert!(elapsed < SHORT, "{elapsed:?}");
}

#[test]
fn a_failing_command_is_io_with_its_stderr() {
    let (out, _) = run_short("echo partial; echo 'upload refused: 403' >&2; exit 3", 1024);
    let err = out.unwrap_err();
    assert_eq!(err.code, ErrorCode::Io);
    assert!(
        err.message.contains("exited with status 3"),
        "{}",
        err.message
    );
    assert!(
        err.message.contains("upload refused: 403"),
        "{}",
        err.message
    );

    let (out, _) = run_short("exit 1", 1024);
    let err = out.unwrap_err();
    assert_eq!(err.code, ErrorCode::Io);
    assert_eq!(err.message, "the command exited with status 1");

    let (out, _) = run_short("kill -TERM $$", 1024);
    let err = out.unwrap_err();
    assert!(
        err.message.contains("killed by signal 15"),
        "{}",
        err.message
    );

    let (out, _) = run_short("no-such-command-m3.3", 1024);
    let err = out.unwrap_err();
    assert_eq!(err.code, ErrorCode::Io);
    assert!(err.message.contains("not found"), "{}", err.message);
}

#[test]
fn stderr_in_the_message_is_capped_and_a_chatty_command_does_not_block() {
    // Far more than a pipe buffer holds: the command must still finish.
    let (out, _) = run_short("head -c 1000000 /dev/zero | tr '\\0' e >&2; exit 2", 1024);
    let err = out.unwrap_err();
    assert!(err.message.contains("status 2"), "{}", err.message);
    assert!(
        err.message.len() <= MAX_STDERR + 100,
        "{}",
        err.message.len()
    );
}

#[test]
fn a_command_past_the_timeout_is_killed_with_everything_it_started() {
    let (out, elapsed) = run_short("echo starting >&2; sleep 30", 1024);
    let err = out.unwrap_err();
    assert_eq!(err.code, ErrorCode::Io);
    assert!(
        err.message.contains("did not finish within 0.3 s"),
        "{}",
        err.message
    );
    assert!(err.message.contains("starting"), "{}", err.message);
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");

    // A background job holding the output open is killed too.
    let (out, elapsed) = run_short("sleep 30 & echo url", 1024);
    assert!(out.unwrap_err().message.contains("did not finish"));
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
}

#[test]
fn output_over_the_cap_is_io_and_stops_the_command() {
    // Exactly the cap is fine.
    let (out, _) = run_short("head -c 1000 /dev/zero", 1000);
    assert_eq!(out.unwrap().len(), 1000);
    let (out, _) = run_short("head -c 1001 /dev/zero", 1000);
    let err = out.unwrap_err();
    assert_eq!(err.code, ErrorCode::Io);
    assert!(
        err.message.contains("more than 1000 bytes"),
        "{}",
        err.message
    );
    // An endless writer is cut off, well before the timeout.
    let (out, elapsed) = run_short("yes", 1000);
    assert!(out.unwrap_err().message.contains("more than 1000 bytes"));
    assert!(elapsed < SHORT, "{elapsed:?}");
}

#[test]
fn an_empty_command_line_is_bad_params() {
    let err = launcher()
        .run_command("  ", Path::new("/tmp/x.png"))
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::BadParams);
}

#[test]
fn limits_default_to_the_shared_ones() {
    assert_eq!(RUN_TIMEOUT, Duration::from_secs(60));
    assert_eq!(MAX_RUN_OUTPUT, 1 << 20);
    let mut l = launcher().with_limits(SHORT, 4);
    let err = l
        .run_command("echo too-long", Path::new("/tmp/x.png"))
        .unwrap_err();
    assert!(err.message.contains("more than 4 bytes"), "{}", err.message);
}

#[test]
fn open_with_asks_the_portal_which_app_over_the_parent() {
    let dir = TempDir::new("m3.3-open").unwrap();
    let file = shot(&dir).unwrap();
    let mut l = launcher();
    l.set_parent(Some(Parent::X11(0x2a)));
    l.open_with(&file).unwrap();
    assert_eq!(
        l.opener().lock().calls,
        [OpenFileCall {
            path: file,
            ask: true,
            parent: Some(Parent::X11(0x2a)),
        }]
    );
}

#[test]
fn open_with_maps_portal_failures_and_refuses_a_missing_file() {
    let dir = TempDir::new("m3.3-open-fail").unwrap();
    let file = shot(&dir).unwrap();
    for (failure, code) in [
        (Failure::Cancelled, ErrorCode::Cancelled),
        (Failure::Refused("no".into()), ErrorCode::PermissionDenied),
        (Failure::Missing("no portal".into()), ErrorCode::Unsupported),
        (Failure::Bus("broken".into()), ErrorCode::Io),
    ] {
        let fake = Fake::default();
        fake.lock().answer = Some(failure.clone());
        let mut l = LinuxLauncher::new(fake);
        assert_eq!(l.open_with(&file).unwrap_err().code, code, "{failure:?}");
    }
    let mut l = launcher();
    let err = l.open_with(&dir.path().join("gone.png")).unwrap_err();
    assert_eq!(err.code, ErrorCode::Io);
    assert!(l.opener().lock().calls.is_empty());
}

#[test]
fn a_timeout_kills_the_commands_background_jobs() {
    let dir = TempDir::new("m3.3-group").unwrap();
    let pid_file = dir.path().join("pid");
    let err = run(
        r#"sleep 30 > /dev/null 2>&1 & echo $! > "$1"; wait"#,
        &pid_file,
        SHORT,
        1024,
    )
    .unwrap_err();
    assert!(err.message.contains("did not finish"), "{}", err.message);
    let pid = std::fs::read_to_string(&pid_file).unwrap();
    let proc = PathBuf::from(format!("/proc/{}", pid.trim()));
    // The killed job is reaped by init shortly after.
    let gone = Instant::now() + Duration::from_secs(5);
    while proc.exists() && Instant::now() < gone {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!proc.exists(), "background job {} survived", pid.trim());
}

#[test]
fn a_background_job_holding_stderr_does_not_delay_a_success_and_is_killed() {
    let dir = TempDir::new("m3.3-stderr-job").unwrap();
    let pid_file = dir.path().join("pid");
    let started = Instant::now();
    let out = run(
        r#"sleep 30 > /dev/null & echo $! > "$1"; echo ok"#,
        &pid_file,
        Duration::from_secs(5),
        1024,
    );
    assert_eq!(out.unwrap(), "ok\n");
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    let pid = std::fs::read_to_string(&pid_file).unwrap();
    let proc = PathBuf::from(format!("/proc/{}", pid.trim()));
    let gone = Instant::now() + Duration::from_secs(5);
    while proc.exists() && Instant::now() < gone {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!proc.exists(), "background job {} survived", pid.trim());
}
