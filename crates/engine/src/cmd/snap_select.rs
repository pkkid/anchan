//! Snap's area selector: `snap.select.*` (docs/commands.md, snap, Selection).
//!
//! `snap.capture` in `area` or `screen` mode, with a window, freezes the desktop into
//! [`crate::select::Selection`] on the session. `commit` crops it to the chosen rectangle into
//! a new document, exactly as a capture makes one; `cancel` drops it and changes nothing.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use shade_core::PixelRect;

use crate::session::Session;
use crate::spec::{
    CmdError, CommandSpec, Context, Disabled, Effect, History, Needs, NoParams, ParamsSpec,
    parse,
};

pub(crate) static COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "snap.select.commit",
        label: "Capture selection",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<CommitParams>(),
        effect: Effect::System,
        history: History::Doc,
        needs: Needs::Display,
        enabled: is_open,
        run: commit,
    },
    CommandSpec {
        id: "snap.select.cancel",
        label: "Cancel capture",
        menu: "",
        keys: &[(Context::Select, "Escape")],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::System,
        history: History::None,
        needs: Needs::Display,
        enabled: is_open,
        run: cancel,
    },
];

/// `snap.select.commit`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CommitParams {
    /// The area to capture, in physical pixels of the frozen desktop (every monitor, as
    /// `snap.capture` described it). It must lie inside it.
    rect: PixelRect,
}

fn is_open(session: &Session, _: &Value) -> Result<(), Disabled> {
    match session.selection() {
        Some(_) => Ok(()),
        None => Err(Disabled::new("No capture is being selected")),
    }
}

/// Crops the frozen desktop to `rect` and makes it the document as `snap.capture` does,
/// answering the same. The selector closes; a failure (a rectangle outside the screen) leaves
/// it open.
fn commit(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: CommitParams = parse(params)?;
    let selection = session
        .selection()
        .ok_or_else(|| CmdError::from(Disabled::new("No capture is being selected")))?;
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
