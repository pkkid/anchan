//! The primary's side: a loopback listener that turns request lines into [`Incoming`]
//! requests and writes each answer back as one envelope line.

use std::io::{BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{Value, json};
use shade_core::{Error, ErrorCode, Result};
use shade_engine::Envelope;
use shade_platform::{Incoming, InstanceRequest};

use crate::{ANSWER_TIMEOUT, Line, MAX_LINE_BYTES, RequestLine, error_line, read_line, token};

/// Connections served at once; more are answered with an error and closed.
const MAX_CONNECTIONS: usize = 16;

/// A connection that sends nothing for this long is closed.
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);

/// A running control server. Dropping it stops accepting connections; ones already open end
/// at their next request, which then fails with `io`.
#[derive(Debug)]
pub struct Server {
    port: u16,
    token: String,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
}

impl Server {
    /// Listens on `127.0.0.1` at a port the OS picks, accepting lines that carry `token`.
    /// Requests arrive on the returned receiver, oldest first.
    pub fn bind(token: String) -> Result<(Server, Receiver<Incoming>)> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("cannot listen on the loopback address: {e}"),
            )
        })?;
        let port = listener
            .local_addr()
            .map_err(|e| Error::new(ErrorCode::Io, format!("cannot read the listen port: {e}")))?
            .port();
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let shared = Shared {
            token: token.clone(),
            requests: tx,
            active: Arc::new(AtomicUsize::new(0)),
        };
        let accept = {
            let stop = Arc::clone(&stop);
            thread::Builder::new()
                .name("shade-control-accept".into())
                .spawn(move || accept_loop(&listener, &stop, &shared))
                .map_err(|e| {
                    Error::new(
                        ErrorCode::Io,
                        format!("cannot start the control thread: {e}"),
                    )
                })?
        };
        let server = Server {
            port,
            token,
            stop,
            accept: Some(accept),
        };
        Ok((server, rx))
    }

    /// The port it listens on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The token request lines must carry.
    pub fn token(&self) -> &str {
        &self.token
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the blocking accept so it sees the flag.
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let _ = TcpStream::connect_timeout(&addr, Duration::from_secs(1));
        if let Some(handle) = self.accept.take() {
            let _ = handle.join();
        }
    }
}

/// What every connection thread shares.
#[derive(Clone)]
struct Shared {
    token: String,
    requests: Sender<Incoming>,
    active: Arc<AtomicUsize>,
}

fn accept_loop(listener: &TcpListener, stop: &AtomicBool, shared: &Shared) {
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok(mut stream) = stream else {
            // Out of file handles or similar: back off rather than spin.
            thread::sleep(Duration::from_millis(20));
            continue;
        };
        if shared.active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            shared.active.fetch_sub(1, Ordering::SeqCst);
            let busy = Error::new(ErrorCode::Io, "too many control connections; try again");
            let _ = write_line(&mut stream, &error_line(busy));
            continue;
        }
        let conn = shared.clone();
        let spawned = thread::Builder::new()
            .name("shade-control-conn".into())
            .spawn(move || {
                serve(stream, &conn);
                conn.active.fetch_sub(1, Ordering::SeqCst);
            });
        if spawned.is_err() {
            shared.active.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Answers every line on one connection until it closes, goes idle or sends a bad token.
fn serve(stream: TcpStream, shared: &Shared) {
    let _ = stream.set_read_timeout(Some(IDLE_TIMEOUT));
    let _ = stream.set_nodelay(true);
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_half);
    let mut writer = stream;
    loop {
        let reply = match read_line(&mut reader, MAX_LINE_BYTES) {
            Ok(Line::Eof) | Err(_) => return,
            Ok(Line::TooLong) => error_line(Error::bad_params(format!(
                "request line is longer than {MAX_LINE_BYTES} bytes"
            ))),
            Ok(Line::Text(bytes)) => match answer(&bytes, shared) {
                Reply::Line(text) => text,
                Reply::Skip => continue,
                Reply::Close(text) => {
                    let _ = write_line(&mut writer, &text);
                    return;
                }
            },
        };
        if write_line(&mut writer, &reply).is_err() {
            return;
        }
    }
}

enum Reply {
    /// Send this and keep reading.
    Line(String),
    /// A blank line: nothing to answer.
    Skip,
    /// Send this and hang up.
    Close(String),
}

fn answer(bytes: &[u8], shared: &Shared) -> Reply {
    let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Reply::Skip;
    }
    let line: RequestLine = match serde_json::from_slice(bytes) {
        Ok(line) => line,
        Err(e) => {
            return Reply::Line(error_line(Error::bad_params(format!(
                "not a request line ({{\"token\", \"id\", \"params\"}}): {e}"
            ))));
        }
    };
    let authorised = line
        .token
        .as_deref()
        .is_some_and(|t| token::matches(&shared.token, t));
    if !authorised {
        return Reply::Close(error_line(Error::new(
            ErrorCode::PermissionDenied,
            "missing or wrong control token",
        )));
    }
    let Some(id) = line.id else {
        let pong = Envelope::ok(json!({ "pid": std::process::id() }));
        return Reply::Line(crate::envelope_line(pong));
    };
    let params = match line.params {
        None => Value::Object(Default::default()),
        Some(v @ Value::Object(_)) => v,
        Some(_) => {
            return Reply::Line(error_line(Error::bad_params("params must be an object")));
        }
    };
    let (tx, rx) = mpsc::channel();
    let request = InstanceRequest {
        id,
        params: params.to_string(),
    };
    if shared.requests.send(Incoming::new(request, tx)).is_err() {
        return Reply::Line(error_line(Error::new(
            ErrorCode::Io,
            "this Shade is shutting down",
        )));
    }
    match rx.recv_timeout(ANSWER_TIMEOUT) {
        Ok(envelope) => Reply::Line(envelope),
        Err(e) => Reply::Line(error_line(Error::new(
            ErrorCode::Io,
            format!("the running Shade did not answer: {e}"),
        ))),
    }
}

fn write_line(stream: &mut TcpStream, text: &str) -> std::io::Result<()> {
    let mut bytes = Vec::with_capacity(text.len().saturating_add(1));
    bytes.extend_from_slice(text.as_bytes());
    bytes.push(b'\n');
    stream.write_all(&bytes)?;
    stream.flush()
}
