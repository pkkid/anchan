//! Shade JSON (`.json`): the store's own format, lossless.
//!
//! ```json
//! {
//!   "version": 1,
//!   "name": "Brand",
//!   "colors": [
//!     { "name": "Blue", "color": { "r": 0.2078, "g": 0.5176, "b": 0.8941, "a": 1.0 } }
//!   ]
//! }
//! ```
//!
//! Colors keep full f64 precision. Fields Shade does not know, on the palette or on a color,
//! are kept in `extra` and written back. A missing `version` reads as 1; a newer version
//! fails, since its fields may mean something else. The writer pretty-prints with two-space
//! indents, known fields first and unknown ones after in sorted order, and ends with a newline.

use serde::Serialize;
use serde_json::Value;

use super::{Palette, PaletteError, PaletteFormat};

/// The version this build writes and the newest it reads.
pub const VERSION: u64 = 1;

const FORMAT: PaletteFormat = PaletteFormat::Json;

#[derive(Serialize)]
struct File<'a> {
    version: u64,
    #[serde(flatten)]
    palette: &'a Palette,
}

pub(super) fn read(bytes: &[u8]) -> Result<Palette, PaletteError> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let invalid = |e: serde_json::Error| {
        PaletteError::invalid(
            FORMAT,
            format!("line {} column {}", e.line(), e.column()),
            e.to_string(),
        )
    };
    let mut value: Value = serde_json::from_slice(bytes).map_err(invalid)?;
    let Some(object) = value.as_object_mut() else {
        return Err(PaletteError::invalid(
            FORMAT,
            "the top",
            "expected a JSON object",
        ));
    };
    match object.remove("version") {
        None => {}
        Some(Value::Number(n)) if n.as_u64().is_some_and(|v| (1..=VERSION).contains(&v)) => {}
        Some(other) => {
            return Err(PaletteError::invalid(
                FORMAT,
                "\"version\"",
                format!("version {other} is not supported (this build reads up to {VERSION})"),
            ));
        }
    }
    serde_json::from_value(value)
        .map_err(|e| PaletteError::invalid(FORMAT, "the palette", e.to_string()))
}

pub(super) fn write(palette: &Palette) -> Vec<u8> {
    // A hand-built palette could hold a known key in `extra`; drop it so no key repeats.
    let clean;
    let palette = if ["version", "name", "colors"]
        .iter()
        .any(|k| palette.extra.contains_key(*k))
    {
        let mut copy = palette.clone();
        for key in ["version", "name", "colors"] {
            copy.extra.remove(key);
        }
        clean = copy;
        &clean
    } else {
        palette
    };
    let file = File {
        version: VERSION,
        palette,
    };
    // Serializing plain data with string keys cannot fail; an empty object is the safe
    // fallback rather than a panic.
    let mut out = serde_json::to_vec_pretty(&file).unwrap_or_else(|_| b"{}".to_vec());
    out.push(b'\n');
    out
}
