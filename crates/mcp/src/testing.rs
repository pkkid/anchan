//! A scripted MCP client for tests, in this crate and in the app (`anchan mcp` run as a
//! subprocess).
//!
//! [`Client`] speaks newline-delimited JSON-RPC over any reader and writer. [`spawn`] starts a
//! command (such as the `anchan` binary with `mcp`) and connects a client to its stdin and
//! stdout. [`transcript`] runs a [`Server`] in process over fixed input and returns every
//! line it wrote.

use std::error::Error;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::thread::JoinHandle;

use serde_json::{Value, json};

use crate::names::tool_name;
use crate::server::{LEGACY_VERSIONS, Server};

/// Errors from the test client.
pub type ClientError = Box<dyn Error + Send + Sync>;

/// A newline-delimited JSON-RPC client.
pub struct Client<W: Write, R: BufRead> {
    writer: W,
    reader: R,
    next_id: u64,
}

impl<W: Write, R: BufRead> Client<W, R> {
    /// A client that writes requests to `writer` and reads responses from `reader`.
    pub fn new(writer: W, reader: R) -> Self {
        Client {
            writer,
            reader,
            next_id: 1,
        }
    }

    /// Sends one raw line (a newline is added).
    pub fn send_line(&mut self, line: &str) -> Result<(), ClientError> {
        self.writer.write_all(line.as_bytes())?;
        self.writer.write_all(b"\n")?;
        self.writer.flush()?;
        Ok(())
    }

    /// Reads the next line the server wrote, as JSON. Fails at end of output.
    pub fn read_message(&mut self) -> Result<Value, ClientError> {
        let mut line = String::new();
        if self.reader.read_line(&mut line)? == 0 {
            return Err("the server closed its output".into());
        }
        Ok(serde_json::from_str(&line)?)
    }

    /// Sends a notification (no id, no answer).
    pub fn notify(&mut self, method: &str, params: Value) -> Result<(), ClientError> {
        let message = json!({ "jsonrpc": "2.0", "method": method, "params": params });
        self.send_line(&message.to_string())
    }

    /// Sends a request and returns the whole response (`result` or `error`). The server
    /// answers in order, so the next line is the answer; its id is checked.
    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, ClientError> {
        let id = self.next_id;
        self.next_id += 1;
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        self.send_line(&message.to_string())?;
        let response = self.read_message()?;
        if response["id"] != json!(id) {
            return Err(format!("expected the answer to request {id}, got {response}").into());
        }
        Ok(response)
    }

    /// Sends a request and returns its `result`, failing on a JSON-RPC error.
    pub fn result(&mut self, method: &str, params: Value) -> Result<Value, ClientError> {
        let mut response = self.request(method, params)?;
        match response.get_mut("result") {
            Some(result) => Ok(result.take()),
            None => Err(format!("{method} failed: {response}").into()),
        }
    }

    /// The legacy handshake: `initialize` with the newest legacy version, then
    /// `notifications/initialized`. Returns the `initialize` result.
    pub fn initialize(&mut self) -> Result<Value, ClientError> {
        let version = LEGACY_VERSIONS.first().copied().unwrap_or_default();
        let result = self.result(
            "initialize",
            json!({
                "protocolVersion": version,
                "capabilities": {},
                "clientInfo": { "name": "anchan-test-client", "version": "0" },
            }),
        )?;
        self.notify("notifications/initialized", json!({}))?;
        Ok(result)
    }

    /// Every tool from `tools/list`.
    pub fn tools(&mut self) -> Result<Vec<Value>, ClientError> {
        let mut result = self.result("tools/list", json!({}))?;
        match result.get_mut("tools").map(Value::take) {
            Some(Value::Array(tools)) => Ok(tools),
            _ => Err(format!("tools/list gave no tools: {result}").into()),
        }
    }

    /// Calls a tool and returns the `tools/call` result (`content`, `structuredContent`,
    /// `isError`).
    pub fn call(&mut self, tool: &str, arguments: Value) -> Result<Value, ClientError> {
        self.result(
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        )
    }

    /// Runs a command through its own tool and returns the envelope.
    pub fn run(&mut self, id: &str, params: Value) -> Result<Value, ClientError> {
        let mut result = self.call(&tool_name(id), params)?;
        match result.get_mut("structuredContent") {
            Some(envelope) => Ok(envelope.take()),
            None => Err(format!("no structuredContent: {result}").into()),
        }
    }
}

/// A child process with a client on its stdin and stdout, and its stderr collected.
pub struct Spawned {
    /// The client. Drop it, or call [`Spawned::finish`], to close the child's stdin.
    pub client: Client<ChildStdin, BufReader<ChildStdout>>,
    child: Child,
    stderr: Option<JoinHandle<String>>,
}

/// How a spawned server ended.
pub struct Finished {
    /// Its exit status.
    pub status: ExitStatus,
    /// What it wrote to stdout after the last response the client read.
    pub rest: String,
    /// Everything it wrote to stderr.
    pub stderr: String,
}

/// Starts `command` with piped stdio and connects a client to it.
pub fn spawn(command: &mut Command) -> Result<Spawned, ClientError> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err("the child has no stdin or stdout".into());
    };
    // Drain stderr on a thread so a chatty child never blocks on a full pipe.
    let stderr = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = pipe.read_to_string(&mut text);
            text
        })
    });
    Ok(Spawned {
        client: Client::new(stdin, BufReader::new(stdout)),
        child,
        stderr,
    })
}

impl Spawned {
    /// Closes the child's stdin, waits for it to exit, and returns its status, any stdout it
    /// wrote that was not read, and its stderr.
    pub fn finish(self) -> Result<Finished, ClientError> {
        let Spawned {
            client,
            mut child,
            stderr,
        } = self;
        let Client { writer, reader, .. } = client;
        drop(writer);
        let mut rest = String::new();
        let mut reader = reader;
        reader.read_to_string(&mut rest)?;
        let status = child.wait()?;
        let stderr = match stderr {
            Some(handle) => handle.join().unwrap_or_default(),
            None => String::new(),
        };
        Ok(Finished {
            status,
            rest,
            stderr,
        })
    }
}

/// Runs `server` over `input` in process. Returns every line it wrote to stdout as JSON, and
/// what it logged.
pub fn transcript(server: &mut Server, input: &[u8]) -> Result<(Vec<Value>, String), ClientError> {
    let mut reader = io::Cursor::new(input);
    let mut output = Vec::new();
    let mut log = Vec::new();
    server.serve(&mut reader, &mut output, &mut log)?;
    let text = String::from_utf8(output)?;
    let lines = text
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<Vec<Value>, _>>()?;
    Ok((lines, String::from_utf8_lossy(&log).into_owned()))
}
