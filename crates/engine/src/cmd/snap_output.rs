//! The `snap` area, output: every way an image leaves Snap (docs/commands.md, snap).
//!
//! All of them render through [`crate::output::render`], so export, save, copy, upload, open
//! with and the preview give the same pixels at the same scale. Files are written through `shade-fs`
//! (atomic, never over a file that changed under us). None of these record an undo step:
//! save and export only move the document's path and clear its dirty flag.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine as _;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use shade_core::{Error, ErrorCode, RgbaImage};
use shade_doc::{Annotation, Document, Op, Shape};
use shade_fs::Version;
use shade_platform::ClipboardData;
use shade_render::codec::{self, Format};
use shade_render::Renderer;

use crate::output;
use crate::session::Session;
use crate::snap::{SourceFormat, needs_document};
use crate::spec::{
    CmdError, CommandSpec, Disabled, Effect, History, Needs, NoParams, ParamsSpec, parse,
};

pub(crate) static COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "snap.render",
        label: "Render preview",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<RenderParams>(),
        effect: Effect::Query,
        history: History::None,
        needs: Needs::Headless,
        enabled: needs_document,
        run: render,
    },
    CommandSpec {
        id: "snap.export",
        label: "Save as",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<ExportParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: needs_document,
        run: export,
    },
    CommandSpec {
        id: "snap.save",
        label: "Save",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: needs_document,
        run: save,
    },
    CommandSpec {
        id: "snap.copy",
        label: "Copy image",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<CopyParams>(),
        effect: Effect::System,
        history: History::None,
        needs: Needs::Display,
        enabled: needs_document,
        run: copy,
    },
    CommandSpec {
        id: "snap.upload",
        label: "Upload with command",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::System,
        history: History::None,
        needs: Needs::Headless,
        enabled: has_upload_command,
        run: upload,
    },
    CommandSpec {
        id: "snap.open_with",
        label: "Open with",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::System,
        history: History::None,
        needs: Needs::Display,
        enabled: needs_document,
        run: open_with,
    },
];

/// The PNG a `snap.render` without `path` returns inline is at most this many bytes.
pub(crate) const MAX_INLINE_PNG: usize = 16 * 1024 * 1024;

/// `snap.render`: render the document, as `snap.export` would, for a preview.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenderParams {
    /// Output pixels per document pixel, 1/256 to 16. Default 1.
    #[serde(default)]
    scale: Option<f64>,
    /// Write the PNG here (a new file; an existing one is refused). Without it the PNG comes
    /// back as base64 in `png`.
    #[serde(default)]
    path: Option<String>,
    /// Keep the render on the session for the stage (`Session::snap_preview`, premultiplied
    /// RGBA) instead of returning a PNG; the result says what `changed` since the last one.
    /// For in-process callers; not with `path`. Default false.
    #[serde(default)]
    preview: bool,
    /// A shape being drawn, as an annotation's `shape` (`snap.inspect`): drawn on top of the
    /// annotations as `snap.annot.add` would add it, without changing the document or its
    /// history. The canvas passes the shape a drag is drawing. Default none.
    #[serde(default)]
    draft: Option<Shape>,
}

/// An output format, as commands name it.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum FormatParam {
    /// Lossless PNG.
    Png,
    /// JPEG, laid over white.
    Jpeg,
    /// Lossless WebP.
    Webp,
}

impl From<FormatParam> for Format {
    fn from(f: FormatParam) -> Format {
        match f {
            FormatParam::Png => Format::Png,
            FormatParam::Jpeg => Format::Jpeg,
            FormatParam::Webp => Format::Webp,
        }
    }
}

/// `snap.export`: render the document into an image file, and save there from now on.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportParams {
    /// The file to write.
    path: String,
    /// png, jpeg or webp. Default: from the file's extension.
    #[serde(default)]
    format: Option<FormatParam>,
    /// Output pixels per document pixel (0.5, 1 or 2 in the UI). Default 1.
    #[serde(default)]
    scale: Option<f64>,
    /// JPEG quality, 1 to 100. Default 90.
    #[serde(default)]
    #[schemars(range(min = 1, max = 100))]
    quality: Option<u8>,
    /// Needed to replace a file that exists.
    #[serde(default)]
    confirm: bool,
}

