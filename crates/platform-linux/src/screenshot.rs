//! [`PortalScreen`]: [`ScreenSource`] on the Screenshot portal.
//!
//! `Screen` asks for a non-interactive capture: on GNOME, one image of the whole desktop
//! (`WaylandMonitors` says which pixels belong to which monitor). `Area` and `Window` ask for
//! an interactive one, where GNOME's own screenshot UI lets the user pick the area or window.
//! The app with a window never asks for `Area`: it draws its own selector over a `Screen`
//! capture. The portal saves a PNG and answers its `file://` URI; that file is read through
//! `anchan-fs` with a size cap, then decoded.
//!
//! The portal does not say which scale the screen runs at, so a screenshot carries the scale
//! set with [`PortalScreen::set_scale`], 1 until set.

use std::path::PathBuf;

use anchan_core::image::MAX_PIXELS;
use anchan_core::{Error, ErrorCode, ScaleFactor};
use anchan_platform::{CaptureMode, CaptureRequest, RgbaImage, ScreenSource, Screenshot};

use crate::portal::{DesktopPortal, Parent, PortalBackend, ScreenshotCall};
use crate::uri;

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
    let contents = anchan_fs::read_limited(&path, limit)?;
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
    uri::local_path(uri).ok_or_else(|| {
        Error::new(
            ErrorCode::Io,
            format!("the portal answered `{uri}`, not a local file"),
        )
    })
}
