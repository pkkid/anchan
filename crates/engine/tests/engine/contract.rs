//! Contract tests over the whole built-in registry (docs/architecture.md §10).

use serde_json::{Value, json};
use shade_core::ErrorCode;
use shade_engine::{Effect, Session};

#[cfg(test)]
fn session() -> Session {
    Session::new().unwrap()
}

fn ids() -> Vec<&'static str> {
    session().registry().iter().map(|s| s.id).collect()
}

#[test]
fn builtin_registry_builds_with_unique_valid_ids() {
    // `Registry::builtin` rejects malformed and duplicate ids.
    let s = session();
    assert!(s.registry().len() >= 3);
    for id in ["app.quit", "app.about", "app.commands"] {
        assert!(s.registry().get(id).is_some(), "{id}");
    }
}

#[test]
fn every_params_schema_is_a_closed_object() {
    for spec in session().registry().iter() {
        let schema = serde_json::to_value((spec.params.schema)()).unwrap();
        assert_eq!(schema["type"], "object", "{}", spec.id);
        assert_eq!(
            schema["additionalProperties"], false,
            "{}: deny_unknown_fields",
            spec.id
        );
        if spec.effect == Effect::Destructive {
            assert!(
                schema["properties"].get("confirm").is_some(),
                "{}: confirm",
                spec.id
            );
        }
    }
}

#[test]
fn every_command_rejects_unknown_fields() {
    for id in ids() {
        let err = session()
            .execute(id, json!({"__hostile__": 1}))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams, "{id}: {err}");
    }
}

#[test]
fn every_destructive_command_needs_confirm() {
    let s = session();
    for spec in s
        .registry()
        .iter()
        .filter(|s| s.effect == Effect::Destructive)
    {
        let err = session().execute(spec.id, json!({})).unwrap_err();
        assert!(
            matches!(err.code, ErrorCode::NeedsConfirm | ErrorCode::BadParams),
            "{}: {err}",
            spec.id
        );
    }
}

fn hostile() -> Vec<Value> {
    let mut deep = json!(0);
    for _ in 0..64 {
        deep = json!({ "a": [deep] });
    }
    vec![
        Value::Null,
        json!(true),
        json!(-1),
        json!(1e308),
        json!("x".repeat(10_000)),
        json!([1, 2, 3]),
        json!({}),
        json!({ "filter": null }),
        json!({ "filter": "\u{0}\u{FFFF}" }),
        json!({ "filter": ["x"] }),
        json!({ "confirm": true }),
        deep,
    ]
}

#[test]
fn every_command_handles_hostile_params_gracefully() {
    for id in ids() {
        for params in hostile() {
            let mut s = session();
            let env = serde_json::to_value(s.execute_envelope(id, params.clone())).unwrap();
            // Never a panic or an internal error; the envelope is always well formed.
            assert_ne!(env["error"]["code"], "internal", "{id} with {params}");
            assert!(env["ok"].is_boolean(), "{id}: {env}");
        }
    }
}

#[test]
fn unknown_command_envelope_suggests_nearest() {
    let env = serde_json::to_value(session().execute_envelope("app.abot", json!({}))).unwrap();
    assert_eq!(env["ok"], false);
    assert_eq!(env["error"]["code"], "unknown_command");
    assert_eq!(env["error"]["suggestions"][0], "app.about");
}
