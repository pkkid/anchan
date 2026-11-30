//! The JSON envelope every surface prints for one command.
//!
//! Success: `{"ok": true, "result": <value>}`.
//! Failure: `{"ok": false, "error": {"code": "...", "message": "...", "suggestions": [...]}}`,
//! where `suggestions` (nearest ids) appears only for `unknown_command`.
//!
//! The CLI's `shade run` prints exactly this, and MCP returns it as the tool result, so one
//! command gives the same answer on every surface. It is output only: surfaces compare
//! envelopes as JSON values and never decode one back.

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;
use shade_core::{Error, ErrorCode};

/// The outcome of one command.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(into = "RawEnvelope")]
pub enum Envelope {
    /// The command ran and returned this value.
    Ok(Value),
    /// The command failed.
    Err(Failure),
}

/// Why a command failed: the shared error plus nearest ids for `unknown_command`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Failure {
    /// What kind of failure this is.
    pub code: ErrorCode,
    /// Human-readable detail, in English.
    pub message: String,
    /// Registered ids near the unknown one, nearest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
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
#[derive(Serialize, JsonSchema)]
struct RawEnvelope {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn envelopes_serialize_to_the_wire_format() {
        let table = [
            (
                Envelope::ok(json!({"a": 1})),
                json!({"ok": true, "result": {"a": 1}}),
            ),
            // A null result keeps its key.
            (
                Envelope::ok(Value::Null),
                json!({"ok": true, "result": null}),
            ),
            (
                Envelope::err(Error::bad_params("nope"), vec![]),
                json!({"ok": false, "error": {"code": "bad_params", "message": "nope"}}),
            ),
        ];
        for (env, wire) in table {
            assert_eq!(serde_json::to_value(&env).unwrap(), wire);
        }
        let ok = Envelope::ok(json!({"a": 1}));
        assert!(ok.is_ok());
        assert_eq!(ok.into_result().unwrap(), json!({"a": 1}));
        let err = Envelope::err(Error::bad_params("nope"), vec![]);
        assert!(!err.is_ok());
        assert_eq!(err.into_result().unwrap_err().code, ErrorCode::BadParams);
    }
}
