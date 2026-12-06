//! `anchan commands` prints what `app.commands` gives on a `Session`.

use serde_json::{Value, json};

use crate::support::{TestResult, anchan, expected_one};

#[test]
fn commands_matches_session_execute() -> TestResult {
    let out = anchan(&["commands"])?;
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    let got = out.json()?;
    assert_eq!(got, expected_one("app.commands", Value::Null)?);
    let list = got["result"]["commands"]
        .as_array()
        .ok_or("no command list")?;
    assert!(list.iter().any(|c| c["id"] == "app.about"));
    for command in list {
        assert_eq!(command["params"]["type"], "object", "{command}");
    }
    Ok(())
}

#[test]
fn commands_filter_matches_session_execute() -> TestResult {
    for args in [
        &["commands", "--filter", "ABOUT"][..],
        &["commands", "--filter=ABOUT"][..],
    ] {
        let out = anchan(args)?;
        assert_eq!(out.code, Some(0), "{}", out.stderr);
        let got = out.json()?;
        assert_eq!(
            got,
            expected_one("app.commands", json!({"filter": "ABOUT"}))?
        );
        assert_eq!(got["result"]["commands"][0]["id"], "app.about");
        assert_eq!(got["result"]["commands"].as_array().map(Vec::len), Some(1));
    }
    Ok(())
}

#[test]
fn commands_usage_errors() -> TestResult {
    for args in [&["commands", "--filter"][..], &["commands", "extra"][..]] {
        let out = anchan(args)?;
        assert_eq!(out.code, Some(2), "{args:?}");
        assert!(out.stdout.is_empty());
    }
    Ok(())
}