/// `snap.copy`: put the rendered image on the clipboard.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CopyParams {
    /// Copy a PNG file instead of the pixels. Default false.
    #[serde(default)]
    as_file: bool,
}

/// The open document rendered at `scale`.
pub(crate) fn rendered(session: &Session, scale: f64) -> Result<RgbaImage, Error> {
    output::render(&mut Renderer::new(), open_document(session)?, scale)
}

fn open_document(session: &Session) -> Result<&Document, Error> {
    session
        .snap()
        .document()
        .ok_or_else(|| Error::new(ErrorCode::Disabled, "No image is open"))
}

/// `doc` with `draft` added on top, as `snap.annot.add` adds a new annotation: a copy, so
/// the document and its history stay as they are.
fn with_draft(doc: &Document, draft: Shape) -> Result<Document, Error> {
    let mut doc = doc.clone();
    let id = doc
        .next_annotation_id()
        .ok_or_else(|| Error::bad_params("this document has run out of annotation ids"))?;
    let index = doc.annotations().len();
    doc.apply(Op::Add {
        index,
        annotation: Annotation { id, shape: draft },
    })?;
    Ok(doc)
}

fn render(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: RenderParams = parse(params)?;
    let scale = p.scale.unwrap_or(1.0);
    if p.preview {
        return preview(session, scale, p.path.is_some(), p.draft);
    }
    let drafted = match p.draft {
        Some(draft) => Some(with_draft(open_document(session)?, draft)?),
        None => None,
    };
    let doc = match &drafted {
        Some(doc) => doc,
        None => open_document(session)?,
    };
    let image = output::render(&mut Renderer::new(), doc, scale)?;
    let place = output::placement(doc, scale)?;
    let png = codec::encode(&image, Format::Png, None)?;
    let mut out = json!({
        "width": image.width(),
        "height": image.height(),
        "scale": scale,
        "transform": place.source_to_output,
    });
    match p.path {
        Some(path) => {
            let path = PathBuf::from(path);
            if shade_fs::version(&path)? != Version::Absent {
                return Err(Error::bad_params(format!(
                    "{} exists; snap.render only writes new files (snap.export replaces)",
                    path.display()
                )));
            }
            shade_fs::write(&path, &png, &Version::Absent)?;
            out["path"] = json!(path.to_string_lossy());
        }
        None => {
            if png.len() > MAX_INLINE_PNG {
                return Err(Error::bad_params(format!(
                    "the preview PNG is over {MAX_INLINE_PNG} bytes; pass a path or a smaller scale"
                )));
            }
            out["png"] = json!(base64::engine::general_purpose::STANDARD.encode(&png));
        }
    }
    Ok(out)
}

/// `snap.render` with `preview`: render into the session's preview cache.
fn preview(
    session: &mut Session,
    scale: f64,
    with_path: bool,
    draft: Option<Shape>,
) -> Result<Value, CmdError> {
    if with_path {
        return Err(Error::bad_params("preview does not write a file; drop `path`"));
    }
    let (snap, cache) = session.snap_and_preview();
    let doc = snap
        .document()
        .ok_or_else(|| Error::new(ErrorCode::Disabled, "No image is open"))?;
    let drafted = draft.map(|d| with_draft(doc, d)).transpose()?;
    let shown = cache.render(drafted.as_ref().unwrap_or(doc), scale)?;
    Ok(json!({
        "width": shown.width(),
        "height": shown.height(),
        "scale": scale,
        "transform": shown.transform(),
        "changed": shown.changed(),
    }))
}

/// The format `path`'s extension names.
fn format_of(path: &Path) -> Option<Format> {
    path.extension()
        .and_then(|e| e.to_str())
        .and_then(Format::from_extension)
}

fn source_format(f: Format) -> SourceFormat {
    match f {
        Format::Png => SourceFormat::Png,
        Format::Jpeg => SourceFormat::Jpeg,
        Format::Webp => SourceFormat::Webp,
    }
}

