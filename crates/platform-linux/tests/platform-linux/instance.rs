//! `DbusInstance` over a peer-to-peer zbus link on a Unix socket pair: no bus daemon, no
//! well-known name. Taking the name on a real session bus is a manual check.
// The link and call helpers are test code too.
#![allow(clippy::unwrap_used)]

use std::os::unix::net::UnixStream;
use std::thread;
use std::time::Duration;

use anchan_core::{Error, ErrorCode};
use anchan_platform::{Instance, InstanceRequest, Role};
use anchan_platform_linux::DbusInstance;
use anchan_platform_linux::instance::{
    INTERFACE, MAX_ID_BYTES, MAX_IN_FLIGHT, MAX_PARAMS_BYTES, OBJECT_PATH, checked, error_envelope,
};
use anchan_platform_linux::portal::block_on;
use serde_json::{Value, json};

const WAIT: Duration = Duration::from_secs(10);

/// A fresh peer-to-peer link on a socket pair: the serving primary, and a secondary with a
/// clone of its connection for raw calls.
fn pair() -> (DbusInstance, DbusInstance, zbus::Connection) {
    let (a, b) = UnixStream::pair().unwrap();
    let server = thread::spawn(move || {
        let builder = zbus::connection::Builder::async_io_unix_stream(a)
            .server(zbus::Guid::generate())
            .unwrap()
            .p2p();
        DbusInstance::peer_primary(builder).unwrap()
    });
    let client = block_on(
        zbus::connection::Builder::async_io_unix_stream(b)
            .p2p()
            .build(),
    )
    .unwrap();
    let primary = server.join().unwrap();
    (
        primary,
        DbusInstance::peer_secondary(client.clone()),
        client,
    )
}

/// Calls `Run` directly, skipping the secondary's own checks.
fn raw_run(conn: &zbus::Connection, id: &str, params: &str) -> Value {
    let reply = block_on(conn.call_method(
        None::<&str>,
        OBJECT_PATH,
        Some(INTERFACE),
        "Run",
        &(id, params),
    ))
    .unwrap();
    let text: String = reply.body().deserialize().unwrap();
    serde_json::from_str(&text).unwrap()
}

/// Answers the next `n` requests on a thread, each with an envelope echoing its id and params.
fn echo(mut primary: DbusInstance, n: usize) -> thread::JoinHandle<DbusInstance> {
    thread::spawn(move || {
        for _ in 0..n {
            let incoming = primary.next_request(WAIT).unwrap();
            let params: Value = serde_json::from_str(&incoming.request.params).unwrap();
            let envelope = json!({
                "ok": true,
                "result": { "id": incoming.request.id, "params": params },
            });
            incoming.reply(envelope.to_string());
        }
        primary
    })
}

fn request(id: &str, params: &str) -> InstanceRequest {
    InstanceRequest {
        id: id.into(),
        params: params.into(),
    }
}

#[test]
fn a_forwarded_command_gets_the_primarys_envelope() {
    let (primary, mut secondary, _) = pair();
    assert_eq!(primary.role(), Some(Role::Primary));
    assert_eq!(secondary.acquire().unwrap(), Role::Secondary);
    let server = echo(primary, 1);

    let answer = secondary
        .forward(request("pick.start", r#"{ "copy": true }"#))
        .unwrap();
    let answer: Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(
        answer,
        json!({ "ok": true, "result": { "id": "pick.start", "params": { "copy": true } } })
    );
    server.join().unwrap();
}

#[test]
fn malformed_calls_get_bad_params_and_the_primary_keeps_serving() {
    let (primary, _, client) = pair();
    let server = echo(primary, 1);

    let long_id = "x".repeat(MAX_ID_BYTES + 1);
    let huge = format!("{{\"text\": \"{}\"}}", "a".repeat(MAX_PARAMS_BYTES));
    let deep = format!("{}{}", "[".repeat(10_000), "]".repeat(10_000));
    for (id, params) in [
        ("pick.start", "not json"),
        ("pick.start", ""),
        ("pick.start", "[1, 2]"),
        ("pick.start", "\"text\""),
        ("pick.start", "null"),
        ("pick.start", huge.as_str()),
        ("pick.start", deep.as_str()),
        ("", "{}"),
        (long_id.as_str(), "{}"),
    ] {
        let answer = raw_run(&client, id, params);
        assert_eq!(answer["ok"], false, "{id:.20} {params:.20}");
        assert_eq!(
            answer["error"]["code"], "bad_params",
            "{id:.20} {params:.20}"
        );
    }

    // Wrong D-Bus argument types are refused by zbus itself, before Anchan sees them.
    for body in [
        block_on(client.call_method(None::<&str>, OBJECT_PATH, Some(INTERFACE), "Run", &(7u32,))),
        block_on(client.call_method(None::<&str>, OBJECT_PATH, Some(INTERFACE), "Run", &())),
        block_on(client.call_method(
            None::<&str>,
            OBJECT_PATH,
            Some(INTERFACE),
            "Run",
            &("a", "{}", "extra"),
        )),
    ] {
        assert!(body.is_err());
    }
    // So is an unknown method.
    assert!(
        block_on(client.call_method(None::<&str>, OBJECT_PATH, Some(INTERFACE), "Quit", &()))
            .is_err()
    );

    // None of that reached the session, and the next good call is served.
    assert_eq!(
        raw_run(&client, "pick.start", "{}"),
        json!({ "ok": true, "result": { "id": "pick.start", "params": {} } })
    );
    let mut primary = server.join().unwrap();
    assert!(primary.take_requests().is_empty());
}

#[test]
fn the_secondary_refuses_bad_params_without_a_round_trip() {
    let (mut primary, mut secondary, _) = pair();
    for params in ["{", "[]", "42"] {
        let err = secondary
            .forward(request("pick.start", params))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams, "{params}");
    }
    let err = secondary.forward(request("", "{}")).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadParams);
    assert!(primary.take_requests().is_empty());
}

