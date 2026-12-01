//! The `snap` area, engine core: bring an image in, describe it, crop, rotate, undo
//! (docs/commands.md, snap).
//!
//! The document lives in [`crate::snap::SnapState`] on the session. Capture, open, paste and
//! new replace the whole state; crop and rotate apply one `shade_doc::Op`. Each records one
//! [`crate::snap::DocChange`] on the Doc undo stack and returns the state as `snap.inspect`
//! does. Export, save, copy and render are in `cmd/snap_output.rs`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use shade_core::geometry::PixelRect;
use shade_core::{Error, ErrorCode, RgbaImage, ScaleFactor};
use shade_doc::{Aspect, CropTarget, Document, Op};
use shade_platform::{CaptureMode, CaptureRequest, ClipboardData};

use crate::history;
use crate::select::{SelectMode, Selection};
use crate::session::Session;
use crate::snap::{self, SnapState, needs_document};
use crate::spec::{
    CmdError, CommandSpec, Context, Disabled, Effect, History, Needs, NoParams, ParamsSpec,
    always, parse,
};
use crate::view::{Tool, WindowRequest};

pub(crate) static COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "snap.capture",
        label: "Take screenshot",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<CaptureParams>(),
        effect: Effect::System,
        history: History::Doc,
        needs: Needs::Display,
        enabled: always,
        run: capture,
    },
    CommandSpec {
        id: "snap.open",
        label: "Open image",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<OpenParams>(),
        effect: Effect::Write,
        history: History::Doc,
        needs: Needs::Headless,
        enabled: always,
        run: open,
    },
    CommandSpec {
        id: "snap.paste",
        label: "Paste image",
        menu: "",
        keys: &[(Context::Snap, "Ctrl+V")],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::System,
        history: History::Doc,
        needs: Needs::Display,
        enabled: always,
        run: paste,
    },
    CommandSpec {
        id: "snap.new",
        label: "Close current image",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Write,
        history: History::Doc,
        needs: Needs::Headless,
        enabled: needs_document,
        run: new,
    },
    CommandSpec {
        id: "snap.inspect",
        label: "Describe document",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Query,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: inspect,
    },
    CommandSpec {
        id: "snap.undo",
        label: "Undo",
        menu: "",
        keys: &[(Context::Snap, "Ctrl+Z")],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: can_undo,
        run: undo,
    },
    CommandSpec {
        id: "snap.redo",
        label: "Redo",
        menu: "",
        keys: &[(Context::Snap, "Ctrl+Shift+Z")],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: can_redo,
        run: redo,
    },
    CommandSpec {
        id: "snap.crop.set",
        label: "Crop",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<CropParams>(),
        effect: Effect::Write,
        history: History::Doc,
        needs: Needs::Headless,
        enabled: needs_document,
        run: crop_set,
    },
    CommandSpec {
        id: "snap.crop.reset",
        label: "Reset crop",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Write,
        history: History::Doc,
        needs: Needs::Headless,
        enabled: has_crop,
        run: crop_reset,
    },
    CommandSpec {
        id: "snap.rotate",
        label: "Rotate",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<RotateParams>(),
        effect: Effect::Write,
        history: History::Doc,
        needs: Needs::Headless,
        enabled: needs_document,
        run: rotate,
    },
];

const TARGET: History = History::Doc;

/// The longest capture delay: one hour.
pub(crate) const MAX_DELAY_MS: u64 = 3_600_000;

/// What `snap.capture` captures.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Mode {
    /// The user drags out an area.
    Area,
    /// The user picks a window.
    Window,
    /// The whole screen.
    Screen,
}

impl From<Mode> for CaptureMode {
    fn from(m: Mode) -> CaptureMode {
        match m {
            Mode::Area => CaptureMode::Area,
            Mode::Window => CaptureMode::Window,
            Mode::Screen => CaptureMode::Screen,
        }
    }
}

/// `snap.capture`: take a screenshot into a new document.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CaptureParams {
    /// Area, window or the whole screen.
    mode: Mode,
    /// Wait this long first, in milliseconds (at most one hour). Default 0.
    #[serde(default)]
    #[schemars(range(max = 3_600_000))]
    delay_ms: Option<u64>,
    /// Include the mouse pointer. Default false.
    #[serde(default)]
    pointer: Option<bool>,
}

