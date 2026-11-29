//! The Linux [`Launcher`]: the upload command through `/bin/sh`, and "Open with..." through
//! the OpenURI portal.
//!
//! - [`run`] runs a shell command line on a file with a timeout and an output cap, using
//!   `std::process` only. The command runs in its own process group, so a timeout or an
//!   overlong output kills everything it started, not only the shell.
//! - "Open with..." goes through the [`Opener`] seam. [`DesktopOpener`] is the real one: it
//!   hands the file to the OpenURI portal's `OpenFile` with `ask` set, so GNOME shows its app
//!   chooser. Tests use a fake opener and no bus.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use ashpd::desktop::open_uri::OpenFileRequest;
use shade_core::{Error, ErrorCode};
use shade_platform::{Launcher, MAX_RUN_OUTPUT, RUN_TIMEOUT};

use crate::portal::{Failure, Parent, block_on, connection, failure_of};

/// The shell that runs the upload command.
pub const SHELL: &str = "/bin/sh";

/// How much of a command's standard error goes into the error message. The rest is read and
/// dropped, so a chatty command never blocks on a full pipe.
pub const MAX_STDERR: usize = 4 << 10;

/// How often [`run`] checks whether the command has exited.
const POLL: Duration = Duration::from_millis(5);

/// One OpenURI `OpenFile` call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenFileCall {
    /// The file to open.
    pub path: PathBuf,
    /// Whether the portal asks which app to use. "Open with..." always asks.
    pub ask: bool,
    /// The window the chooser belongs to.
    pub parent: Option<Parent>,
}

/// The seam between [`LinuxLauncher`] and the OpenURI portal.
pub trait Opener: Send {
    /// Opens a file in an app, blocking until the portal answers.
    fn open_file(&mut self, call: &OpenFileCall) -> Result<(), Failure>;
}

/// The real opener: the OpenURI portal over the shared session bus.
#[derive(Debug, Clone, Copy, Default)]
pub struct DesktopOpener;

impl Opener for DesktopOpener {
    fn open_file(&mut self, call: &OpenFileCall) -> Result<(), Failure> {
        let file = std::fs::File::open(&call.path)
            .map_err(|e| Failure::Bus(format!("cannot open {}: {e}", call.path.display())))?;
        let conn = connection()?;
        let request = OpenFileRequest::default()
            .connection(Some(conn))
            .identifier(call.parent.as_ref().and_then(Parent::identifier))
            .ask(call.ask);
        block_on(async { request.send_file(&file).await?.response() }).map_err(failure_of)
    }
}

/// [`Launcher`] for Linux: [`run`] for the upload command, an [`Opener`] for "Open with...".
#[derive(Debug, Clone)]
pub struct LinuxLauncher<O = DesktopOpener> {
    opener: O,
    parent: Option<Parent>,
    timeout: Duration,
    max_output: usize,
}

impl Default for LinuxLauncher<DesktopOpener> {
    fn default() -> Self {
        LinuxLauncher::new(DesktopOpener)
    }
}

impl<O: Opener> LinuxLauncher<O> {
    /// A launcher over `opener`, with [`RUN_TIMEOUT`] and [`MAX_RUN_OUTPUT`].
    pub fn new(opener: O) -> LinuxLauncher<O> {
        LinuxLauncher {
            opener,
            parent: None,
            timeout: RUN_TIMEOUT,
            max_output: MAX_RUN_OUTPUT,
        }
    }

    /// The same launcher with another timeout and output cap.
    pub fn with_limits(mut self, timeout: Duration, max_output: usize) -> LinuxLauncher<O> {
        self.timeout = timeout;
        self.max_output = max_output;
        self
    }

    /// The window the app chooser belongs to; `None` lets it stand alone.
    pub fn set_parent(&mut self, parent: Option<Parent>) {
        self.parent = parent;
    }

    /// The opener underneath.
    pub fn opener(&self) -> &O {
        &self.opener
    }
}

impl<O: Opener> Launcher for LinuxLauncher<O> {
    fn run_command(&mut self, cmdline: &str, file: &Path) -> Result<String, Error> {
        run(cmdline, file, self.timeout, self.max_output)
    }

    fn open_with(&mut self, file: &Path) -> Result<(), Error> {
        if !file.is_file() {
            return Err(io(format!("{} is not a file", file.display())));
        }
        let call = OpenFileCall {
            path: file.to_path_buf(),
            ask: true,
            parent: self.parent.clone(),
        };
        self.opener.open_file(&call).map_err(Error::from)
    }
}