fn export(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: ExportParams = parse(params)?;
    let path = PathBuf::from(&p.path);
    let format = p.format.map(Format::from).or_else(|| format_of(&path)).ok_or_else(|| {
        Error::bad_params(format!(
            "cannot tell the format from \"{}\"; pass `format`",
            p.path
        ))
    })?;
    let scale = p.scale.unwrap_or(1.0);
    // Render and encode first, so a bad scale or size fails before anything is asked.
    let bytes = codec::encode(&rendered(session, scale)?, format, p.quality)?;
    let version = shade_fs::version(&path)?;
    if version != Version::Absent && !p.confirm {
        return Err(Error::new(
            ErrorCode::NeedsConfirm,
            format!(
                "{} exists; pass \"confirm\": true to replace it",
                path.display()
            ),
        ));
    }
    shade_fs::write(&path, &bytes, &version)?;
    session
        .snap_mut()
        .mark_saved(path.clone(), source_format(format), Version::of(&bytes));
    let mut out = session.snap().to_json();
    out["saved"] = json!({ "path": path.to_string_lossy(), "format": format.as_str(), "scale": scale, "bytes": bytes.len() });
    Ok(out)
}

fn save(session: &mut Session, _: &Value) -> Result<Value, CmdError> {
    let (path, format) = save_document(session)?;
    let mut out = session.snap().to_json();
    out["saved"] = json!({ "path": path.to_string_lossy(), "format": format.as_str() });
    Ok(out)
}

/// Saves the open document: to its own file in its own format, else as a new dated PNG in
/// the session's save dir. Returns where it went.
pub(crate) fn save_document(session: &mut Session) -> Result<(PathBuf, SourceFormat), Error> {
    let state = session.snap();
    let doc = state
        .document()
        .ok_or_else(|| Error::new(ErrorCode::Disabled, "No image is open"))?;
    let (path, format, bytes, version) = match (state.path(), state.format()) {
        (Some(path), Some(format)) => {
            let bytes = match format {
                SourceFormat::Shade => doc.to_shade()?,
                SourceFormat::Png => codec::encode(&rendered(session, 1.0)?, Format::Png, None)?,
                SourceFormat::Jpeg => codec::encode(&rendered(session, 1.0)?, Format::Jpeg, None)?,
                SourceFormat::Webp => codec::encode(&rendered(session, 1.0)?, Format::Webp, None)?,
            };
            // Replace only the file as it was read or last written; a change by another app
            // since is refused ("changed on disk"), and Save as still works.
            let version = match state.version() {
                Some(v) => *v,
                None => shade_fs::version(path)?,
            };
            let path = path.to_path_buf();
            (path, format, bytes, version)
        }
        _ => {
            let dir = session.save_dir().map(Path::to_path_buf).ok_or_else(|| {
                Error::new(
                    ErrorCode::Unsupported,
                    "this session has no Screenshots folder; use snap.export with a path",
                )
            })?;
            let bytes = codec::encode(&rendered(session, 1.0)?, Format::Png, None)?;
            shade_fs::create_dir_all(&dir)?;
            let path = new_file(&dir, session.clock().now(), Format::Png)?;
            (path, SourceFormat::Png, bytes, Version::Absent)
        }
    };
    shade_fs::write(&path, &bytes, &version)?;
    session
        .snap_mut()
        .mark_saved(path.clone(), format, Version::of(&bytes));
    Ok((path, format))
}

/// The most names [`new_file`] tries for one second.
const MAX_NAME_TRIES: u32 = 1000;

/// A dated file name in `dir` no file has: `Screenshot <date> <time>.png`, then
/// `... (2).png` and on.
fn new_file(dir: &Path, time: std::time::SystemTime, format: Format) -> Result<PathBuf, Error> {
    let name = shade_fs::screenshot_file_name(time, format.extension());
    let stem = name
        .strip_suffix(&format!(".{}", format.extension()))
        .unwrap_or(&name);
    free_name(dir, stem, format.extension())
}

