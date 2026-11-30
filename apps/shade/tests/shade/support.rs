//! Runs the built `shade` binary in scratch data and config dirs, and runs the same steps on
//! an in-process `Session` to compare against.

use std::error::Error;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;
use shade_engine::Session;
use shade_fs::testing::TempDir;
use shade_fs::{CONFIG_DIR_ENV, DATA_DIR_ENV};

pub type TestResult = Result<(), Box<dyn Error>>;

/// What one run of the binary gave.
pub struct Run {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Run {
    /// Each stdout line parsed as JSON.
    pub fn lines(&self) -> Result<Vec<Value>, serde_json::Error> {
        self.stdout.lines().map(serde_json::from_str).collect()
    }

    /// The single stdout line as JSON.
    pub fn json(&self) -> Result<Value, Box<dyn Error>> {
        let mut lines = self.lines()?;
        if lines.len() != 1 {
            return Err(format!("expected one line, got:\n{}", self.stdout).into());
        }
        Ok(lines.remove(0))
    }
}

/// Runs `shade args` with `stdin`, with its data and config dirs in a fresh temp dir.
pub fn shade_with_stdin(args: &[&str], stdin: &str) -> Result<Run, Box<dyn Error>> {
    let dirs = TempDir::new("cli-test")?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_shade"))
        .args(args)
        .env(DATA_DIR_ENV, dirs.path().join("data"))
        .env(CONFIG_DIR_ENV, dirs.path().join("config"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut pipe) = child.stdin.take() {
        pipe.write_all(stdin.as_bytes())?;
    }
    let Output {
        status,
        stdout,
        stderr,
    } = child.wait_with_output()?;
    Ok(Run {
        code: status.code(),
        stdout: String::from_utf8(stdout)?,
        stderr: String::from_utf8(stderr)?,
    })
}

/// Runs `shade args` with empty stdin.
pub fn shade(args: &[&str]) -> Result<Run, Box<dyn Error>> {
    shade_with_stdin(args, "")
}

/// The envelopes one fresh `Session` gives for these steps, run in order, as JSON.
pub fn expected(steps: &[(&str, Value)]) -> Result<Vec<Value>, Box<dyn Error>> {
    let mut session = Session::new().map_err(|e| e.message)?;
    let mut out = Vec::new();
    for (id, params) in steps {
        out.push(serde_json::to_value(
            session.execute_envelope(id, params.clone()),
        )?);
    }
    Ok(out)
}

/// The envelope a fresh `Session` gives for one command.
pub fn expected_one(id: &str, params: Value) -> Result<Value, Box<dyn Error>> {
    Ok(expected(&[(id, params)])?.remove(0))
}

/// A data and config dir pair for processes that share one Shade: the same single instance
/// (the control channel's token file) and the same `shade.json`.
pub struct Home {
    pub dir: TempDir,
}

impl Home {
    pub fn new(name: &str) -> Result<Home, Box<dyn Error>> {
        Ok(Home {
            dir: TempDir::new(name)?,
        })
    }

    pub fn data_dir(&self) -> std::path::PathBuf {
        self.dir.path().join("data")
    }

    pub fn config_file(&self) -> std::path::PathBuf {
        self.dir.path().join("config").join(shade_fs::CONFIG_FILE)
    }

    /// A PNG `width` × 1 with the given RGB pixels, written into the home dir.
    pub fn screen(&self, pixels: &[[u8; 3]]) -> Result<String, Box<dyn Error>> {
        let path = self.dir.path().join("screen.png");
        let rgba: Vec<u8> = pixels
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect();
        let width = u32::try_from(pixels.len())?;
        std::fs::write(
            &path,
            shade_platform::RgbaImage::new(width, 1, rgba)?.to_png()?,
        )?;
        Ok(path.to_str().ok_or("temp path is not UTF-8")?.to_owned())
    }

    /// `shade args` in this home, with single instance over the control channel and no way
    /// to reach the desktop: no display, and a session bus address that leads nowhere. Every
    /// test that runs `shade pick` or `shade serve` goes through this.
    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_shade"));
        command
            .args(args)
            .env(DATA_DIR_ENV, self.data_dir())
            .env(CONFIG_DIR_ENV, self.dir.path().join("config"))
            .env(shade_fs::PICTURES_DIR_ENV, self.dir.path().join("pictures"))
            .env("SHADE_INSTANCE", "control")
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!(
                    "unix:path={}",
                    self.dir.path().join("no-bus-M2.19").display()
                ),
            )
            // No X server, and a Wayland socket name that does not exist in a runtime dir of
            // its own, so nothing can reach the desktop this test runs on.
            .env_remove("DISPLAY")
            .env("WAYLAND_DISPLAY", "shade-M2.19-no-display")
            .env("XDG_RUNTIME_DIR", self.dir.path().join("runtime"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// Runs `shade args` in this home to its end.
    pub fn run(&self, args: &[&str]) -> Result<Run, Box<dyn Error>> {
        let Output {
            status,
            stdout,
            stderr,
        } = self.command(args).output()?;
        Ok(Run {
            code: status.code(),
            stdout: String::from_utf8(stdout)?,
            stderr: String::from_utf8(stderr)?,
        })
    }

    /// Starts `shade args` in this home and reads its first stdout line.
    pub fn spawn(&self, args: &[&str]) -> Result<Child, Box<dyn Error>> {
        let mut child = self.command(args).spawn()?;
        let mut stdout = BufReader::new(child.stdout.take().ok_or("no stdout")?);
        let mut first = String::new();
        stdout.read_line(&mut first)?;
        let mut child = Child {
            child,
            _stdout: stdout,
            first: Value::Null,
        };
        child.first = serde_json::from_str(&first)
            .map_err(|e| format!("first line {first:?}: {e}; stderr: {}", child.stderr()))?;
        Ok(child)
    }

    /// Sends one request to the running primary through the control channel.
    pub fn request(&self, id: &str, params: Value) -> Result<Value, Box<dyn Error>> {
        let mut client = shade_control::Client::connect(&self.data_dir())?;
        Ok(serde_json::from_str(&client.request(id, &params)?)?)
    }
}

/// A running `shade` process; killed when dropped so a failing test leaves nothing behind.
pub struct Child {
    child: std::process::Child,
    /// Kept open so the process can still write; the tests read only the first line.
    _stdout: BufReader<std::process::ChildStdout>,
    /// The first stdout line, as JSON.
    pub first: Value,
}

impl Child {
    /// Waits for the process to exit, up to 20 s. Returns its exit code.
    pub fn wait(&mut self) -> Result<Option<i32>, Box<dyn Error>> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Ok(status.code());
            }
            if Instant::now() > deadline {
                return Err(format!("shade did not exit; stderr: {}", self.stderr()).into());
            }
            std::thread::park_timeout(Duration::from_millis(20));
        }
    }

    /// Whether it still runs.
    pub fn running(&mut self) -> Result<bool, Box<dyn Error>> {
        Ok(self.child.try_wait()?.is_none())
    }

    /// Kills it at once, as a crash would.
    pub fn kill(&mut self) -> Result<(), Box<dyn Error>> {
        self.child.kill()?;
        self.child.wait()?;
        Ok(())
    }

    /// What it wrote on stderr so far (only once it exited, to not block).
    pub fn stderr(&mut self) -> String {
        let mut text = String::new();
        if let Ok(Some(_)) = self.child.try_wait()
            && let Some(err) = self.child.stderr.as_mut()
        {
            let _ = err.read_to_string(&mut text);
        }
        text
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
