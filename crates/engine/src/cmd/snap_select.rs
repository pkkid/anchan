//! Snap's area selector: `snap.select.*` (docs/commands.md, snap, Selection).
//!
//! `snap.capture` in `area` or `screen` mode, with a window, freezes the desktop into
//! [`crate::select::Selection`] on the session. `commit` crops it to the chosen rectangle into
//! a new document, exactly as a capture makes one; `cancel` drops it and changes nothing.

use anchan_core::PixelRect;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::session::Session;
use crate::spec::{
    CmdError, CommandSpec, Context, Disabled, Effect, History, Needs, NoParams, parse,
};

pub(crate) static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new::<CommitParams>(
        "snap.select.commit",
        "Capture selection",
        Effect::System,
        commit,
    )
    .with_history(History::Doc)
    .with_needs(Needs::Display)
    .with_enabled(is_open),
    CommandSpec::new::<NoParams>(
        "snap.select.cancel",
        "Cancel capture",
        Effect::System,
        cancel,
    )
    .with_keys(&[(Context::Select, "Escape")])
    .with_needs(Needs::Display)
    .with_enabled(is_open),
];

/// `snap.select.commit`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CommitParams {
    /// The area to capture, in physical pixels of the frozen desktop (every monitor, as
    /// `snap.capture` described it). It must lie inside it.
    rect: PixelRect,
}

/// Why the selector commands are disabled while it is closed.
const NOT_OPEN: &str = "No capture is being selected";

fn is_open(session: &Session, _: &Value) -> Result<(), Disabled> {
    match session.selection() {
        Some(_) => Ok(()),
        None => Err(Disabled::new(NOT_OPEN)),
    }
}

/// Crops the frozen desktop to `rect` and makes it the document as `snap.capture` does,
/// answering the same. The selector closes; a failure (a rectangle outside the screen) leaves
/// it open.
fn commit(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: CommitParams = parse(params)?;
    let selection = session
        .selection()
        .ok_or_else(|| CmdError::from(Disabled::new(NOT_OPEN)))?;
    let image = selection.crop(p.rect)?;
    let scale = selection.scale();
    let mut out = super::snap::finish_capture(session, image, scale)?;
    *session.selection_mut() = None;
    out["selecting"] = json!(false);
    Ok(out)
}

/// Closes the selector. Nothing is captured and the document stays as it was.
/// `{ selecting: false }`.
fn cancel(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse(params)?;
    *session.selection_mut() = None;
    Ok(json!({ "selecting": false }))
}
