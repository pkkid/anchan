//! Single instance across processes: one primary at a time, and a dead one is replaced.

use serde_json::json;

use crate::support::{Home, TestResult};

#[test]
fn a_second_primary_never_starts_while_one_runs() -> TestResult {
    let home = Home::new("M2.19-second")?;
    let screen = home.screen(&[[1, 2, 3]])?;
    let primary = home.spawn(&["serve", "--screen", &screen])?;
    let pid = primary.first["result"]["pid"].clone();

    let second = home.run(&["serve", "--screen", &screen])?;
    assert_eq!(second.code, Some(2), "{}", second.stdout);
    assert!(second.stdout.is_empty());
    assert!(
        second.stderr.contains("already running"),
        "{}",
        second.stderr
    );

    // `pick --screen` forwards instead of starting its own headless primary.
    let pick = home.run(&["pick", "--screen", &screen])?;
    assert_eq!(pick.code, Some(0), "{}", pick.stderr);
    assert_eq!(pick.json()?["result"]["width"], 1);
    // The loupe it opened lives in the first primary, which still answers the token file.
    let state = home.request("pick.loupe.cancel", json!({}))?;
    assert_eq!(state["ok"], true, "{state}");
    let token: serde_json::Value = serde_json::from_slice(&std::fs::read(
        home.data_dir().join(anchan_control::token::TOKEN_FILE),
    )?)?;
    assert_eq!(token["pid"], pid);
    Ok(())
}

#[test]
fn a_launch_after_the_primary_died_starts_a_new_primary() -> TestResult {
    let home = Home::new("M2.19-dead")?;
    let screen = home.screen(&[[9, 9, 9], [200, 100, 50]])?;
    let mut first = home.spawn(&["serve", "--screen", &screen])?;
    // A crash: the token file stays behind, naming a port nobody answers.
    first.kill()?;
    assert!(
        home.data_dir()
            .join(anchan_control::token::TOKEN_FILE)
            .exists()
    );

    let mut primary = home.spawn(&["pick", "--screen", &screen])?;
    assert_eq!(primary.first["ok"], true, "{}", primary.first);
    assert!(primary.running()?);
    let committed = home.request("pick.loupe.commit", json!({"x": 1, "y": 0}))?;
    assert_eq!(committed["ok"], true, "{committed}");
    assert_eq!(primary.wait()?, Some(0));

    // And `serve` replaces a stale file the same way.
    let mut serve = home.spawn(&["serve", "--screen", &screen])?;
    assert_eq!(serve.first["result"]["serving"], true);
    serve.kill()?;
    let again = home.spawn(&["serve"])?;
    assert_eq!(again.first["result"]["serving"], true);
    Ok(())
}

#[test]
fn an_unknown_instance_transport_is_a_usage_error() -> TestResult {
    let home = Home::new("M2.19-env")?;
    let out = home
        .command(&["pick"])
        .env("ANCHAN_INSTANCE", "carrier-pigeon")
        .output()?;
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8(out.stderr)?.contains("ANCHAN_INSTANCE"));
    Ok(())
}
