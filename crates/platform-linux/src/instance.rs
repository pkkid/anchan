//! `platform::Instance` over D-Bus: owning `io.github.pkkid.Anchan` on the session bus makes
//! Anchan single-instance.
//!
//! [`Instance::acquire`] opens its own session bus connection with the [`OBJECT_PATH`] object
//! already served on it (see `serve` for why not the shared portal connection), then asks for
//! [`BUS_NAME`] without queueing. Getting the name makes this process primary; finding it
//! taken makes it secondary, and the object is taken down again. A secondary's
//! [`Instance::forward`] calls `Run(id, params_json) -> envelope_json` on the primary and
//! returns the envelope it answers.
//!
//! The primary checks every call before it reaches the session: an `id` that is empty or over
//! [`MAX_ID_BYTES`], params over [`MAX_PARAMS_BYTES`], params that are not JSON, or JSON that
//! is not an object, get a `bad_params` envelope, and the primary keeps serving. A call with
//! the wrong D-Bus argument types is refused by zbus with `InvalidArgs` before it gets here.
//!
//! The object and the client work over any zbus connection, so tests run them over a
//! peer-to-peer link on a Unix socket pair ([`DbusInstance::peer_primary`] and
//! [`DbusInstance::peer_secondary`]) with no bus daemon and no name.

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::task::Poll;
use std::time::{Duration, Instant};

use anchan_core::{Error, ErrorCode, Result};
use anchan_platform::{Incoming, Instance, InstanceRequest, Role};
use serde_json::{Value, json};
use zbus::fdo::{RequestNameFlags, RequestNameReply};

use crate::portal::{Failure, block_on};

/// The well-known name the primary owns on the session bus.
pub const BUS_NAME: &str = "io.github.pkkid.Anchan";

/// Where the primary exports its object.
pub const OBJECT_PATH: &str = "/io/github/pkkid/Anchan";

/// The interface that carries `Run`.
pub const INTERFACE: &str = "io.github.pkkid.Anchan";

/// The longest params text the primary accepts: 16 MiB, the control channel's line limit.
pub const MAX_PARAMS_BYTES: usize = 16 * 1024 * 1024;

/// The longest command id the primary accepts.
pub const MAX_ID_BYTES: usize = 256;

/// Calls the primary holds at once while they wait for the session. More get an `io`
/// envelope at once, so a flood cannot tie up threads.
pub const MAX_IN_FLIGHT: usize = 16;

/// How long the primary waits for the session to answer one call.
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a secondary waits for the primary's reply. A little longer than
/// [`ANSWER_TIMEOUT`], so a slow session still comes back as the primary's own envelope.
pub const FORWARD_TIMEOUT: Duration = Duration::from_secs(35);

/// Single instance through a well-known name on the session bus.
#[derive(Debug)]
pub struct DbusInstance {
    state: State,
}

#[derive(Debug)]
enum State {
    Unclaimed,
    Primary {
        conn: zbus::Connection,
        /// Whether this process owns [`BUS_NAME`] (not on a peer-to-peer link).
        named: bool,
        requests: Receiver<Queued>,
    },
    Secondary {
        conn: zbus::Connection,
        /// Who to call: [`BUS_NAME`] on a bus, nobody on a peer-to-peer link.
        destination: Option<&'static str>,
    },
}

impl Default for DbusInstance {
    fn default() -> Self {
        DbusInstance::session()
    }
}

impl DbusInstance {
    /// An instance on the session bus. Nothing touches the bus until [`Instance::acquire`];
    /// no session bus then is `unsupported`.
    pub fn session() -> DbusInstance {
        DbusInstance {
            state: State::Unclaimed,
        }
    }

    /// The primary end of a peer-to-peer link: builds `builder` (a `p2p` server or client
    /// over one socket) with the object served on it, with no bus and no name. Blocks until
    /// the peer has connected. For tests and tools; a desktop Anchan uses [`session`].
    ///
    /// [`session`]: DbusInstance::session
    pub fn peer_primary(builder: zbus::connection::Builder<'static>) -> Result<DbusInstance> {
        let (conn, requests) = serve(builder)?;
        Ok(DbusInstance {
            state: State::Primary {
                conn,
                named: false,
                requests,
            },
        })
    }

