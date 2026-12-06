//! The shared error type and its codes (docs/architecture.md §3).
//!
//! Every crate reports failures that reach a surface as an [`Error`]: a stable machine-readable
//! [`ErrorCode`] plus a human-readable message. Surfaces print the message and branch on the
//! code. [`ValueError`] is the smaller error the value types in this crate return; it converts
//! into an [`Error`] with the `bad_params` code.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Result alias for the shared [`Error`].
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Stable error codes. They serialize as the snake_case names in docs/architecture.md §3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// No such command id.
    UnknownCommand,
    /// Params fail schema validation or hold an invalid value.
    BadParams,
    /// The command's `enabled` check failed.
    Disabled,
    /// A `Destructive` command was called without `"confirm": true`.
    NeedsConfirm,
    /// The thing named does not exist.
    NotFound,
    /// The user dismissed a portal dialog or the loupe.
    Cancelled,
    /// A portal or the OS refused.
    PermissionDenied,
    /// Not available on this platform or compositor.
    Unsupported,
    /// The target cannot be changed.
    ReadOnly,
    /// A file or stream operation failed.
    Io,
    /// A bug in Anchan.
    Internal,
}

impl ErrorCode {
    /// Every code, in the order of docs/architecture.md §3.
    pub const ALL: [ErrorCode; 11] = [
        ErrorCode::UnknownCommand,
        ErrorCode::BadParams,
        ErrorCode::Disabled,
        ErrorCode::NeedsConfirm,
        ErrorCode::NotFound,
        ErrorCode::Cancelled,
        ErrorCode::PermissionDenied,
        ErrorCode::Unsupported,
        ErrorCode::ReadOnly,
        ErrorCode::Io,
        ErrorCode::Internal,
    ];

    /// The wire name, for example `"bad_params"`.
    pub const fn as_str(self) -> &'static str {
        match self {
            ErrorCode::UnknownCommand => "unknown_command",
            ErrorCode::BadParams => "bad_params",
            ErrorCode::Disabled => "disabled",
            ErrorCode::NeedsConfirm => "needs_confirm",
            ErrorCode::NotFound => "not_found",
            ErrorCode::Cancelled => "cancelled",
            ErrorCode::PermissionDenied => "permission_denied",
            ErrorCode::Unsupported => "unsupported",
            ErrorCode::ReadOnly => "read_only",
            ErrorCode::Io => "io",
            ErrorCode::Internal => "internal",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The error every surface sees: a code plus a message.
///
/// Serializes as `{"code": "bad_params", "message": "..."}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Error {
    /// What kind of failure this is.
    pub code: ErrorCode,
    /// Human-readable detail, in English.
    pub message: String,
}

impl Error {
    /// An error with the given code and message.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Error {
            code,
            message: message.into(),
        }
    }

    /// A `bad_params` error.
    pub fn bad_params(message: impl Into<String>) -> Self {
        Error::new(ErrorCode::BadParams, message)
    }

    /// A `not_found` error.
    pub fn not_found(message: impl Into<String>) -> Self {
        Error::new(ErrorCode::NotFound, message)
    }

    /// An `internal` error.
    pub fn internal(message: impl Into<String>) -> Self {
        Error::new(ErrorCode::Internal, message)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}

/// Why a value was rejected by a checked constructor in this crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueError {
    /// The value was NaN or infinite where a finite number is needed.
    NotFinite,
    /// The value was negative where it must be zero or more.
    Negative,
    /// The value was finite but outside the range the target type can hold.
    OutOfRange,
}

impl fmt::Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ValueError::NotFinite => "value is not a finite number",
            ValueError::Negative => "value is negative",
            ValueError::OutOfRange => "value is out of range",
        })
    }
}

impl std::error::Error for ValueError {}

impl From<ValueError> for Error {
    fn from(err: ValueError) -> Self {
        Error::bad_params(err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_serialize_as_their_wire_names() {
        for code in ErrorCode::ALL {
            let json = serde_json::to_string(&code).unwrap();
            assert_eq!(json, format!("\"{}\"", code.as_str()));
            let back: ErrorCode = serde_json::from_str(&json).unwrap();
            assert_eq!(back, code);
        }
    }

    #[test]
    fn codes_match_the_architecture_table() {
        let doc = include_str!("../../../docs/architecture.md");
        for code in ErrorCode::ALL {
            assert!(doc.contains(&format!("| `{}` |", code.as_str())), "{code}");
        }
    }

    #[test]
    fn error_round_trips_and_displays() {
        let err = Error::bad_params("x is NaN");
        let json = serde_json::to_value(&err).unwrap();
        assert_eq!(json["code"], "bad_params");
        assert_eq!(json["message"], "x is NaN");
        let back: Error = serde_json::from_value(json).unwrap();
        assert_eq!(back, err);
        assert_eq!(err.to_string(), "bad_params: x is NaN");
    }

    #[test]
    fn unknown_codes_and_fields_are_rejected() {
        assert!(serde_json::from_str::<ErrorCode>("\"nope\"").is_err());
        let extra = r#"{"code":"io","message":"m","extra":1}"#;
        assert!(serde_json::from_str::<Error>(extra).is_err());
    }

    #[test]
    fn value_errors_become_bad_params() {
        let err: Error = ValueError::NotFinite.into();
        assert_eq!(err.code, ErrorCode::BadParams);
    }

    #[test]
    fn error_schema_lists_the_codes() {
        let schema = serde_json::to_string(&schemars::schema_for!(Error)).unwrap();
        for code in ErrorCode::ALL {
            assert!(schema.contains(code.as_str()), "{code}");
        }
    }
}
