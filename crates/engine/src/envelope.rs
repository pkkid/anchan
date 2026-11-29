//! The JSON envelope every surface prints for one command.
//!
//! Success: `{"ok": true, "result": <value>}`.
//! Failure: `{"ok": false, "error": {"code": "...", "message": "...", "suggestions": [...]}}`,
//! where `suggestions` (nearest ids) appears only for `unknown_command`.
//!
//! The CLI's `shade run` prints exactly this, and MCP returns it as the tool result, so one
//! command gives the same answer on every surface.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shade_core::{Error, ErrorCode};

/// The outcome of one command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "RawEnvelope", into = "RawEnvelope")]
pub enum Envelope {
    /// The command ran and returned this value.
    Ok(Value),
    /// The command failed.
    Err(Failure),
}

/// Why a command failed: the shared error plus nearest ids for `unknown_command`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Failure {
    /// What kind of failure this is.
    pub code: ErrorCode,
    /// Human-readable detail, in English.
    pub message: String,
    /// Registered ids near the unknown one, nearest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suggestions: Vec<String>,
}

impl Envelope {
    /// A success envelope.
    pub fn ok(result: Value) -> Envelope {
        Envelope::Ok(result)
    }

    /// A failure envelope.
    pub fn err(error: Error, suggestions: Vec<String>) -> Envelope {
        Envelope::Err(Failure {
            code: error.code,
            message: error.message,
            suggestions,
        })
    }

    /// Whether the command succeeded.
    pub fn is_ok(&self) -> bool {
        matches!(self, Envelope::Ok(_))
    }

    /// Back to a `Result`, dropping suggestions.
    pub fn into_result(self) -> Result<Value, Error> {
        match self {
            Envelope::Ok(v) => Ok(v),
            Envelope::Err(f) => Err(Error::new(f.code, f.message)),
        }
    }
}

/// The wire shape. Kept private so an envelope with both or neither of `result` and `error`
/// cannot be built.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RawEnvelope {
    ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<Failure>,
}

impl From<Envelope> for RawEnvelope {
    fn from(env: Envelope) -> Self {
        match env {
            Envelope::Ok(v) => RawEnvelope {
                ok: true,
                result: Some(v),
                error: None,
            },
            Envelope::Err(f) => RawEnvelope {
                ok: false,
                result: None,
                error: Some(f),
            },
        }
    }
}

impl TryFrom<RawEnvelope> for Envelope {
    type Error = String;

    fn try_from(raw: RawEnvelope) -> Result<Self, String> {
        match (raw.ok, raw.result, raw.error) {
            // `"result": null` deserializes as None; it is still a valid success.
            (true, result, None) => Ok(Envelope::Ok(result.unwrap_or(Value::Null))),
            (false, None, Some(f)) => Ok(Envelope::Err(f)),
            _ => Err("envelope needs `ok: true` with `result`, or `ok: false` with `error`".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ok_round_trips() {
        let env = Envelope::ok(json!({"a": 1}));
        let wire = serde_json::to_value(&env).unwrap();
        assert_eq!(wire, json!({"ok": true, "result": {"a": 1}}));
        assert_eq!(serde_json::from_value::<Envelope>(wire).unwrap(), env);
        assert!(env.is_ok());
        assert_eq!(env.into_result().unwrap(), json!({"a": 1}));
    }

    #[test]
    fn null_result_round_trips() {
        let env = Envelope::ok(Value::Null);
        let wire = serde_json::to_string(&env).unwrap();
        assert_eq!(serde_json::from_str::<Envelope>(&wire).unwrap(), env);
    }

    #[test]
    fn err_round_trips() {
        let env = Envelope::err(Error::bad_params("nope"), vec![]);
        let wire = serde_json::to_value(&env).unwrap();
        assert_eq!(
            wire,
            json!({"ok": false, "error": {"code": "bad_params", "message": "nope"}})
        );
        assert_eq!(
            serde_json::from_value::<Envelope>(wire).unwrap(),
            env.clone()
        );
        assert!(!env.is_ok());
        assert_eq!(env.into_result().unwrap_err().code, ErrorCode::BadParams);
    }

    #[test]
    fn malformed_envelopes_are_rejected() {
        for bad in [
            json!({"ok": true, "error": {"code": "io", "message": "m"}}),
            json!({"ok": false}),
            json!({"ok": false, "result": 1, "error": {"code": "io", "message": "m"}}),
            json!({"ok": true, "result": 1, "extra": 2}),
        ] {
            assert!(
                serde_json::from_value::<Envelope>(bad.clone()).is_err(),
                "{bad}"
            );
        }
    }
}