    /// The secondary end of a peer-to-peer link: [`Instance::forward`] calls the peer.
    pub fn peer_secondary(conn: zbus::Connection) -> DbusInstance {
        DbusInstance {
            state: State::Secondary {
                conn,
                destination: None,
            },
        }
    }

    /// The role [`Instance::acquire`] settled on, if it has run.
    pub fn role(&self) -> Option<Role> {
        match self.state {
            State::Unclaimed => None,
            State::Primary { .. } => Some(Role::Primary),
            State::Secondary { .. } => Some(Role::Secondary),
        }
    }

    /// In the primary: waits up to `timeout` for the next forwarded request. `None` on
    /// timeout, or when this process is not the primary.
    pub fn next_request(&mut self, timeout: Duration) -> Option<Incoming> {
        match &self.state {
            State::Primary { requests, .. } => {
                let deadline = Instant::now().checked_add(timeout);
                loop {
                    let queued = match deadline {
                        Some(at) => requests
                            .recv_timeout(at.saturating_duration_since(Instant::now()))
                            .ok()?,
                        None => requests.recv().ok()?,
                    };
                    if let Some(incoming) = queued.live(Instant::now()) {
                        return Some(incoming);
                    }
                }
            }
            _ => None,
        }
    }

    fn claim(&mut self) -> Result<Role> {
        let builder = zbus::connection::Builder::session().map_err(no_bus)?;
        // The object is served before the name is asked for, so a call that arrives the
        // moment the name is ours is answered.
        let (conn, requests) = serve(builder).map_err(|e| match e.code {
            ErrorCode::Io => Error::new(ErrorCode::Unsupported, e.message),
            _ => e,
        })?;
        let flags = RequestNameFlags::DoNotQueue.into();
        match role_of(block_on(conn.request_name_with_flags(BUS_NAME, flags)))? {
            Role::Primary => {
                self.state = State::Primary {
                    conn,
                    named: true,
                    requests,
                };
                Ok(Role::Primary)
            }
            Role::Secondary => {
                unexport(&conn);
                self.state = State::Secondary {
                    conn,
                    destination: Some(BUS_NAME),
                };
                Ok(Role::Secondary)
            }
        }
    }
}

/// What asking for [`BUS_NAME`] without queueing means for this process. zbus answers a
/// taken name with `Err(NameTaken)`, not `Ok(Exists)`.
fn role_of(reply: zbus::Result<RequestNameReply>) -> Result<Role> {
    match reply {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => Ok(Role::Primary),
        Ok(RequestNameReply::Exists | RequestNameReply::InQueue) | Err(zbus::Error::NameTaken) => {
            Ok(Role::Secondary)
        }
        Err(e) => Err(Error::new(
            ErrorCode::Io,
            format!("cannot ask the session bus for {BUS_NAME}: {e}"),
        )),
    }
}

impl Drop for DbusInstance {
    fn drop(&mut self) {
        // Give the name back at once rather than when the socket is closed.
        if let State::Primary {
            conn, named: true, ..
        } = &self.state
        {
            let _ = block_on(conn.release_name(BUS_NAME));
        }
    }
}

impl Instance for DbusInstance {
    fn acquire(&mut self) -> Result<Role, Error> {
        match self.role() {
            Some(role) => Ok(role),
            None => self.claim(),
        }
    }

