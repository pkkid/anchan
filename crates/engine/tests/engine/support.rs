//! Helpers the area tests share: running commands, reading results and checking undo steps.
#![cfg(test)]

use anchan_core::{ErrorCode, PixelRect};
use anchan_engine::{History, Session, SnapState};
use serde_json::{Value, json};

/// Runs `id`, panicking with its error if it fails.
pub fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.execute(id, params)
        .unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// Runs `id`, which must fail, and returns its error code.
pub fn fails(s: &mut Session, id: &str, params: Value) -> ErrorCode {
    s.execute(id, params).unwrap_err().code
}

/// The Pick color as hex.
pub fn hex(s: &Session) -> String {
    s.pick().to_json()["hex"].as_str().unwrap().to_owned()
}

/// How many steps the Doc undo stack holds.
pub fn steps(s: &Session) -> usize {
    s.undo().undo_len(History::Doc)
}

/// A pixel rectangle.
pub fn rect(x: i32, y: i32, width: u32, height: u32) -> PixelRect {
    PixelRect {
        x,
        y,
        width,
        height,
    }
}

/// Runs `id` and checks it is exactly one Doc undo step that undoes to the state before and
/// redoes to the state after. Returns the command's result and the state after.
pub fn one_exact_step(s: &mut Session, id: &str, params: Value) -> (Value, SnapState) {
    let before = s.snap().clone();
    let n = steps(s);
    let out = run(s, id, params);
    let after = s.snap().clone();
    assert_ne!(after, before, "{id} changed nothing");
    assert_eq!(steps(s), n + 1, "{id} is not one undo step");
    run(s, "snap.undo", json!({}));
    assert_eq!(s.snap(), &before, "{id} did not undo exactly");
    run(s, "snap.redo", json!({}));
    assert_eq!(s.snap(), &after, "{id} did not redo exactly");
    (out, after)
}