/// `snap.open`: a PNG, JPEG, WebP or `.shade` file.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OpenParams {
    /// The file to open.
    path: String,
}

/// `snap.crop.set`: set one crop from a rectangle, an aspect ratio, or both.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CropParams {
    /// `shot` crops the screenshot (source pixels); `image` crops the framed export (export
    /// pixels at 1x).
    target: CropTarget,
    /// The crop. Without it, a `shot` crop starts from the whole image.
    #[serde(default)]
    rect: Option<PixelRect>,
    /// Shrink the crop to this ratio (`"16:9"`), centred. `auto` keeps the rectangle as is.
    #[serde(default)]
    aspect: Option<Aspect>,
}

/// `snap.rotate`: turn the screenshot clockwise.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RotateParams {
    /// Quarter turns clockwise; negative turns counter-clockwise. Taken modulo 4.
    quarter_turns: i32,
}

/// Waits `delay_ms`, then captures. With a window, `area` and `screen` freeze the whole
/// desktop for Shade's own selector ([`crate::select`]) and answer `{ selecting: true, mode,
/// width, height, scale, monitors }`; the document comes with `snap.select.commit`. Without
/// one (the CLI's `shade run`, MCP), every mode asks the platform: its own area or window
/// picker, or the whole desktop for `screen`.
fn capture(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: CaptureParams = parse(params)?;
    let delay = p.delay_ms.unwrap_or(0);
    if delay > MAX_DELAY_MS {
        return Err(Error::bad_params(format!(
            "delay_ms is at most {MAX_DELAY_MS} (one hour)"
        )));
    }
    if delay > 0 {
        session.clock().sleep(Duration::from_millis(delay));
    }
    let pointer = p.pointer.unwrap_or(false);
    let select = match p.mode {
        Mode::Area => Some(SelectMode::Area),
        Mode::Screen => Some(SelectMode::Screen),
        Mode::Window => None,
    };
    if let Some(mode) = select.filter(|_| session.has_window()) {
        let shot = session.platform().screen().capture(CaptureRequest {
            mode: CaptureMode::Screen,
            pointer,
        })?;
        let monitors = crate::select::monitor_layout(session);
        let selection = Selection::new(shot, monitors, mode);
        let out = json!({
            "selecting": true,
            "mode": mode.as_str(),
            "width": selection.image().width(),
            "height": selection.image().height(),
            "scale": selection.scale().get(),
            "monitors": crate::select::monitors_json(selection.monitors(), selection.image()),
        });
        *session.selection_mut() = Some(selection);
        return Ok(out);
    }
    let shot = session.platform().screen().capture(CaptureRequest {
        mode: p.mode.into(),
        pointer,
    })?;
    finish_capture(session, shot.image, shot.scale)
}

/// Makes a new document from a captured `image` (one Doc undo step) and runs the
/// after-capture actions. Returns what `snap.capture` answers: the state with `scale` and
/// `after`.
pub(crate) fn finish_capture(
    session: &mut Session,
    image: RgbaImage,
    scale: ScaleFactor,
) -> Result<Value, CmdError> {
    let doc = framed(session, Document::new(image.clone())?, None)?;
    snap::replace(session, SnapState::holding(doc, None));

    // The after-capture actions are best effort: the capture already succeeded and is on the
    // undo stack, so a clipboard failure is reported, not fatal.
    let mut after = serde_json::Map::new();
    if setting(session, "snap.after_capture.copy") {
        let copied = session
            .platform()
            .clipboard()
            .write(ClipboardData::Image(image));
        after.insert("copied".into(), json!(copied.is_ok()));
        if let Err(e) = copied {
            after.insert("copy_error".into(), json!(e.message));
        }
    }
    if setting(session, "snap.after_capture.save") {
        match super::snap_output::save_document(session) {
            Ok((path, _)) => {
                after.insert("saved".into(), json!(true));
                after.insert("save_path".into(), json!(path.to_string_lossy()));
            }
            Err(e) => {
                after.insert("saved".into(), json!(false));
                after.insert("save_error".into(), json!(e.message));
            }
        }
    }
    if setting(session, "snap.after_capture.open_editor") {
        session.push_window_request(WindowRequest::OpenTool { tool: Tool::Snap });
        after.insert("opened".into(), json!(session.has_window()));
    }
    let mut out = session.snap().to_json();
    out["scale"] = json!(scale.get());
    out["after"] = Value::Object(after);
    Ok(out)
}

