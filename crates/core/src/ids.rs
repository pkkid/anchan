//! Typed ids, so an annotation id cannot be passed where a palette id is expected.
//!
//! Each id wraps a `u64` and serializes as a plain JSON number. Ids are capped at
//! [`MAX_ID`] (2^53 - 1) so every id survives a round trip through JavaScript and other JSON
//! clients that read numbers as f64. The owner of a collection (the document, the palette
//! store) hands out ids with [`AnnotationId::next`] and friends; this crate does not allocate.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

use crate::error::ValueError;

/// Largest id value: 2^53 - 1, the largest integer an f64 holds exactly.
pub const MAX_ID: u64 = (1 << 53) - 1;

macro_rules! typed_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(try_from = "u64", into = "u64")]
        pub struct $name(u64);

        impl JsonSchema for $name {
            fn schema_name() -> Cow<'static, str> {
                Cow::Borrowed(stringify!($name))
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({ "type": "integer", "minimum": 0, "maximum": MAX_ID })
            }
        }

        impl $name {
            /// The first id.
            pub const FIRST: $name = $name(1);

            /// An id, if `v` is at most [`MAX_ID`].
            pub fn new(v: u64) -> Result<Self, ValueError> {
                if v > MAX_ID { Err(ValueError::OutOfRange) } else { Ok($name(v)) }
            }

            /// The raw value.
            pub fn get(self) -> u64 {
                self.0
            }

            /// The id after this one, or `None` once [`MAX_ID`] is reached.
            pub fn next(self) -> Option<Self> {
                self.0.checked_add(1).and_then(|v| $name::new(v).ok())
            }
        }

        impl TryFrom<u64> for $name {
            type Error = ValueError;
            fn try_from(v: u64) -> Result<Self, ValueError> {
                $name::new(v)
            }
        }

        impl From<$name> for u64 {
            fn from(id: $name) -> u64 {
                id.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

typed_id! {
    /// An annotation in a Snap document, unique within that document.
    AnnotationId
}

typed_id! {
    /// A palette in the palette library.
    PaletteId
}

typed_id! {
    /// A color entry in a palette, unique within that palette.
    ColorEntryId
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_above_the_safe_integer_limit_are_rejected() {
        assert!(AnnotationId::new(MAX_ID).is_ok());
        assert_eq!(AnnotationId::new(MAX_ID + 1), Err(ValueError::OutOfRange));
        assert_eq!(PaletteId::new(u64::MAX), Err(ValueError::OutOfRange));
        assert_eq!(MAX_ID as f64 as u64, MAX_ID);
    }

    #[test]
    fn next_stops_at_the_limit() {
        assert_eq!(ColorEntryId::FIRST.next().map(ColorEntryId::get), Some(2));
        let last = ColorEntryId::new(MAX_ID).unwrap();
        assert_eq!(last.next(), None);
    }

    #[test]
    fn serde_is_a_plain_number_and_validates() {
        let id = AnnotationId::new(42).unwrap();
        assert_eq!(serde_json::to_string(&id).unwrap(), "42");
        assert_eq!(serde_json::from_str::<AnnotationId>("42").unwrap(), id);
        for bad in [
            "-1",
            "1.5",
            "\"7\"",
            "18446744073709551615",
            "9007199254740992",
        ] {
            assert!(serde_json::from_str::<AnnotationId>(bad).is_err(), "{bad}");
        }
        assert_eq!(id.to_string(), "42");
    }

    #[test]
    fn schema_caps_ids_at_the_limit() {
        let schema = serde_json::to_value(schemars::schema_for!(PaletteId)).unwrap();
        assert_eq!(schema["title"], "PaletteId");
        assert_eq!(schema["type"], "integer");
        assert_eq!(schema["maximum"], MAX_ID);
    }
}
