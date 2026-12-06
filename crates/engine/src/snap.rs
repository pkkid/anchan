//! The Snap document in the session: [`SnapState`] (the document, its path and dirty flag),
//! [`DocChange`] (its step on the Doc undo stack) and the image decoders that bring a file in.
//!
//! Two kinds of change go on the Doc stack:
//!
//! - **Replace** swaps the whole state for another: open, paste, capture and new. Undo puts
//!   the old document back, so replacing unsaved work never loses it. Cloning a state is cheap,
//!   since the image sits behind an `Arc`.
//! - **Apply** runs one [`Op`] on the open document: crop and rotate here, annotations later.
//!   [`Document::apply`] returns the exact inverse, so undo restores the document bit for bit.
//!
//! The `snap.*` commands in `cmd/snap.rs` are the only writers, through [`replace`] and
//! [`apply`].

use std::io::Cursor;
use std::path::{Path, PathBuf};

use anchan_core::image::MAX_PIXELS;
use anchan_core::{AnnotationId, Error, RgbaImage};
use anchan_doc::file::MAX_ANCHAN_BYTES;
use anchan_doc::{Document, EmbeddedImage, Op};
use anchan_fs::DEFAULT_READ_LIMIT;
use serde_json::{Value, json};

use crate::history::Change;
use crate::session::Session;
use crate::spec::{CmdError, Disabled};

/// The file formats `snap.open` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceFormat {
    /// A PNG image, embedded as read.
    Png,
    /// A JPEG image.
    Jpeg,
    /// A WebP image (its first frame, when animated).
    Webp,
    /// An `.anchan` document.
    Anchan,
}

impl SourceFormat {
    /// The id `snap.inspect` reports: `png`, `jpeg`, `webp` or `anchan`.
    pub const fn as_str(self) -> &'static str {
        match self {
            SourceFormat::Png => "png",
            SourceFormat::Jpeg => "jpeg",
            SourceFormat::Webp => "webp",
            SourceFormat::Anchan => "anchan",
        }
    }
}

/// The open Snap document, if any, with the file it came from and whether it has unsaved
/// changes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SnapState {
    document: Option<Document>,
    path: Option<PathBuf>,
    format: Option<SourceFormat>,
    dirty: bool,
    /// The version of `path` this document was read from or last written as, so a save
    /// never replaces a file another app changed since. `None` when unknown.
    version: Option<anchan_fs::Version>,
    /// The selected annotations (view state, not on the undo stack). Ids an undo or delete
    /// removed are skipped on read.
    selection: Vec<AnnotationId>,
}

impl SnapState {
    /// A state holding `document`. `path` and `format` name the file it was opened from, if
    /// any. A document that came from a file starts clean; a capture or paste starts dirty,
    /// since it exists nowhere else.
    pub(crate) fn holding(document: Document, from: Option<(PathBuf, SourceFormat)>) -> Self {
        let dirty = from.is_none();
        let (path, format) = from.map_or((None, None), |(p, f)| (Some(p), Some(f)));
        SnapState {
            document: Some(document),
            path,
            format,
            dirty,
            version: None,
            selection: Vec::new(),
        }
    }

    /// The open document, or `None` on the start screen.
    pub fn document(&self) -> Option<&Document> {
        self.document.as_ref()
    }

    /// The open document, or `disabled` when there is none. Commands whose `enabled` check is
    /// [`needs_document`] use it as a bug guard.
    pub(crate) fn require_document(&self) -> Result<&Document, Error> {
        self.document().ok_or_else(no_document)
    }

    /// The file the document was opened from, if any.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The format of the file the document was opened from, if any.
    pub fn format(&self) -> Option<SourceFormat> {
        self.format
    }

    /// Whether the document has changes no file holds yet.
    pub fn dirty(&self) -> bool {
        self.dirty
    }

    /// The selected annotations that still exist, in the order they were selected.
    pub fn selection(&self) -> Vec<AnnotationId> {
        let Some(doc) = &self.document else {
            return Vec::new();
        };
        self.selection
            .iter()
            .copied()
            .filter(|&id| doc.annotation(id).is_some())
            .collect()
    }