/// `doc` with the frame of the `snap.default_look` Look, if one is set and readable. A
/// `.shade` document (`format`) keeps its own frame.
fn framed(
    session: &Session,
    mut doc: Document,
    format: Option<snap::SourceFormat>,
) -> Result<Document, Error> {
    if format == Some(snap::SourceFormat::Shade) {
        return Ok(doc);
    }
    if let Some(frame) = crate::looks::default_frame(session) {
        doc.apply(crate::looks::frame_op(frame))?;
    }
    Ok(doc)
}

fn setting(session: &Session, key: &str) -> bool {
    session
        .settings()
        .get(key)
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

fn open(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: OpenParams = parse(params)?;
    let path = PathBuf::from(&p.path);
    // The version of the bytes read, so a later save notices another app's changes.
    let (doc, format, version) = snap::read_file_versioned(&path)?;
    let doc = framed(session, doc, Some(format))?;
    let mut state = SnapState::holding(doc, Some((path, format)));
    state.set_version(Some(version));
    snap::replace(session, state);
    Ok(session.snap().to_json())
}

fn paste(session: &mut Session, _: &Value) -> Result<Value, CmdError> {
    let empty = || {
        Error::not_found("the clipboard holds no image or image file")
    };
    let (doc, format) = match session.platform().clipboard().read()? {
        Some(ClipboardData::Image(image)) => (Document::new(image)?, None),
        Some(ClipboardData::Files(files)) => first_image(&files).map(|(d, f)| (d, Some(f)))?,
        Some(ClipboardData::Text(_)) | None => return Err(empty()),
    };
    let doc = framed(session, doc, format)?;
    // A pasted file is copied in, never tied to: saving must not overwrite it.
    snap::replace(session, SnapState::holding(doc, None));
    Ok(session.snap().to_json())
}

/// The first of `files` that opens as an image or document.
fn first_image(files: &[PathBuf]) -> Result<(Document, snap::SourceFormat), Error> {
    let mut last = Error::not_found("the clipboard holds no files");
    for file in files {
        match snap::read_file(Path::new(file)) {
            Ok(found) => return Ok(found),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn new(session: &mut Session, _: &Value) -> Result<Value, CmdError> {
    snap::replace(session, SnapState::default());
    Ok(session.snap().to_json())
}

fn inspect(session: &mut Session, _: &Value) -> Result<Value, CmdError> {
    let mut out = session.snap().to_json();
    out["can_undo"] = json!(session.undo().can_undo(TARGET));
    out["can_redo"] = json!(session.undo().can_redo(TARGET));
    Ok(out)
}

fn undo(session: &mut Session, _: &Value) -> Result<Value, CmdError> {
    history::undo_command(session, TARGET)
}

fn redo(session: &mut Session, _: &Value) -> Result<Value, CmdError> {
    history::redo_command(session, TARGET)
}

fn can_undo(session: &Session, _: &Value) -> Result<(), Disabled> {
    history::undo_enabled(session, TARGET)
}

fn can_redo(session: &Session, _: &Value) -> Result<(), Disabled> {
    history::redo_enabled(session, TARGET)
}

fn crop_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: CropParams = parse(params)?;
    let ratio = match p.aspect {
        Some(Aspect::Ratio { width, height }) => Some((width, height)),
        Some(Aspect::Auto) | None => None,
    };
    let base = match (p.rect, p.target) {
        (Some(r), _) => r,
        (None, CropTarget::Shot) if ratio.is_some() => {
            let img = session
                .snap()
                .document()
                .map(|d| (d.source().image().width(), d.source().image().height()))
                .ok_or_else(|| Error::new(ErrorCode::Disabled, "No image is open"))?;
            PixelRect {
                x: 0,
                y: 0,
                width: img.0,
                height: img.1,
            }
        }
        (None, CropTarget::Image) if ratio.is_some() => {
            return Err(Error::bad_params(
                "an image crop needs a rect; the export size depends on the frame",
            ));
        }
        (None, _) => {
            return Err(Error::bad_params(
                "give a rect or an aspect; snap.crop.reset removes a crop",
            ));
        }
    };
    let rect = match ratio {
        Some((w, h)) => fit_aspect(base, w, h),
        None => base,
    };
    snap::apply(
        session,
        Op::Crop {
            target: p.target,
            rect: Some(rect),
        },
    )?;
    Ok(session.snap().to_json())
}

/// The largest rectangle of ratio `w:h` inside `r`, centred in it. Never empty unless `r` is.
pub(crate) fn fit_aspect(r: PixelRect, w: u32, h: u32) -> PixelRect {
    // An empty rectangle has no fit; the document refuses it as it is.
    if r.width == 0 || r.height == 0 {
        return r;
    }
    let (rw, rh) = (u64::from(r.width), u64::from(r.height));
    let (w, h) = (u64::from(w.max(1)), u64::from(h.max(1)));
    // Too wide for the ratio: keep the height. Otherwise keep the width.
    let (nw, nh) = if rw * h > rh * w {
        ((rh * w / h).max(1), rh)
    } else {
        (rw, (rw * h / w).max(1))
    };
    // Both sides shrank or stayed, so they fit u32, and the offsets fit i32 next to the
    // original origin. Fall back to the original rectangle if not.
    let fit = |n: u64| u32::try_from(n).ok();
    let shift = |total: u64, part: u64, at: i32| {
        i32::try_from((total - part) / 2)
            .ok()
            .and_then(|d| at.checked_add(d))
    };
    match (
        fit(nw),
        fit(nh),
        shift(rw, nw, r.x),
        shift(rh, nh, r.y),
    ) {
        (Some(width), Some(height), Some(x), Some(y)) => PixelRect {
            x,
            y,
            width,
            height,
        },
        _ => r,
    }
}

fn has_crop(session: &Session, params: &Value) -> Result<(), Disabled> {
    needs_document(session, params)?;
    let crop = session.snap().document().map(Document::crop);
    match crop {
        Some(c) if c.shot.is_some() || c.image.is_some() => Ok(()),
        _ => Err(Disabled::new("Nothing is cropped")),
    }
}

fn crop_reset(session: &mut Session, _: &Value) -> Result<Value, CmdError> {
    snap::apply(
        session,
        Op::Batch(vec![
            Op::Crop {
                target: CropTarget::Shot,
                rect: None,
            },
            Op::Crop {
                target: CropTarget::Image,
                rect: None,
            },
        ]),
    )?;
    Ok(session.snap().to_json())
}

fn rotate(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: RotateParams = parse(params)?;
    if p.quarter_turns.rem_euclid(4) != 0 {
        snap::apply(
            session,
            Op::Rotate {
                quarter_turns: p.quarter_turns,
            },
        )?;
    }
    Ok(session.snap().to_json())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, width: u32, height: u32) -> PixelRect {
        PixelRect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn fit_aspect_centres_the_largest_fit() {
        assert_eq!(fit_aspect(rect(0, 0, 200, 100), 1, 1), rect(50, 0, 100, 100));
        assert_eq!(fit_aspect(rect(0, 0, 100, 200), 1, 1), rect(0, 50, 100, 100));
        assert_eq!(fit_aspect(rect(10, 10, 160, 90), 16, 9), rect(10, 10, 160, 90));
        assert_eq!(fit_aspect(rect(0, 0, 1, 1), 1000, 1), rect(0, 0, 1, 1));
        assert_eq!(fit_aspect(rect(0, 0, 0, 5), 1, 1), rect(0, 0, 0, 5));
        assert_eq!(fit_aspect(rect(0, 0, 5, 0), 1, 1), rect(0, 0, 5, 0));
        let huge = rect(i32::MAX, i32::MAX, u32::MAX, u32::MAX);
        let got = fit_aspect(huge, 1, 1000);
        assert!(got.width >= 1 && got.height >= 1);
    }
}
