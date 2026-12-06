//! The wire: request lines, envelope lines, and lines that must be refused.

use std::thread;
use std::time::{Duration, Instant};

use anchan_control::{Client, ControlInstance, MAX_LINE_BYTES, Server, TokenFile, token};
use anchan_core::ErrorCode;
use anchan_fs::testing::TempDir;
use anchan_platform::{Instance, Role};
use serde_json::json;

use super::{Primary, code, local, parse};

/// A primary in a fresh data dir and one client connected to it. Keep all three alive.
#[cfg(test)]
fn served(name: &str) -> (TempDir, Primary, Client) {
    let dir = TempDir::new(name).unwrap();
    let primary = Primary::start(dir.path());
    let client = Client::connect(dir.path()).unwrap();
    (dir, primary, client)
}

/// Whether `app.about` still succeeds on `client`.
#[cfg(test)]
fn about_ok(client: &mut Client) -> bool {
    code(&client.request("app.about", &json!({})).unwrap()).is_none()
}

#[test]
fn a_request_gets_the_primarys_envelope() {
    let (_dir, _primary, mut client) = served("control-request");
    let answer = client.request("app.about", &json!({})).unwrap();
    assert_eq!(parse(&answer), local("app.about", json!({})));
    // Failures come back as the primary's envelope too, suggestions and all.
    let answer = client.request("app.abuot", &json!({})).unwrap();
    assert_eq!(parse(&answer), local("app.abuot", json!({})));
    assert_eq!(code(&answer).as_deref(), Some("unknown_command"));
}

#[test]
fn a_ping_answers_with_the_primarys_pid() {
    let (_dir, _primary, mut client) = served("control-ping");
    assert_eq!(client.ping().unwrap(), std::process::id());
}

#[test]
fn the_token_file_names_the_port_and_a_long_token() {
    let dir = TempDir::new("control-token-file").unwrap();
    let primary = Primary::start(dir.path());
    let (file, _) = token::read(dir.path()).unwrap();
    let file = file.unwrap();
    assert_eq!(file.port, primary.port);
    assert_eq!(file.token.len(), 64);
    assert_eq!(file.pid, std::process::id());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = std::fs::metadata(token::path(dir.path())).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn a_wrong_token_is_refused_and_the_server_keeps_serving() {
    let dir = TempDir::new("control-wrong-token").unwrap();
    let _primary = Primary::start(dir.path());
    let mut file = token::read(dir.path()).unwrap().0.unwrap();
    let good = file.clone();

    file.token = "0".repeat(64);
    let mut bad = Client::connect_to(&file).unwrap();
    let answer = bad.request("app.about", &json!({})).unwrap();
    assert_eq!(code(&answer).as_deref(), Some("permission_denied"));
    // The server hangs up on a bad token.
    assert!(bad.request("app.about", &json!({})).is_err());

    // No token at all is refused the same way.
    let mut none = Client::connect_to(&good).unwrap();
    let answer = none.send_line(br#"{"id": "app.about"}"#).unwrap();
    assert_eq!(code(&answer).as_deref(), Some("permission_denied"));

    assert!(about_ok(&mut Client::connect_to(&good).unwrap()));
}

#[test]
fn an_oversized_line_is_refused_and_the_connection_keeps_serving() {
    let (dir, _primary, mut client) = served("control-oversized");

    // 17 MiB: over the 16 MiB cap.
    let line = vec![b'a'; 17 * 1024 * 1024];
    assert!(line.len() > MAX_LINE_BYTES);
    let answer = client.send_line(&line).unwrap();
    assert_eq!(code(&answer).as_deref(), Some("bad_params"));
    assert!(
        parse(&answer)["error"]["message"]
            .as_str()
            .unwrap()
            .contains("longer than")
    );

    assert!(about_ok(&mut client));
    assert!(about_ok(&mut Client::connect(dir.path()).unwrap()));
}

#[test]
fn non_json_lines_are_refused_and_the_connection_keeps_serving() {
    let (_dir, _primary, mut client) = served("control-non-json");
    let bad: [&[u8]; 9] = [
        b"",
        b"   ",
        b"\r",
        b"hello",
        b"{",
        b"[1, 2]",
        b"\xff\xfe",
        br#"{"token": "x", "id": "app.about", "extra": 1}"#,
        br#"{"token": 7}"#,
    ];
    for line in bad {
        let answer = client.send_line(line).unwrap();
        assert_eq!(
            code(&answer).as_deref(),
            Some("bad_params"),
            "{}",
            String::from_utf8_lossy(line)
        );
    }
    assert!(about_ok(&mut client));
}

#[test]
fn params_must_be_an_object() {
    let (_dir, _primary, mut client) = served("control-params");
    let answer = client.request("app.about", &json!([1])).unwrap();
    assert_eq!(code(&answer).as_deref(), Some("bad_params"));
    assert!(about_ok(&mut client));
}

#[test]
fn connecting_without_a_token_file_is_not_found() {
    let dir = TempDir::new("control-no-file").unwrap();
    let err = Client::connect(dir.path()).unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[test]
fn a_full_server_still_answers_pings_so_it_is_not_taken_for_stale() {
    let dir = TempDir::new("control-busy").unwrap();
    let _primary = Primary::start(dir.path());
    // Fill every slot with a connection that has finished one request and stays open.
    let mut held: Vec<Client> = (0..16)
        .map(|_| {
            let mut c = Client::connect(dir.path()).unwrap();
            assert!(about_ok(&mut c));
            c
        })
        .collect();

    let mut extra = Client::connect(dir.path()).unwrap();
    assert_eq!(extra.ping().unwrap(), std::process::id());
    let mut extra = Client::connect(dir.path()).unwrap();
    assert_eq!(
        code(&extra.request("app.about", &json!({})).unwrap()).as_deref(),
        Some("io")
    );
    let mut late = ControlInstance::new(dir.path());
    assert_eq!(late.acquire().unwrap(), Role::Secondary);

    // Held connections still work, and freeing one lets a new request in.
    assert!(about_ok(&mut held[0]));
    held.clear();
    let freed = (0..200).any(|_| {
        let ok = about_ok(&mut Client::connect(dir.path()).unwrap());
        if !ok {
            thread::sleep(Duration::from_millis(10));
        }
        ok
    });
    assert!(freed);
}

#[test]
fn dropping_the_server_waits_for_an_answer_already_in_flight() {
    // A headless primary answers `pick.loupe.commit`, sees the loupe closed and exits at once.
    // Its answer must reach the socket before the server is gone (issue #171).
    let (server, requests) = Server::bind(token::generate().unwrap()).unwrap();
    let file = TokenFile {
        port: server.port(),
        token: server.token().to_owned(),
        pid: std::process::id(),
    };
    let client = thread::spawn(move || {
        Client::connect_to(&file)
            .unwrap()
            .request("app.version", &json!({}))
    });
    let incoming = requests.recv_timeout(Duration::from_secs(10)).unwrap();
    // The primary hands the answer back, but the connection thread is slow to write it.
    let late = Duration::from_millis(300);
    let started = Instant::now();
    let replier = thread::spawn(move || {
        thread::sleep(late);
        incoming.reply(json!({"ok": true, "result": {"late": true}}).to_string());
    });
    drop(server);
    assert!(
        started.elapsed() >= late,
        "drop did not wait for the answer"
    );
    replier.join().unwrap();
    let answer = client.join().unwrap().unwrap();
    assert_eq!(parse(&answer)["result"]["late"], true, "{answer}");
}
