//! [`PortalScreen`]: [`ScreenSource`] on the Screenshot portal.
//!
//! `Screen` asks for a non-interactive capture of the whole screen: on GNOME, one image of
//! every monitor (`WaylandMonitors` says which pixels are which). `Area` and `Window`
//! ask for an interactive one: GNOME shows its own screenshot UI, where the user picks the
//! area or window. (With a window, Shade's area capture uses its own selector over a `Screen`
//! capture instead.) The portal saves a PNG and answers its `file://` URI; that file is read through
//! `shade-fs` with a size cap, then decoded.
//!
//! The portal does not say which scale the screen runs at, so the scale comes from
//! [`PortalScreen::set_scale`] (the UI knows its monitor's scale), 1 until set.

use std::path::PathBuf;

use shade_core::image::MAX_PIXELS;
use shade_core::{Error, ErrorCode, ScaleFactor};
use shade_platform::{CaptureMode, CaptureRequest, RgbaImage, ScreenSource, Screenshot};

use crate::portal::{DesktopPortal, Parent, PortalBackend, ScreenshotCall};

/// The largest screenshot file read: a [`MAX_PIXELS`] image stored raw, plus 1 MiB. A PNG is
/// smaller than its raw pixels except in contrived cases.
pub const MAX_FILE_BYTES: u64 = MAX_PIXELS * 4 + (1 << 20);

/// [`ScreenSource`] over a [`PortalBackend`].
#[derive(Debug, Clone)]
pub struct PortalScreen<B: PortalBackend> {
    backend: B,
    parent: Option<Parent>,
    scale: ScaleFactor,
    limit: u64,
}

/// The real screen source.
pub type LinuxScreen = PortalScreen<DesktopPortal>;

impl Default for PortalScreen<DesktopPortal> {
    fn default() -> Self {
        PortalScreen::new(DesktopPortal)
    }
}

impl<B: PortalBackend> PortalScreen<B> {
    /// A screen source over `backend`, with no parent window, scale 1 and the
    /// [`MAX_FILE_BYTES`] cap.
    pub fn new(backend: B) -> PortalScreen<B> {
        PortalScreen {
            backend,
            parent: None,
            scale: ScaleFactor::ONE,
            limit: MAX_FILE_BYTES,
        }
    }

    /// The window the portal dialog belongs to.
    pub fn set_parent(&mut self, parent: Option<Parent>) {
        self.parent = parent;
    }

    /// The scale factor reported with each screenshot.
    pub fn set_scale(&mut self, scale: ScaleFactor) {
        self.scale = scale;
    }

    /// Lowers (or raises) the file size cap, in bytes.
    pub fn with_limit(mut self, limit: u64) -> PortalScreen<B> {
        self.limit = limit;
        self
    }

    /// The backend, to inspect a fake.
    pub fn backend(&self) -> &B {
        &self.backend
    }

    /// The portal call for `request`.
    pub fn call_for(&self, request: CaptureRequest) -> ScreenshotCall {
        ScreenshotCall {
            interactive: !matches!(request.mode, CaptureMode::Screen),
            modal: true,
            pointer: request.pointer,
            parent: self.parent.clone(),
        }
    }
}

impl<B: PortalBackend> ScreenSource for PortalScreen<B> {
    fn capture(&mut self, request: CaptureRequest) -> Result<Screenshot, Error> {
        let call = self.call_for(request);
        let uri = self.backend.screenshot(&call)?;
        load(&uri, self.limit, self.scale)
    }
}

/// Reads the screenshot the portal saved at `uri`: at most `limit` bytes (more is
/// `bad_params`, and only `limit + 1` bytes are read), decoded as PNG (a file that is not one
/// is `io`).
pub fn load(uri: &str, limit: u64, scale: ScaleFactor) -> Result<Screenshot, Error> {
    let path = path_of(uri)?;
    let contents = shade_fs::read_limited(&path, limit)?;
    let image = RgbaImage::from_png(&contents.bytes).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!(
                "the portal's screenshot {} is not a usable PNG: {}",
                path.display(),
                e.message
            ),
        )
    })?;
    Ok(Screenshot { image, scale })
}

/// The local path of a `file://` URI, with `%XX` escapes decoded. Any other URI is `io`: the
/// portal promised a local file and did not give one.
pub fn path_of(uri: &str) -> Result<PathBuf, Error> {
    let not_local = || {
        Error::new(
            ErrorCode::Io,
            format!("the portal answered `{uri}`, not a local file"),
        )
    };
    let rest = uri.strip_prefix("file://").ok_or_else(not_local)?;
    // `file://localhost/path` and `file:///path` are both local.
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return Err(not_local());
    }
    let bytes = percent_decode(rest.as_bytes()).ok_or_else(not_local)?;
    Ok(path_from_bytes(bytes))
}

fn percent_decode(input: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len());
    let mut it = input.iter();
    while let Some(&b) = it.next() {
        if b == b'%' {
            let hi = hex(*it.next()?)?;
            let lo = hex(*it.next()?)?;
            out.push(hi << 4 | lo);
        } else {
            out.push(b);
        }
    }
    // A NUL cannot be in a path.
    (!out.contains(&0)).then_some(out)
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(unix)]
fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    PathBuf::from(std::ffi::OsString::from_vec(bytes))
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(&bytes).into_owned())
}
