//! The eyedropper loupe: `pick.loupe.*` (docs/commands.md, pick, Loupe).
//!
//! `open` freezes the screen into [`crate::loupe::Loupe`] on the session; `commit` samples it.
//! A plain commit runs the pick steps of [`finish_picks`] at once and closes the loupe. A
//! commit with `add` (Ctrl+click) collects the color in the loupe; `finish` saves the
//! collection (adding it to the active palette) and `cancel` drops it. Nothing reaches the
//! Pick color, the palettes or the clipboard until a pick finishes.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use shade_platform::{CaptureMode, CaptureRequest};

use crate::cmd::pick::finish_picks;
use crate::loupe::Loupe;
use crate::palettes;
use crate::pick::color_json;
use crate::session::Session;
use crate::spec::{
    CmdError, CommandSpec, Context, Disabled, Effect, History, Needs, NoParams, ParamsSpec,
    always, parse as parse_params,
};

pub(crate) static COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "pick.loupe.open",
        label: "Open loupe",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::System,
        history: History::None,
        needs: Needs::Display,
        enabled: always,
        run: open,
    },
    CommandSpec {
        id: "pick.loupe.commit",
        label: "Pick pixel",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<CommitParams>(),
        effect: Effect::System,
        history: History::Pick,
        needs: Needs::Display,
        enabled: is_open,
        run: commit,
    },
    CommandSpec {
        id: "pick.loupe.finish",
        label: "Save picks",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::System,
        history: History::Pick,
        needs: Needs::Display,
        enabled: is_open,
        run: finish,
    },
    CommandSpec {
        id: "pick.loupe.cancel",
        label: "Cancel pick",
        menu: "",
        keys: &[(Context::Loupe, "Escape")],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::System,
        history: History::None,
        needs: Needs::Display,
        enabled: is_open,
        run: cancel,
    },
];

/// `pick.loupe.commit`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CommitParams {
    /// Column of the pixel in the frozen screen, in physical pixels from the left.
    x: u32,
    /// Row of the pixel, in physical pixels from the top.
    y: u32,
    /// Multi-pick (Ctrl+click): collect the color and keep the loupe open.
    #[serde(default)]
    add: bool,
}

fn is_open(session: &Session, _: &Value) -> Result<(), Disabled> {
    match session.loupe() {
        Some(_) => Ok(()),
        None => Err(Disabled::new("The loupe is not open")),
    }
}

/// `{ width, height, scale, monitors, picks }` of the open loupe.
fn info(loupe: &Loupe) -> Value {
    json!({
        "width": loupe.image().width(),
        "height": loupe.image().height(),
        "scale": loupe.scale().get(),
        "monitors": crate::select::monitors_json(loupe.monitors(), loupe.image()),
        "picks": loupe.picks().iter().copied().map(color_json).collect::<Vec<_>>(),
    })
}

/// Captures the whole desktop without interaction and freezes it with the monitor layout.
/// Opening an open loupe takes a new screenshot and keeps the multi-pick colors. A failed
/// capture changes nothing.
fn open(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse_params(params)?;
    let shot = session.platform().screen().capture(CaptureRequest {
        mode: CaptureMode::Screen,
        pointer: false,
    })?;
    let monitors = crate::select::monitor_layout(session);
    let loupe = session.loupe_mut();
    match loupe {
        Some(l) => l.refreeze(shot, monitors),
        None => *loupe = Some(Loupe::new(shot, monitors)),
    }
    Ok(session.loupe().map(info).unwrap_or(Value::Null))
}

/// The open loupe, or `disabled` (the `enabled` check already ran, so this is a bug guard).
fn open_loupe(session: &Session) -> Result<&Loupe, CmdError> {
    session
        .loupe()
        .ok_or_else(|| Disabled::new("The loupe is not open").into())
}

/// Samples the frozen pixel. With `add`, collects it and returns `{ open: true, picks, color,
/// copied: null }`, `color` being the unchanged Pick state. Without, picks it (with any colors collected so far) as
/// [`finish_picks`] describes and closes the loupe: `{ open: false, picks, color, copied }`.
fn commit(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: CommitParams = parse_params(params)?;
    let loupe = open_loupe(session)?;
    let color = loupe.sample(p.x, p.y)?;
    if p.add {
        palettes::require_active(session.config())?;
        let picks = match session.loupe_mut() {
            Some(l) => {
                l.push(color)?;
                info(l)["picks"].take()
            }
            None => return Err(Disabled::new("The loupe is not open").into()),
        };
        return Ok(json!({
            "open": true,
            "picks": picks,
            "color": session.pick().to_json(),
            "copied": null,
        }));
    }
    let loupe = open_loupe(session)?;
    let mut picks = loupe.picks().to_vec();
    let add = !picks.is_empty();
    picks.push(color);
    close_with(session, &picks, add)
}

/// Saves a multi-pick: the collected colors go to the active palette and "Picked today", the
/// last becomes the current color, and the loupe closes. With nothing collected it only
/// closes.
fn finish(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse_params(params)?;
    let picks = open_loupe(session)?.picks().to_vec();
    close_with(session, &picks, true)
}

/// Runs the pick steps, then closes the loupe. A failure leaves it open with its picks.
fn close_with(
    session: &mut Session,
    picks: &[shade_core::Color],
    add: bool,
) -> Result<Value, CmdError> {
    let mut out = finish_picks(session, picks, add)?;
    *session.loupe_mut() = None;
    if let Value::Object(map) = &mut out {
        map.insert("open".into(), json!(false));
    }
    Ok(out)
}

/// Closes the loupe and drops any collected colors. The Pick color, palettes and clipboard
/// stay as they were before the loupe opened. `{ open: false, dropped }`: how many colors
/// were dropped.
fn cancel(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NoParams {} = parse_params(params)?;
    let dropped = session.loupe_mut().take().map_or(0, |l| l.picks().len());
    Ok(json!({ "open": false, "dropped": dropped }))
}