#[test]
fn a_request_dropped_unanswered_is_an_io_envelope() {
    let (mut primary, mut secondary, _) = pair();
    let server = thread::spawn(move || {
        drop(primary.next_request(WAIT).unwrap());
        primary
    });
    let answer = secondary.forward(request("pick.start", "{}")).unwrap();
    let answer: Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(answer["ok"], false);
    assert_eq!(answer["error"]["code"], "io");
    drop(server.join().unwrap());
}

#[test]
fn more_waiting_calls_than_the_limit_are_turned_away() {
    let (mut primary, _, client) = pair();
    let callers: Vec<_> = (0..MAX_IN_FLIGHT)
        .map(|i| {
            let conn = client.clone();
            thread::spawn(move || raw_run(&conn, &format!("held.{i}"), "{}"))
        })
        .collect();
    let held: Vec<_> = (0..MAX_IN_FLIGHT)
        .map(|_| primary.next_request(WAIT).unwrap())
        .collect();

    let refused = raw_run(&client, "one.more", "{}");
    assert_eq!(refused["error"]["code"], "io");

    for incoming in held {
        incoming.reply(json!({ "ok": true, "result": null }).to_string());
    }
    for caller in callers {
        assert_eq!(caller.join().unwrap()["ok"], true);
    }
    // Places are given back: a new call is served again.
    let server = echo(primary, 1);
    assert_eq!(raw_run(&client, "after", "{}")["ok"], true);
    server.join().unwrap();
}

#[test]
fn forwarding_to_a_primary_that_went_away_is_io() {
    let (primary, mut secondary, _) = pair();
    drop(primary);
    let err = secondary.forward(request("pick.start", "{}")).unwrap_err();
    assert_eq!(err.code, ErrorCode::Io);
}

#[test]
fn only_a_secondary_forwards() {
    let (mut primary, _, _) = pair();
    assert_eq!(primary.acquire().unwrap(), Role::Primary);
    let err = primary.forward(request("pick.start", "{}")).unwrap_err();
    assert_eq!(err.code, ErrorCode::Internal);
    assert!(primary.next_request(Duration::from_millis(10)).is_none());
}

#[test]
fn checked_compacts_params_and_error_envelopes_match_the_engine() {
    let ok = checked(request("a.b", "{ \"x\" : 1 }")).unwrap();
    assert_eq!(ok.params, r#"{"x":1}"#);

    let text = error_envelope(Error::bad_params("nope"));
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        v,
        json!({ "ok": false, "error": { "code": "bad_params", "message": "nope" } })
    );
}

#[test]
fn a_call_the_moment_a_link_opens_is_served() {
    // An object added to a connection after it is built can miss the first call; served on
    // the builder it cannot. Many fresh links make that race show if it comes back.
    for _ in 0..200 {
        let (primary, mut secondary, _) = pair();
        let server = echo(primary, 1);
        assert!(secondary.forward(request("pick.start", "{}")).is_ok());
        server.join().unwrap();
    }
}