/// Runs `cmdline` with [`SHELL`] on `file` and returns its standard output, read as UTF-8
/// (invalid bytes become U+FFFD).
///
/// The command gets `file` as `$1` and in `$SHADE_FILE`, standard input from `/dev/null`, and
/// its own process group. It fails with `io`, carrying up to [`MAX_STDERR`] bytes of its
/// standard error, when it exits non-zero or by a signal, when it runs past `timeout`, or when
/// it prints more than `max_output` bytes; the last two kill its whole process group. An empty
/// command line is `bad_params`.
pub fn run(
    cmdline: &str,
    file: &Path,
    timeout: Duration,
    max_output: usize,
) -> Result<String, Error> {
    if cmdline.trim().is_empty() {
        return Err(Error::bad_params("the command line is empty"));
    }
    let deadline = Instant::now() + timeout;
    let mut child = Command::new(SHELL)
        .arg("-c")
        .arg(cmdline)
        .arg("shade")
        .arg(file)
        .env("SHADE_FILE", file)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|e| io(format!("cannot start {SHELL}: {e}")))?;
    let out = child
        .stdout
        .take()
        .map(|pipe| read_capped(pipe, max_output));
    let err = child.stderr.take().map(drain_stderr);
    let (Some(out), Some(err)) = (out, err) else {
        stop(&mut child);
        return Err(io("the command's output pipes did not open"));
    };

    // Standard output closes when the command and everything it started are done with it.
    let stdout = match out.recv_timeout(left(deadline)) {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(e)) => {
            stop(&mut child);
            return Err(io(format!("reading the command's output failed: {e}")));
        }
        Err(_) => {
            stop(&mut child);
            return Err(failed(
                &format!("did not finish within {}", seconds(timeout)),
                &err.written(),
            ));
        }
    };
    if stdout.len() > max_output {
        stop(&mut child);
        return Err(failed(
            &format!("printed more than {max_output} bytes"),
            &err.written(),
        ));
    }
    let Some(status) = wait_until(&mut child, deadline)? else {
        stop(&mut child);
        return Err(failed(
            &format!("did not finish within {}", seconds(timeout)),
            &err.written(),
        ));
    };
    let stderr = err.written();
    // A background job still holding standard error would keep its reader and pipe alive, so
    // it goes the way of everything else the command started.
    if !err.finished() {
        kill_group(&child);
    }
    if status.success() {
        Ok(String::from_utf8_lossy(&stdout).into_owned())
    } else {
        Err(failed(&describe(status), &stderr))
    }
}

/// Reads at most `cap + 1` bytes from `pipe` on a thread, so the caller can tell "too much"
/// apart from "exactly the cap". Stopping early closes the pipe, which ends a writer with
/// `SIGPIPE`.
fn read_capped(
    pipe: impl Read + Send + 'static,
    cap: usize,
) -> mpsc::Receiver<std::io::Result<Vec<u8>>> {
    let (tx, rx) = mpsc::channel();
    let limit = u64::try_from(cap).unwrap_or(u64::MAX).saturating_add(1);
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = pipe.take(limit).read_to_end(&mut bytes).map(|_| bytes);
        // The caller may have given up on the command already.
        let _ = tx.send(result);
    });
    rx
}

/// A command's standard error, read on a thread as it arrives.
struct Stderr {
    kept: Arc<Mutex<Vec<u8>>>,
    done: mpsc::Receiver<()>,
    finished: std::cell::Cell<bool>,
}

impl Stderr {
    /// Whether the pipe has closed and the reader is done.
    fn finished(&self) -> bool {
        self.finished.get()
    }

    /// What the command wrote so far, after giving the reader a moment to finish (the pipe
    /// closes at once when the command exits or its group is killed).
    fn written(&self) -> Vec<u8> {
        // Waiting is only to catch the last bytes; a pipe held open elsewhere gives up.
        if self.done.recv_timeout(Duration::from_millis(200)).is_ok() {
            self.finished.set(true);
        }
        self.kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// Reads all of `pipe` on a thread, keeping the first [`MAX_STDERR`] bytes as they arrive.
fn drain_stderr(mut pipe: impl Read + Send + 'static) -> Stderr {
    let kept = Arc::new(Mutex::new(Vec::new()));
    let (tx, done) = mpsc::channel();
    let sink = Arc::clone(&kept);
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let mut kept = sink.lock().unwrap_or_else(PoisonError::into_inner);
                    let room = MAX_STDERR.saturating_sub(kept.len());
                    kept.extend_from_slice(buf.get(..n.min(room)).unwrap_or_default());
                }
            }
        }
        // The caller may have given up on the command already.
        let _ = tx.send(());
    });
    Stderr {
        kept,
        done,
        finished: std::cell::Cell::new(false),
    }
}

/// Waits for the shell to exit, or `None` at the deadline.
fn wait_until(child: &mut Child, deadline: Instant) -> Result<Option<ExitStatus>, Error> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(Some(status)),
            Ok(None) if Instant::now() >= deadline => return Ok(None),
            Ok(None) => thread::sleep(POLL),
            Err(e) => {
                stop(child);
                return Err(io(format!("waiting for the command failed: {e}")));
            }
        }
    }
}

/// Kills the command's whole process group and reaps the shell.
fn stop(child: &mut Child) {
    kill_group(child);
    // The shell may have exited already; either way it is reaped below.
    let _ = child.kill();
    let _ = child.wait();
}

/// Sends `SIGKILL` to the process group the shell leads. This crate uses no `unsafe` and so no
/// `libc`, so the signal goes through the POSIX shell's own `kill` builtin (a negative pid
/// names a group), at [`SHELL`]'s fixed path rather than a `kill` found on `PATH`.
fn kill_group(child: &Child) {
    // Best effort: a group that is already gone is fine, and the shell itself is killed
    // directly by `stop` either way.
    let _ = Command::new(SHELL)
        .args(["-c", "kill -KILL -- \"-$1\"", "shade"])
        .arg(child.id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn left(deadline: Instant) -> Duration {
    deadline.saturating_duration_since(Instant::now())
}

fn seconds(d: Duration) -> String {
    format!("{:.1} s", d.as_secs_f64())
}

fn describe(status: ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("exited with status {code}"),
        (None, Some(signal)) => format!("was killed by signal {signal}"),
        (None, None) => "failed".to_string(),
    }
}

/// The `io` error for a command that `what`, with its standard error when it wrote any.
fn failed(what: &str, stderr: &[u8]) -> Error {
    let text = String::from_utf8_lossy(stderr);
    let text = text.trim();
    if text.is_empty() {
        io(format!("the command {what}"))
    } else {
        io(format!("the command {what}: {text}"))
    }
}

fn io(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::Io, message)
}
