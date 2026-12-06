//! The primary's side: a loopback listener that turns request lines into [`Incoming`]
//! requests and writes each answer back as one envelope line.

use std::io::BufReader;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anchan_core::{Error, ErrorCode, Result};
use anchan_engine::Envelope;
use anchan_platform::{Incoming, InstanceRequest};
use serde_json::{Value, json};

use crate::{
    ANSWER_TIMEOUT, Line, MAX_LINE_BYTES, RequestLine, envelope_line, error_line, read_line, token,
    write_line,
};

/// Connections served at once; more are answered with an error and closed.
const MAX_CONNECTIONS: usize = 16;

/// Connections over the limit still get one ping answered, so a busy primary is not taken
/// for a stale one. Past this many of those as well, connections are dropped unanswered.
const MAX_BUSY_CONNECTIONS: usize = 16;

/// A connection that sends nothing for this long is closed.
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);

/// How long a connection over the limit has to send its one line.
const BUSY_TIMEOUT: Duration = Duration::from_secs(2);

/// How long dropping a [`Server`] waits for answers it already has to reach their sockets.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

/// A running control server. Dropping it stops accepting connections and waits (up to a few
/// seconds) for every request a connection has registered (right after reading its line, and
/// before handing it to the primary) to get its answer line written, so a primary
/// that exits right after answering, as the headless one does after `pick.loupe.commit` or
/// `app.quit`, still delivers that answer. Connections end at their next request, which then
/// fails with `io`.
#[derive(Debug)]
pub struct Server {
    port: u16,
    token: String,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
    in_flight: Arc<InFlight>,
}

/// Request lines read but not yet answered on their socket, and a way to wait for none.
#[derive(Debug, Default)]
struct InFlight {
    count: Mutex<usize>,
    idle: Condvar,
}

impl InFlight {
    /// Counts one request until the returned guard drops.
    fn start(self: &Arc<Self>) -> InFlightGuard {
        *self.count.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        InFlightGuard(Arc::clone(self))
    }

    /// Waits until no request is in flight, or `timeout` passes.
    fn wait_idle(&self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        let mut count = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        while *count > 0 {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            count = self
                .idle
                .wait_timeout(count, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// One counted request; dropping it uncounts it and wakes [`InFlight::wait_idle`].
struct InFlightGuard(Arc<InFlight>);

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        let mut count = self.0.count.lock().unwrap_or_else(PoisonError::into_inner);
        *count = count.saturating_sub(1);
        if *count == 0 {
            self.0.idle.notify_all();
        }
    }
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
            busy: Arc::new(AtomicUsize::new(0)),
            in_flight: Arc::new(InFlight::default()),
        };
        let in_flight = Arc::clone(&shared.in_flight);
        let accept = {
            let stop = Arc::clone(&stop);
            thread::Builder::new()
                .name("anchan-control-accept".into())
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
            in_flight,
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

    /// Requests read and not yet answered on their socket.
    #[cfg(test)]
    pub(crate) fn in_flight(&self) -> usize {
        *self
            .in_flight
            .count
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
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
        // Answers already handed back by the primary are written by connection threads; do
        // not let the process exit under them.
        self.in_flight.wait_idle(DRAIN_TIMEOUT);
    }
}

/// What every connection thread shares.
#[derive(Clone)]
struct Shared {
    token: String,
    requests: Sender<Incoming>,
    active: Arc<AtomicUsize>,
    busy: Arc<AtomicUsize>,
    in_flight: Arc<InFlight>,
}

/// Accepts connections until `stop` is set, one thread each, up to the connection limits.
fn accept_loop(listener: &TcpListener, stop: &AtomicBool, shared: &Shared) {
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = stream else {
            // Out of file handles or similar: back off rather than spin.
            thread::sleep(Duration::from_millis(20));
            continue;
        };
        let (counter, busy) = if shared.active.fetch_add(1, Ordering::SeqCst) < MAX_CONNECTIONS {
            (Arc::clone(&shared.active), false)
        } else {
            shared.active.fetch_sub(1, Ordering::SeqCst);
            if shared.busy.fetch_add(1, Ordering::SeqCst) >= MAX_BUSY_CONNECTIONS {
                shared.busy.fetch_sub(1, Ordering::SeqCst);
                continue;
            }
            (Arc::clone(&shared.busy), true)
        };
        let conn = shared.clone();
        let release = Arc::clone(&counter);
        let spawned = thread::Builder::new()
            .name("anchan-control-conn".into())
            .spawn(move || {
                serve(stream, &conn, busy);
                release.fetch_sub(1, Ordering::SeqCst);
            });
        if spawned.is_err() {
            counter.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Answers every line on one connection until it closes, goes idle or sends a bad token. A
/// `busy` connection (over the limit) gets one answer: a pong, or an `io` error.
fn serve(stream: TcpStream, shared: &Shared, busy: bool) {
    let timeout = if busy { BUSY_TIMEOUT } else { IDLE_TIMEOUT };
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_nodelay(true);
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_half);
    let mut writer = stream;
    loop {
        let line = read_line(&mut reader, MAX_LINE_BYTES);
        // From here until its answer is written, this request holds up `Server::drop`.
        let _in_flight = shared.in_flight.start();
        let reply = match line {
            Ok(Line::Eof) | Err(_) => return,
            Ok(Line::TooLong) => error_line(Error::bad_params(format!(
                "request line is longer than {MAX_LINE_BYTES} bytes"
            ))),
            Ok(Line::Text(bytes)) => match answer(&bytes, shared, busy) {
                Reply::Line(text) => text,
                Reply::Close(text) => {
                    let _ = write_line(&mut writer, text.as_bytes());
                    return;
                }
            },
        };
        if write_line(&mut writer, reply.as_bytes()).is_err() || busy {
            return;
        }
    }
}

/// What [`serve`] does after one line.
enum Reply {
    /// Send this and keep reading.
    Line(String),
    /// Send this and hang up.
    Close(String),
}

/// The answer to one request line: a refusal, a pong, or the primary's envelope.
fn answer(bytes: &[u8], shared: &Shared, busy: bool) -> Reply {
    let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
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
        return Reply::Line(envelope_line(pong));
    };
    if busy {
        return Reply::Close(error_line(Error::new(
            ErrorCode::Io,
            "too many control connections; try again",
        )));
    }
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
            "this Anchan is shutting down",
        )));
    }
    match rx.recv_timeout(ANSWER_TIMEOUT) {
        Ok(envelope) => Reply::Line(envelope),
        Err(e) => Reply::Line(error_line(Error::new(
            ErrorCode::Io,
            format!("the running Anchan did not answer: {e}"),
        ))),
    }
}
