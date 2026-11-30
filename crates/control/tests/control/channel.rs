//! The wire: request lines, envelope lines, and lines that must be refused.

use std::thread;
use std::time::{Duration, Instant};

use serde_json::json;
use shade_control::{Client, ControlInstance, MAX_LINE_BYTES, Server, TokenFile, token};
use shade_fs::testing::TempDir;
use shade_platform::{Instance, Role};

use super::{Primary, code, local, parse};

#[test]
fn a_request_gets_the_primarys_envelope() {
    let dir = TempDir::new("control-request").unwrap();
    let _primary = Primary::start(dir.path());
    let mut client = Client::connect(dir.path()).unwrap();
    let answer = client.request("app.about", &json!({})).unwrap();
    assert_eq!(parse(&answer), local("app.about", json!({})));
    // Failures come back as the primary's envelope too, suggestions and all.
    let answer = client.request("app.abuot", &json!({})).unwrap();
    assert_eq!(parse(&answer), local("app.abuot", json!({})));
    assert_eq!(code(&answer).as_deref(), Some("unknown_command"));
}

#[test]
fn a_ping_answers_with_the_primarys_pid() {
    let dir = TempDir::new("control-ping").unwrap();
    let _primary = Primary::start(dir.path());
    let mut client = Client::connect(dir.path()).unwrap();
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

    let mut client = Client::connect_to(&good).unwrap();
    let answer = client.request("app.about", &json!({})).unwrap();
    assert_eq!(code(&answer), None);
}

#[test]
fn an_oversized_line_is_refused_and_the_connection_keeps_serving() {
    let dir = TempDir::new("control-oversized").unwrap();
    let _primary = Primary::start(dir.path());
    let mut client = Client::connect(dir.path()).unwrap();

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

    let answer = client.request("app.about", &json!({})).unwrap();
    assert_eq!(code(&answer), None);
    let mut other = Client::connect(dir.path()).unwrap();
    assert_eq!(code(&other.request("app.about", &json!({})).unwrap()), None);
}

#[test]
fn non_json_lines_are_refused_and_the_connection_keeps_serving() {
    let dir = TempDir::new("control-non-json").unwrap();
    let _primary = Primary::start(dir.path());
    let mut client = Client::connect(dir.path()).unwrap();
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
    let answer = client.request("app.about", &json!({})).unwrap();
    assert_eq!(code(&answer), None);
}

#[test]
fn params_must_be_an_object() {
    let dir = TempDir::new("control-params").unwrap();
    let _primary = Primary::start(dir.path());
    let mut client = Client::connect(dir.path()).unwrap();
    let answer = client.request("app.about", &json!([1])).unwrap();
    assert_eq!(code(&answer).as_deref(), Some("bad_params"));
    let answer = client.request("app.about", &json!({})).unwrap();
    assert_eq!(code(&answer), None);
}

#[test]
fn connecting_without_a_token_file_is_not_found() {
    let dir = TempDir::new("control-no-file").unwrap();
    let err = Client::connect(dir.path()).unwrap_err();
    assert_eq!(err.code, shade_core::ErrorCode::NotFound);
}

#[test]
fn a_full_server_still_answers_pings_so_it_is_not_taken_for_stale() {
    let dir = TempDir::new("control-busy").unwrap();
    let _primary = Primary::start(dir.path());
    // Fill every slot with a connection that has finished one request and stays open.
    let mut held: Vec<Client> = (0..16)
        .map(|_| {
            let mut c = Client::connect(dir.path()).unwrap();
            assert_eq!(code(&c.request("app.about", &json!({})).unwrap()), None);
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
    let mut late = shade_control::ControlInstance::new(dir.path());
    assert_eq!(
        shade_platform::Instance::acquire(&mut late).unwrap(),
        shade_platform::Role::Secondary
    );

    // Held connections still work, and freeing one lets a new request in.
    assert_eq!(
        code(&held[0].request("app.about", &json!({})).unwrap()),
        None
    );
    held.clear();
    let mut ok = false;
    for _ in 0..200 {
        let mut c = Client::connect(dir.path()).unwrap();
        if code(&c.request("app.about", &json!({})).unwrap()).is_none() {
            ok = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(ok);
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
    let replier = thread::spawn(move || {
        thread::sleep(late);
        incoming.reply(json!({"ok": true, "result": {"late": true}}).to_string());
    });
    let started = Instant::now();
    drop(server);
    assert!(
        started.elapsed() >= late,
        "drop did not wait for the answer"
    );
    replier.join().unwrap();
    let answer = client.join().unwrap().unwrap();
    assert_eq!(parse(&answer)["result"]["late"], true, "{answer}");
}

#[test]
fn a_primary_that_stops_does_not_wait_on_requests_it_never_took() {
    let dir = TempDir::new("M2.19-fix-untaken").unwrap();
    let mut instance = ControlInstance::new(dir.path());
    assert_eq!(instance.acquire().unwrap(), Role::Primary);
    let data_dir = dir.path().to_owned();
    let client = thread::spawn(move || {
        Client::connect(&data_dir)
            .unwrap()
            .request("app.version", &json!({}))
    });
    // Let the request reach the queue, then stop without taking it.
    thread::sleep(Duration::from_millis(200));
    let started = Instant::now();
    drop(instance);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "drop waited on it"
    );
    let answer = client.join().unwrap().unwrap();
    assert_eq!(code(&answer).as_deref(), Some("io"), "{answer}");
}