    /// Records that the document now lives in `path` as `format`, holding `version` (a save
    /// or save as): it becomes clean and later saves go there.
    pub(crate) fn mark_saved(
        &mut self,
        path: PathBuf,
        format: SourceFormat,
        version: anchan_fs::Version,
    ) {
        self.path = Some(path);
        self.format = Some(format);
        self.dirty = false;
        self.version = Some(version);
    }

    /// The version of the document's file as last read or written, if known.
    pub(crate) fn version(&self) -> Option<&anchan_fs::Version> {
        self.version.as_ref()
    }

    /// Sets the version of the document's file as just read.
    pub(crate) fn set_version(&mut self, version: Option<anchan_fs::Version>) {
        self.version = version;
    }

    /// Replaces the selection. `snap.annot.select` checks the ids first.
    pub(crate) fn set_selection(&mut self, ids: Vec<AnnotationId>) {
        self.selection = ids;
    }

    /// What `snap.inspect` and every Snap edit return. See docs/commands.md, snap.
    pub fn to_json(&self) -> Value {
        let Some(doc) = &self.document else {
            return json!({ "open": false });
        };
        let img = doc.source().image();
        let crop = doc.crop();
        json!({
            "open": true,
            "width": img.width(),
            "height": img.height(),
            "path": self.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            "format": self.format.map(SourceFormat::as_str),
            "dirty": self.dirty,
            "rotation": doc.rotation().quarter_turns(),
            "crop": { "shot": crop.shot, "image": crop.image },
            "frame": doc.frame(),
            "annotations": doc.annotations(),
            "selection": self.selection(),
        })
    }
}

/// One step on the Doc undo stack.
#[derive(Debug)]
pub enum DocChange {
    /// The whole state swapped for another. `other` is the state to swap back in.
    Replace {
        /// The state the next undo or redo puts back.
        other: Box<SnapState>,
    },
    /// One op applied to the open document.
    Apply {
        /// The op the next undo or redo applies (an inverse, then the forward op again).
        op: Op,
        /// The dirty flag to put back with it.
        dirty: bool,
    },
}

impl DocChange {
    fn swap(&mut self, session: &mut Session) -> Result<(), CmdError> {
        match self {
            DocChange::Replace { other } => {
                std::mem::swap(session.snap_mut(), other.as_mut());
                Ok(())
            }
            DocChange::Apply { op, dirty } => {
                let state = session.snap_mut();
                let doc = state
                    .document
                    .as_mut()
                    .ok_or_else(|| Error::internal("the Snap document is gone"))?;
                *op = doc.apply(op.clone())?;
                state.selection.retain(|&id| doc.annotation(id).is_some());
                std::mem::swap(&mut state.dirty, dirty);
                Ok(())
            }
        }
    }
}

impl Change for DocChange {
    fn undo(&mut self, session: &mut Session) -> Result<(), CmdError> {
        self.swap(session)
    }

    fn redo(&mut self, session: &mut Session) -> Result<(), CmdError> {
        self.swap(session)
    }
}

/// Replaces the Snap state with `next` and records the change on the Doc stack.
pub(crate) fn replace(session: &mut Session, next: SnapState) {
    let before = std::mem::replace(session.snap_mut(), next);
    // A new document never reuses the old one's preview; drop its pixels now.
    session.snap_and_preview().1.clear();
    session.record(Box::new(DocChange::Replace {
        other: Box::new(before),
    }));
}

/// Applies `op` to the open document, marks it dirty and records the change on the Doc stack.
/// A refused op changes nothing.
pub(crate) fn apply(session: &mut Session, op: Op) -> Result<(), CmdError> {
    let state = session.snap_mut();
    let doc = state.document.as_mut().ok_or_else(no_document)?;
    let inverse = doc.apply(op)?;
    // Ids can be reused (a new annotation takes max + 1), so drop removed ones at once.
    state.selection.retain(|&id| doc.annotation(id).is_some());
    let dirty = std::mem::replace(&mut state.dirty, true);
    session.record(Box::new(DocChange::Apply { op: inverse, dirty }));
    Ok(())
}

