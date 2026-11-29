//! Runs the built `shade` binary in scratch data and config dirs, and runs the same steps on
//! an in-process `Session` to compare against.

use std::error::Error;
use std::io::Write;
use std::process::{Command, Output, Stdio};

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