/// `<stem>.<ext>` in `dir`, or `<stem> (2).<ext>` and on, whichever no file has yet.
fn free_name(dir: &Path, stem: &str, ext: &str) -> Result<PathBuf, Error> {
    for n in 1..=MAX_NAME_TRIES {
        let file = if n == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} ({n}).{ext}")
        };
        let path = dir.join(file);
        if shade_fs::version(&path)? == Version::Absent {
            return Ok(path);
        }
    }
    Err(Error::new(
        ErrorCode::Io,
        format!("{} has too many files named {stem}", dir.display()),
    ))
}

fn copy(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: CopyParams = parse(params)?;
    let image = rendered(session, 1.0)?;
    let (width, height) = (image.width(), image.height());
    if p.as_file {
        let path = temp_png(session, &image)?;
        session
            .platform()
            .clipboard()
            .write(ClipboardData::Files(vec![path.clone()]))?;
        Ok(json!({ "copied": "file", "path": path.to_string_lossy(), "width": width, "height": height }))
    } else {
        session
            .platform()
            .clipboard()
            .write(ClipboardData::Image(image))?;
        Ok(json!({ "copied": "image", "width": width, "height": height }))
    }
}

/// The `snap.upload_command` setting, trimmed; empty when none is set.
fn upload_command(session: &Session) -> String {
    session
        .settings()
        .get("snap.upload_command")
        .ok()
        .and_then(|v| v.as_str().map(|s| s.trim().to_owned()))
        .unwrap_or_default()
}

fn has_upload_command(session: &Session, params: &Value) -> Result<(), Disabled> {
    needs_document(session, params)?;
    if upload_command(session).is_empty() {
        return Err(Disabled::new(
            "No upload command is set (snap.upload_command)",
        ));
    }
    Ok(())
}

fn upload(session: &mut Session, _: &Value) -> Result<Value, CmdError> {
    let cmdline = upload_command(session);
    let path = temp_png(session, &rendered(session, 1.0)?)?;
    let output = session.platform().launcher().run_command(&cmdline, &path)?;
    let output = output.trim().to_owned();
    let mut out = json!({ "path": path.to_string_lossy(), "output": output });
    // The upload already happened, so a clipboard failure is reported, not fatal.
    if output.is_empty() {
        out["copied"] = json!(false);
    } else {
        match session
            .platform()
            .clipboard()
            .write(ClipboardData::Text(output))
        {
            Ok(()) => out["copied"] = json!(true),
            Err(e) => {
                out["copied"] = json!(false);
                out["copy_error"] = json!(e.message);
            }
        }
    }
    Ok(out)
}

fn open_with(session: &mut Session, _: &Value) -> Result<Value, CmdError> {
    let path = temp_png(session, &rendered(session, 1.0)?)?;
    session.platform().launcher().open_with(&path)?;
    Ok(json!({ "path": path.to_string_lossy() }))
}

/// Numbers each copy's folder, process wide, so no two copies share one.
static COPY_SEQ: AtomicU64 = AtomicU64::new(0);

/// Writes `image` as a PNG in a folder of its own under Shade's temp folder
/// (`<temp>/shade-<pid>/<n>/`) and returns its path. The name follows the document's file,
/// else the dated screenshot name, so a pasted file has a useful name. It never replaces a
/// file, so an earlier copy still on another clipboard stays as it was.
fn temp_png(session: &Session, image: &RgbaImage) -> Result<PathBuf, Error> {
    let n = COPY_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir()
        .join(format!("shade-{}", std::process::id()))
        .join(n.to_string());
    shade_fs::create_dir_all(&dir)?;
    let name = match session.snap().path().and_then(Path::file_stem) {
        Some(s) => format!("{}.png", s.to_string_lossy()),
        None => shade_fs::screenshot_file_name(session.clock().now(), "png"),
    };
    let path = dir.join(name);
    let bytes = codec::encode(image, Format::Png, None)?;
    shade_fs::write(&path, &bytes, &Version::Absent)?;
    Ok(path)
}