/// Why a command that needs an open document is disabled.
const NO_DOCUMENT: &str = "No image is open";

fn no_document() -> Error {
    Disabled::new(NO_DOCUMENT).into()
}

/// `enabled` for commands that need an open document.
pub(crate) fn needs_document(session: &Session, _: &Value) -> Result<(), Disabled> {
    match session.snap().document() {
        Some(_) => Ok(()),
        None => Err(Disabled::new(NO_DOCUMENT)),
    }
}

// ---------------------------------------------------------------------------------------------
// Reading files.

/// The largest image file `snap.open` reads; `.anchan` files may be up to [`MAX_ANCHAN_BYTES`].
pub const MAX_IMAGE_BYTES: u64 = DEFAULT_READ_LIMIT;

/// Reads the file at `path` through `anchan-fs` and decodes it as PNG, JPEG, WebP or `.anchan`
/// (by its content, not its name).
///
/// Image files over [`MAX_IMAGE_BYTES`], `.anchan` files over [`MAX_ANCHAN_BYTES`] and images
/// over [`MAX_PIXELS`] fail with `bad_params` before any pixels are allocated; so does
/// anything that is not one of the four formats.
pub fn read_file(path: &Path) -> Result<(Document, SourceFormat), Error> {
    read_file_versioned(path).map(|(doc, format, _)| (doc, format))
}

/// [`read_file`], plus the [`anchan_fs::Version`] of the bytes it read, for a later save to
/// check against.
pub fn read_file_versioned(
    path: &Path,
) -> Result<(Document, SourceFormat, anchan_fs::Version), Error> {
    let limit = u64::try_from(MAX_ANCHAN_BYTES).unwrap_or(u64::MAX);
    let contents = anchan_fs::read_limited(path, limit)?;
    let (doc, format) = decode(&contents.bytes).map_err(|e| {
        Error::new(
            e.code,
            format!("cannot open {}: {}", path.display(), e.message),
        )
    })?;
    Ok((doc, format, contents.version))
}

/// Decodes file bytes, sniffing the format from the first bytes.
pub fn decode(bytes: &[u8]) -> Result<(Document, SourceFormat), Error> {
    let format =
        sniff(bytes).ok_or_else(|| Error::bad_params("not a PNG, JPEG, WebP or .anchan file"))?;
    let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if format != SourceFormat::Anchan && len > MAX_IMAGE_BYTES {
        return Err(Error::bad_params(format!(
            "an image file is at most {MAX_IMAGE_BYTES} bytes"
        )));
    }
    let doc = match format {
        SourceFormat::Png => Document::from_source(EmbeddedImage::from_png(bytes.to_vec())?),
        SourceFormat::Jpeg => Document::new(decode_jpeg(bytes)?)?,
        SourceFormat::Webp => Document::new(decode_webp(bytes)?)?,
        SourceFormat::Anchan => Document::from_anchan(bytes)?,
    };
    Ok((doc, format))
}

fn sniff(bytes: &[u8]) -> Option<SourceFormat> {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    if bytes.starts_with(PNG) {
        return Some(SourceFormat::Png);
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(SourceFormat::Jpeg);
    }
    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        return Some(SourceFormat::Webp);
    }
    let text = bytes.trim_ascii_start();
    if text.starts_with(b"{") {
        return Some(SourceFormat::Anchan);
    }
    None
}

/// Fails unless a `width` x `height` image fits [`MAX_PIXELS`].
fn check_size(width: u64, height: u64) -> Result<(), Error> {
    if width == 0 || height == 0 {
        return Err(Error::bad_params("the image is empty"));
    }
    if width.saturating_mul(height) > MAX_PIXELS {
        return Err(Error::bad_params(format!(
            "the image is {width} x {height}, over the {MAX_PIXELS} pixel limit"
        )));
    }
    Ok(())
}