    fn forward(&mut self, request: InstanceRequest) -> Result<String, Error> {
        let State::Secondary { conn, destination } = &self.state else {
            return Err(Error::internal(
                "forward needs a secondary; call acquire first and run locally when primary",
            ));
        };
        // Catch bad params here, before a round trip; the primary checks them again.
        let request = checked(request)?;
        let body = (request.id.as_str(), request.params.as_str());
        let call = conn.call_method(*destination, OBJECT_PATH, Some(INTERFACE), "Run", &body);
        let reply = block_on(within(FORWARD_TIMEOUT, call))
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::Io,
                    format!(
                        "the running Anchan did not answer within {}s",
                        FORWARD_TIMEOUT.as_secs()
                    ),
                )
            })?
            .map_err(|e| {
                Error::new(
                    ErrorCode::Io,
                    format!("cannot reach the running Anchan: {e}"),
                )
            })?;
        reply.body().deserialize::<String>().map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("the running Anchan answered something other than an envelope: {e}"),
            )
        })
    }

    fn take_requests(&mut self) -> Vec<Incoming> {
        match &self.state {
            State::Primary { requests, .. } => {
                let now = Instant::now();
                requests.try_iter().filter_map(|q| q.live(now)).collect()
            }
            _ => Vec::new(),
        }
    }
}

/// Builds a connection with a fresh `Service` at [`OBJECT_PATH`] and returns it with the
/// receiving end of its requests.
///
/// The object goes on the builder (`serve_at`), not on the built connection: zbus starts an
/// object server added later on its executor, and a call that arrives before that has
/// started is dropped unanswered. `serve_at` waits for it to start.
fn serve(
    builder: zbus::connection::Builder<'static>,
) -> Result<(zbus::Connection, Receiver<Queued>)> {
    let (tx, rx) = mpsc::sync_channel(MAX_IN_FLIGHT);
    let service = Service {
        requests: tx,
        in_flight: Arc::new(AtomicUsize::new(0)),
    };
    let conn = block_on(async { builder.serve_at(OBJECT_PATH, service)?.build().await })
        .map_err(|e| Error::new(ErrorCode::Io, format!("cannot serve {OBJECT_PATH}: {e}")))?;
    Ok((conn, rx))
}

/// No session bus address, or none that answers.
fn no_bus(e: zbus::Error) -> Error {
    Error::from(Failure::Missing(format!("no session bus ({e})")))
}

/// Takes the object down again. Nothing to do when it is already gone.
fn unexport(conn: &zbus::Connection) {
    let _ = block_on(conn.object_server().remove::<Service, _>(OBJECT_PATH));
}

