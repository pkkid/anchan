//! Integration tests for anchan-control: the channel on the wire and the instance hand-off.

#[path = "control/channel.rs"]
mod channel;
#[path = "control/instance.rs"]
mod instance;

pub use support::*;

/// Shared helpers. Under `cfg(test)` so the test-only lints (unwrap, panic) apply.
#[cfg(test)]
mod support {
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use anchan_control::ControlInstance;
    use anchan_engine::Session;
    use anchan_platform::{Instance, Role};
    use serde_json::Value;

    /// A primary on its own thread, answering forwarded requests from a real session until it is
    /// dropped. Dropping it stops the control server too.
    pub struct Primary {
        pub port: u16,
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
    }

    impl Primary {
        pub fn start(data_dir: &Path) -> Primary {
            let mut instance = ControlInstance::new(data_dir);
            assert_eq!(instance.acquire().unwrap(), Role::Primary);
            let port = instance.port().unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&stop);
            let handle = thread::spawn(move || {
                let mut session = Session::new().unwrap();
                while !flag.load(Ordering::SeqCst) {
                    if let Some(incoming) = instance.next_request(Duration::from_millis(20)) {
                        let params: Value = serde_json::from_str(&incoming.request.params).unwrap();
                        let envelope = session.execute_envelope(&incoming.request.id, params);
                        incoming.reply(serde_json::to_string(&envelope).unwrap());
                    }
                }
            });
            Primary {
                port,
                stop,
                handle: Some(handle),
            }
        }
    }

    impl Drop for Primary {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    /// What a fresh local session answers, to compare forwarded envelopes against.
    pub fn local(id: &str, params: Value) -> Value {
        let envelope = Session::new().unwrap().execute_envelope(id, params);
        serde_json::to_value(envelope).unwrap()
    }

    pub fn parse(line: &str) -> Value {
        serde_json::from_str(line).unwrap_or_else(|e| panic!("not JSON: {line}: {e}"))
    }

    /// The error code of an envelope line, or `None` for a success.
    pub fn code(line: &str) -> Option<String> {
        let v = parse(line);
        if v["ok"] == true {
            None
        } else {
            Some(v["error"]["code"].as_str().unwrap().to_owned())
        }
    }
}
