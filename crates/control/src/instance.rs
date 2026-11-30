//! `platform::Instance` over the control channel: the portable single-instance transport.
//!
//! The first process to write a token file pointing at a live listener is primary. A later
//! one finds the file, pings the port with the token, and becomes secondary when a Shade
//! answers. A file whose port does not answer that way is stale and gets replaced. Two
//! processes racing to replace the same file are settled by [`shade_fs::write_private`]'s
//! compare-before-replace: the loser re-reads and forwards to the winner.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use serde_json::Value;
use shade_core::{Error, ErrorCode, Result};
use shade_platform::{Incoming, Instance, InstanceRequest, Role};

use crate::{Client, Server, TokenFile, token};

/// How many times [`ControlInstance::acquire`] re-reads the token file after losing a race.
const ACQUIRE_ATTEMPTS: usize = 8;

/// Single instance through a token file in the data dir.
#[derive(Debug)]
pub struct ControlInstance {
    data_dir: PathBuf,
    state: State,
}

#[derive(Debug)]
enum State {
    Unclaimed,
    Primary {
        // Dropped first (fields drop in order): queued requests no one will run are dropped,
        // so their connections answer "shutting down" at once and `Server::drop`, which waits
        // for in-flight answers, does not wait on them.
        requests: Receiver<Incoming>,
        server: Server,
    },
    Secondary {
        target: TokenFile,
    },
}

impl ControlInstance {
    /// An instance whose token file lives in `data_dir` (created on [`Instance::acquire`]).
    pub fn new(data_dir: impl Into<PathBuf>) -> ControlInstance {
        ControlInstance {
            data_dir: data_dir.into(),
            state: State::Unclaimed,
        }
    }

    /// The data dir holding the token file.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// The role [`Instance::acquire`] settled on, if it has run.
    pub fn role(&self) -> Option<Role> {
        match self.state {
            State::Unclaimed => None,
            State::Primary { .. } => Some(Role::Primary),
            State::Secondary { .. } => Some(Role::Secondary),
        }
    }

    /// In the primary: the port it listens on.
    pub fn port(&self) -> Option<u16> {
        match &self.state {
            State::Primary { server, .. } => Some(server.port()),
            _ => None,
        }
    }

    /// In the primary: waits up to `timeout` for the next forwarded request. `None` on
    /// timeout, or when this process is not the primary.
    pub fn next_request(&mut self, timeout: Duration) -> Option<Incoming> {
        match &self.state {
            State::Primary { requests, .. } => requests.recv_timeout(timeout).ok(),
            _ => None,
        }
    }

    fn claim(&mut self) -> Result<Role> {
        shade_fs::create_dir_all(&self.data_dir)?;
        for _ in 0..ACQUIRE_ATTEMPTS {
            let (file, version) = token::read(&self.data_dir)?;
            if let Some(file) = file
                && is_live(&file)
            {
                self.state = State::Secondary { target: file };
                return Ok(Role::Secondary);
            }
            // Absent, unreadable or stale: try to become the primary.
            let (server, requests) = Server::bind(token::generate()?)?;
            let mine = TokenFile {
                port: server.port(),
                token: server.token().to_owned(),
                pid: std::process::id(),
            };
            match token::write(&self.data_dir, &mine, &version) {
                // The compare in the write is not a lock: another process that checked
                // before our rename can still land its file after it. Only the process
                // whose file is on disk afterwards is primary; the others look again.
                Ok(_) if token::read(&self.data_dir)?.0.as_ref() == Some(&mine) => {
                    self.state = State::Primary { server, requests };
                    return Ok(Role::Primary);
                }
                Ok(_) => {}
                // Another process replaced the file first; look again.
                Err(e) if e.code == ErrorCode::Io && e.message.starts_with("changed on disk") => {}
                Err(e) => return Err(e),
            }
        }
        Err(Error::new(
            ErrorCode::Io,
            "could not settle which Shade is primary; the token file keeps changing",
        ))
    }
}

/// Whether a Shade that knows this token answers on its port.
fn is_live(file: &TokenFile) -> bool {
    Client::connect_to(file)
        .and_then(|mut client| client.ping())
        .is_ok()
}

impl Instance for ControlInstance {
    fn acquire(&mut self) -> Result<Role, Error> {
        match self.role() {
            Some(role) => Ok(role),
            None => self.claim(),
        }
    }

    fn forward(&mut self, request: InstanceRequest) -> Result<String, Error> {
        let State::Secondary { target } = &self.state else {
            return Err(Error::internal(
                "forward needs a secondary; call acquire first and run locally when primary",
            ));
        };
        let params: Value = serde_json::from_str(&request.params)
            .map_err(|e| Error::bad_params(format!("params are not JSON: {e}")))?;
        Client::connect_to(target)?.request(&request.id, &params)
    }

    fn take_requests(&mut self) -> Vec<Incoming> {
        match &self.state {
            State::Primary { requests, .. } => requests.try_iter().collect(),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use serde_json::json;
    use shade_fs::testing::TempDir;

    use super::*;

    #[test]
    fn a_primary_that_stops_does_not_wait_on_requests_it_never_took() {
        let dir = TempDir::new("M2.19-fix-untaken").unwrap();
        let mut instance = ControlInstance::new(dir.path());
        assert_eq!(instance.acquire().unwrap(), Role::Primary);
        let data_dir = dir.path().to_owned();
        let client = std::thread::spawn(move || {
            Client::connect(&data_dir)
                .unwrap()
                .request("app.version", &json!({}))
        });
        // Wait until the server holds the request, then stop without taking it.
        let deadline = Instant::now() + Duration::from_secs(10);
        while !matches!(&instance.state, State::Primary { server, .. } if server.in_flight() == 1) {
            assert!(Instant::now() < deadline, "the request never arrived");
            std::thread::sleep(Duration::from_millis(5));
        }
        let started = Instant::now();
        drop(instance);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "drop waited on it"
        );
        let answer: Value = serde_json::from_str(&client.join().unwrap().unwrap()).unwrap();
        assert_eq!(answer["error"]["code"], "io", "{answer}");
    }
}