fn decode_jpeg(bytes: &[u8]) -> Result<RgbaImage, Error> {
    use zune_core::bytestream::ZCursor;
    use zune_core::colorspace::ColorSpace;
    use zune_core::options::DecoderOptions;
    use zune_jpeg::JpegDecoder;

    let bad = |e: zune_jpeg::errors::DecodeErrors| Error::bad_params(format!("bad JPEG: {e:?}"));
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGBA)
        .set_max_width(usize::from(u16::MAX))
        .set_max_height(usize::from(u16::MAX));
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().map_err(bad)?;
    let (w, h) = decoder
        .dimensions()
        .ok_or_else(|| Error::bad_params("bad JPEG: no size"))?;
    let (w, h) = (to_u32(w)?, to_u32(h)?);
    check_size(u64::from(w), u64::from(h))?;
    let pixels = decoder.decode().map_err(bad)?;
    RgbaImage::new(w, h, pixels)
}

fn decode_webp(bytes: &[u8]) -> Result<RgbaImage, Error> {
    use image_webp::WebPDecoder;

    let bad = |e: image_webp::DecodingError| Error::bad_params(format!("bad WebP: {e}"));
    let mut decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(bad)?;
    let (w, h) = decoder.dimensions();
    check_size(u64::from(w), u64::from(h))?;
    let size = decoder
        .output_buffer_size()
        .ok_or_else(|| Error::bad_params("bad WebP: too large"))?;
    let mut buf = vec![0; size];
    decoder.read_image(&mut buf).map_err(bad)?;
    let pixels = if decoder.has_alpha() {
        buf
    } else {
        let mut rgba = Vec::with_capacity(buf.len() / 3 * 4);
        for px in buf.as_chunks::<3>().0 {
            rgba.extend_from_slice(px);
            rgba.push(0xFF);
        }
        rgba
    };
    RgbaImage::new(w, h, pixels)
}

fn to_u32(n: usize) -> Result<u32, Error> {
    u32::try_from(n).map_err(|_| Error::bad_params("the image is too large"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use anchan_core::Color;

    fn png(w: u32, h: u32) -> Vec<u8> {
        RgbaImage::filled(w, h, Color::WHITE)
            .unwrap()
            .to_png()
            .unwrap()
    }

    #[test]
    fn sniffs_by_content() {
        assert_eq!(sniff(&png(1, 1)), Some(SourceFormat::Png));
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(SourceFormat::Jpeg));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some(SourceFormat::Webp));
        assert_eq!(
            sniff(b"  {\"format\":\"anchan\"}"),
            Some(SourceFormat::Anchan)
        );
        assert_eq!(sniff(b"RIFF\0\0\0\0WAVE"), None);
        assert_eq!(sniff(b""), None);
    }

    #[test]
    fn png_keeps_its_bytes() {
        let bytes = png(3, 2);
        let (doc, f) = decode(&bytes).unwrap();
        assert_eq!(f, SourceFormat::Png);
        assert_eq!(doc.source().png(), bytes.as_slice());
    }

    #[test]
    fn hostile_bytes_fail_cleanly() {
        for bytes in [
            &b"\xFF\xD8\xFF\xE0garbage"[..],
            b"RIFF\x04\0\0\0WEBP",
            b"RIFF\xff\xff\xff\xffWEBPVP8L\0\0\0\0",
            b"{not json",
            b"\x89PNG\r\n\x1a\nbroken",
            b"hello",
        ] {
            let err = decode(bytes).unwrap_err();
            assert_eq!(err.code, anchan_core::ErrorCode::BadParams, "{bytes:?}");
        }
    }

    #[test]
    fn size_check_refuses_empty_and_huge() {
        assert!(check_size(0, 5).is_err());
        assert!(check_size(65_535, 65_535).is_err());
        assert!(check_size(16_384, 16_384).is_ok());
    }
}