/// Runs `future` for at most `limit`. `None` when time ran out first.
async fn within<F: Future>(limit: Duration, future: F) -> Option<F::Output> {
    let mut future = pin!(future);
    let mut timer = pin!(async_io::Timer::after(limit));
    std::future::poll_fn(|cx| {
        if let Poll::Ready(out) = future.as_mut().poll(cx) {
            return Poll::Ready(Some(out));
        }
        match timer.as_mut().poll(cx) {
            Poll::Ready(_) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

/// Checks a request the way the primary does: a short non-empty id, and params that are a
/// JSON object no longer than [`MAX_PARAMS_BYTES`]. Gives the request back with its params
/// in compact form.
pub fn checked(request: InstanceRequest) -> Result<InstanceRequest> {
    if request.id.is_empty() {
        return Err(Error::bad_params("the command id is empty"));
    }
    if request.id.len() > MAX_ID_BYTES {
        return Err(Error::bad_params(format!(
            "the command id is longer than {MAX_ID_BYTES} bytes"
        )));
    }
    if request.params.len() > MAX_PARAMS_BYTES {
        return Err(Error::bad_params(format!(
            "params are longer than {MAX_PARAMS_BYTES} bytes"
        )));
    }
    let params: Value = serde_json::from_str(&request.params)
        .map_err(|e| Error::bad_params(format!("params are not JSON: {e}")))?;
    if !params.is_object() {
        return Err(Error::bad_params("params must be a JSON object"));
    }
    Ok(InstanceRequest {
        id: request.id,
        params: params.to_string(),
    })
}

/// A failure envelope, as the engine prints it: `{"ok": false, "error": {code, message}}`.
/// This crate sits below the engine, so it builds the same shape from the shared error.
pub fn error_envelope(error: Error) -> String {
    json!({ "ok": false, "error": error }).to_string()
}

/// A forwarded request waiting for the session, with when it arrived.
#[derive(Debug)]
struct Queued {
    at: Instant,
    incoming: Incoming,
}

impl Queued {
    /// The request, unless its caller has already been told it timed out. Running a command
    /// nobody waits for any more (a late pick, say) would surprise the user.
    fn live(self, now: Instant) -> Option<Incoming> {
        (now.saturating_duration_since(self.at) < ANSWER_TIMEOUT).then_some(self.incoming)
    }
}

/// The object the primary serves.
struct Service {
    requests: SyncSender<Queued>,
    in_flight: Arc<AtomicUsize>,
}

/// One of [`MAX_IN_FLIGHT`] places; giving it back on drop.
struct Slot(Arc<AtomicUsize>);

impl Slot {
    fn take(count: &Arc<AtomicUsize>) -> Option<Slot> {
        if count.fetch_add(1, Ordering::SeqCst) < MAX_IN_FLIGHT {
            Some(Slot(Arc::clone(count)))
        } else {
            count.fetch_sub(1, Ordering::SeqCst);
            None
        }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[zbus::interface(name = "io.github.pkkid.Anchan")]
impl Service {
    /// Runs one command in this Anchan and answers its envelope as JSON text.
    async fn run(&self, id: String, params_json: String) -> String {
        let request = match checked(InstanceRequest {
            id,
            params: params_json,
        }) {
            Ok(request) => request,
            Err(e) => return error_envelope(e),
        };
        let Some(_slot) = Slot::take(&self.in_flight) else {
            return error_envelope(Error::new(
                ErrorCode::Io,
                "too many forwarded commands are waiting; try again",
            ));
        };
        let (tx, rx) = mpsc::channel();
        let at = Instant::now();
        let queued = Queued {
            at,
            incoming: Incoming::new(request, tx),
        };
        match self.requests.try_send(queued) {
            Ok(()) => {}
            // Requests whose callers gave up still wait for the session to take them.
            Err(TrySendError::Full(_)) => {
                return error_envelope(Error::new(
                    ErrorCode::Io,
                    "this Anchan is not taking forwarded commands; try again",
                ));
            }
            Err(TrySendError::Disconnected(_)) => {
                return error_envelope(Error::new(ErrorCode::Io, "this Anchan is shutting down"));
            }
        }
        // Wait off the bus executor, so other calls (and portal replies) keep flowing.
        // One clock for both sides: the session stops taking the request when this stops
        // waiting for it.
        let wait = move || rx.recv_timeout(ANSWER_TIMEOUT.saturating_sub(at.elapsed()));
        match blocking::unblock(wait).await {
            Ok(envelope) => envelope,
            Err(e) => error_envelope(Error::new(
                ErrorCode::Io,
                format!("the running Anchan did not answer: {e}"),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taken_name_makes_a_secondary() {
        use RequestNameReply::*;
        assert_eq!(role_of(Ok(PrimaryOwner)).unwrap(), Role::Primary);
        assert_eq!(role_of(Ok(AlreadyOwner)).unwrap(), Role::Primary);
        assert_eq!(role_of(Ok(Exists)).unwrap(), Role::Secondary);
        assert_eq!(
            role_of(Err(zbus::Error::NameTaken)).unwrap(),
            Role::Secondary
        );
        let err = role_of(Err(zbus::Error::Failure("bus went away".into()))).unwrap_err();
        assert_eq!(err.code, ErrorCode::Io);
    }

    #[test]
    fn requests_whose_callers_gave_up_are_dropped() {
        let queued = || Queued {
            at: Instant::now(),
            incoming: Incoming::new(
                InstanceRequest {
                    id: "pick.start".into(),
                    params: "{}".into(),
                },
                mpsc::channel().0,
            ),
        };
        let fresh = queued();
        let at = fresh.at;
        assert!(fresh.live(at + ANSWER_TIMEOUT / 2).is_some());
        let stale = queued();
        let at = stale.at;
        assert!(stale.live(at + ANSWER_TIMEOUT).is_none());
    }
}
