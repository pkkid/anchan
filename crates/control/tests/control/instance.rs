//! Single instance: who becomes primary, forwarding, and stale token files.

use std::net::{Ipv4Addr, TcpListener};
use std::sync::{Arc, Barrier};
use std::thread;

use serde_json::json;
use shade_control::{ControlInstance, TokenFile, token};
use shade_fs::Version;
use shade_fs::testing::TempDir;
use shade_platform::{Instance, InstanceRequest, Role};

use super::{Primary, local, parse};

fn about() -> InstanceRequest {
    InstanceRequest {
        id: "app.about".into(),
        params: "{}".into(),
    }
}

#[cfg(test)]
/// A port nothing listens on any more.
fn dead_port() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.local_addr().unwrap().port()
}

#[test]
fn the_second_instance_forwards_and_gets_the_primarys_envelope() {
    let dir = TempDir::new("control-two").unwrap();
    let _primary = Primary::start(dir.path());

    let mut second = ControlInstance::new(dir.path());
    assert_eq!(second.acquire().unwrap(), Role::Secondary);
    // Asking again keeps the answer.
    assert_eq!(second.acquire().unwrap(), Role::Secondary);
    let envelope = second.forward(about()).unwrap();
    assert_eq!(parse(&envelope), local("app.about", json!({})));

    let failing = InstanceRequest {
        id: "pick.nope".into(),
        params: "{}".into(),
    };
    let envelope = second.forward(failing).unwrap();
    assert_eq!(parse(&envelope), local("pick.nope", json!({})));
    assert!(second.take_requests().is_empty());
}

#[test]
fn requests_reach_the_primary_through_take_requests() {
    let dir = TempDir::new("control-take").unwrap();
    let mut first = ControlInstance::new(dir.path());
    assert_eq!(first.acquire().unwrap(), Role::Primary);
    assert!(first.take_requests().is_empty());

    let path = dir.path().to_path_buf();
    let sender = thread::spawn(move || {
        let mut second = ControlInstance::new(path);
        assert_eq!(second.acquire().unwrap(), Role::Secondary);
        second
            .forward(InstanceRequest {
                id: "app.open".into(),
                params: r#"{"tool":"pick"}"#.into(),
            })
            .unwrap()
    });
    let incoming = loop {
        let mut got = first.take_requests();
        if let Some(incoming) = got.pop() {
            break incoming;
        }
        thread::yield_now();
    };
    assert_eq!(incoming.request.id, "app.open");
    assert_eq!(parse(&incoming.request.params), json!({"tool": "pick"}));
    incoming.reply(r#"{"ok":true,"result":"done"}"#.into());
    assert_eq!(sender.join().unwrap(), r#"{"ok":true,"result":"done"}"#);
}

#[test]
fn a_request_the_primary_drops_fails_with_io() {
    let dir = TempDir::new("control-dropped").unwrap();
    let mut first = ControlInstance::new(dir.path());
    assert_eq!(first.acquire().unwrap(), Role::Primary);
    let path = dir.path().to_path_buf();
    let sender = thread::spawn(move || {
        let mut second = ControlInstance::new(path);
        second.acquire().unwrap();
        second.forward(about()).unwrap()
    });
    let incoming = first
        .next_request(std::time::Duration::from_secs(10))
        .unwrap();
    drop(incoming);
    let envelope = sender.join().unwrap();
    assert_eq!(parse(&envelope)["error"]["code"], "io");
}

#[test]
fn forwarding_from_the_primary_or_before_acquire_is_refused() {
    let dir = TempDir::new("control-forward-primary").unwrap();
    let mut unclaimed = ControlInstance::new(dir.path());
    assert!(unclaimed.forward(about()).is_err());
    let mut first = ControlInstance::new(dir.path());
    assert_eq!(first.acquire().unwrap(), Role::Primary);
    assert!(first.forward(about()).is_err());
}

#[test]
fn a_stale_token_file_from_a_dead_process_does_not_block_a_new_primary() {
    let dir = TempDir::new("control-stale").unwrap();
    let stale = TokenFile {
        port: dead_port(),
        token: token::generate().unwrap(),
        pid: 999_999,
    };
    token::write(dir.path(), &stale, &Version::Absent).unwrap();

    let mut first = ControlInstance::new(dir.path());
    assert_eq!(first.acquire().unwrap(), Role::Primary);
    let now = token::read(dir.path()).unwrap().0.unwrap();
    assert_ne!(now, stale);
    assert_eq!(Some(now.port), first.port());

    // And the new primary is the one a later Shade finds.
    let mut second = ControlInstance::new(dir.path());
    assert_eq!(second.acquire().unwrap(), Role::Secondary);
}

#[test]
fn a_primary_that_exited_leaves_a_file_the_next_one_replaces() {
    let dir = TempDir::new("control-exited").unwrap();
    {
        let mut first = ControlInstance::new(dir.path());
        assert_eq!(first.acquire().unwrap(), Role::Primary);
    }
    let mut next = ControlInstance::new(dir.path());
    assert_eq!(next.acquire().unwrap(), Role::Primary);
}

#[test]
fn a_port_reused_by_something_else_is_stale() {
    let dir = TempDir::new("control-reused").unwrap();
    // Something that accepts and hangs up, like an unrelated program on the old port.
    let other = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = other.local_addr().unwrap().port();
    let acceptor = thread::spawn(move || {
        let _ = other.accept();
    });
    let stale = TokenFile {
        port,
        token: token::generate().unwrap(),
        pid: 999_999,
    };
    token::write(dir.path(), &stale, &Version::Absent).unwrap();
    let mut first = ControlInstance::new(dir.path());
    assert_eq!(first.acquire().unwrap(), Role::Primary);
    acceptor.join().unwrap();
}

#[test]
fn a_garbled_token_file_is_replaced() {
    let dir = TempDir::new("control-garbled").unwrap();
    shade_fs::write(&token::path(dir.path()), b"not json", &Version::Absent).unwrap();
    let mut first = ControlInstance::new(dir.path());
    assert_eq!(first.acquire().unwrap(), Role::Primary);
    assert!(token::read(dir.path()).unwrap().0.is_some());
}

#[test]
fn the_data_dir_is_created_when_missing() {
    let dir = TempDir::new("control-mkdir").unwrap();
    let data = dir.path().join("nested").join("data");
    let mut first = ControlInstance::new(&data);
    assert_eq!(first.acquire().unwrap(), Role::Primary);
    assert!(token::path(&data).exists());
}

/// Launches at the same moment: the token file always ends up naming one of the primaries,
/// so every later Shade finds a live one. Exactly one primary is not promised yet: the
/// token file write is compare-then-rename, not a lock (see the crate README).
#[test]
fn racing_instances_leave_a_file_that_names_a_primary() {
    for _ in 0..4 {
        let dir = TempDir::new("control-race").unwrap();
        let barrier = Arc::new(Barrier::new(4));
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let path = dir.path().to_path_buf();
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    let mut instance = ControlInstance::new(path);
                    barrier.wait();
                    let role = instance.acquire().unwrap();
                    (role, instance)
                })
            })
            .collect();
        let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let owner = token::read(dir.path()).unwrap().0.unwrap();
        let primary_ports: Vec<u16> = results.iter().filter_map(|(_, i)| i.port()).collect();
        assert!(primary_ports.contains(&owner.port), "{primary_ports:?}");
        let mut late = ControlInstance::new(dir.path());
        assert_eq!(late.acquire().unwrap(), Role::Secondary);
    }
}
