//! `PortalScreen` over a fake `PortalBackend`: the call Shade builds, the file it reads back,
//! the size cap, and the error codes. Also `Parent` and the `Failure` mapping, which every
//! portal service shares.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use shade_core::{Error, ErrorCode, ScaleFactor};
use shade_fs::testing::TempDir;
use shade_platform::{CaptureMode, CaptureRequest, RgbaImage, ScreenSource};
use shade_platform_linux::screenshot::{MAX_FILE_BYTES, load, path_of};
use shade_platform_linux::{
    Failure, Parent, PickColorCall, PortalBackend, PortalScreen, ScreenshotCall,
};

/// A portal that answers from a script and records every call. Clones share state.
#[derive(Debug, Clone, Default)]
pub struct Fake {
    state: Arc<Mutex<State>>,
}

#[derive(Debug, Default)]
pub struct State {
    pub screenshot: Option<Result<String, Failure>>,
    pub color: Option<Result<[f64; 3], Failure>>,
    pub screenshot_calls: Vec<ScreenshotCall>,
    pub color_calls: Vec<PickColorCall>,
}

impl Fake {
    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn answering_uri(uri: &str) -> Fake {
        let f = Fake::default();
        f.lock().screenshot = Some(Ok(uri.to_string()));
        f
    }

    pub fn answering_color(rgb: [f64; 3]) -> Fake {
        let f = Fake::default();
        f.lock().color = Some(Ok(rgb));
        f
    }

    pub fn failing(failure: Failure) -> Fake {
        let f = Fake::default();
        f.lock().screenshot = Some(Err(failure.clone()));
        f.lock().color = Some(Err(failure));
        f
    }
}

impl PortalBackend for Fake {
    fn screenshot(&mut self, call: &ScreenshotCall) -> Result<String, Failure> {
        let mut s = self.lock();
        s.screenshot_calls.push(call.clone());
        s.screenshot
            .clone()
            .unwrap_or(Err(Failure::Missing("fake has no screenshot".into())))
    }

    fn pick_color(&mut self, call: &PickColorCall) -> Result<[f64; 3], Failure> {
        let mut s = self.lock();
        s.color_calls.push(call.clone());
        s.color
            .clone()
            .unwrap_or(Err(Failure::Missing("fake has no color".into())))
    }
}

/// The three failures the portal services must tell apart, with the code each maps to.
pub fn failures() -> [(Failure, ErrorCode); 4] {
    [
        (Failure::Cancelled, ErrorCode::Cancelled),
        (Failure::Refused("no".into()), ErrorCode::PermissionDenied),
        (Failure::Missing("no portal".into()), ErrorCode::Unsupported),
        (Failure::Bus("dropped".into()), ErrorCode::Io),
    ]
}

/// A 3x2 image with a distinct color per pixel.
fn sample() -> Result<RgbaImage, Error> {
    let mut px = Vec::new();
    for i in 0..6u8 {
        px.extend_from_slice(&[i * 40, 255 - i * 40, i * 7, 255]);
    }
    RgbaImage::new(3, 2, px)
}

/// Writes `bytes` to a file with a space and a `%` in its name and returns its `file://` URI,
/// escaped the way a portal escapes it.
fn saved(dir: &TempDir, bytes: &[u8]) -> std::io::Result<String> {
    let path = dir.path().join("Shot M2.7 100%.png");
    std::fs::write(&path, bytes)?;
    Ok(uri_of(&path))
}

fn uri_of(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut uri = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            uri.push(char::from(b));
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    uri
}

fn request(mode: CaptureMode, pointer: bool) -> CaptureRequest {
    CaptureRequest { mode, pointer }
}

#[test]
fn a_screenshot_decodes_to_the_portal_files_pixels_and_the_set_scale() {
    let dir = TempDir::new("m2.7-shot").unwrap();
    let image = sample().unwrap();
    let fake = Fake::answering_uri(&saved(&dir, &image.to_png().unwrap()).unwrap());
    let mut screen = PortalScreen::new(fake);
    screen.set_scale(ScaleFactor::new(2.0).unwrap());

    let shot = screen.capture(request(CaptureMode::Screen, false)).unwrap();
    assert_eq!(shot.image, image);
    assert_eq!(shot.image.pixel(2, 1), image.pixel(2, 1));
    assert_eq!(shot.scale, ScaleFactor::new(2.0).unwrap());
}

#[test]
fn the_scale_is_one_until_set() {
    let dir = TempDir::new("m2.7-scale").unwrap();
    let fake = Fake::answering_uri(&saved(&dir, &sample().unwrap().to_png().unwrap()).unwrap());
    let shot = PortalScreen::new(fake)
        .capture(request(CaptureMode::Screen, false))
        .unwrap();
    assert_eq!(shot.scale, ScaleFactor::ONE);
}

#[test]
fn screen_is_non_interactive_and_area_and_window_are_interactive() {
    let dir = TempDir::new("m2.7-modes").unwrap();
    let fake = Fake::answering_uri(&saved(&dir, &sample().unwrap().to_png().unwrap()).unwrap());
    let mut screen = PortalScreen::new(fake.clone());
    screen.set_parent(Some(Parent::X11(0x2a00007)));
    screen.capture(request(CaptureMode::Screen, false)).unwrap();
    screen.capture(request(CaptureMode::Area, true)).unwrap();
    screen.capture(request(CaptureMode::Window, false)).unwrap();

    let calls = fake.lock().screenshot_calls.clone();
    let summary: Vec<(bool, bool, bool)> = calls
        .iter()
        .map(|c| (c.interactive, c.pointer, c.modal))
        .collect();
    assert_eq!(
        summary,
        [
            (false, false, true),
            (true, true, true),
            (true, false, true)
        ]
    );
    assert!(
        calls
            .iter()
            .all(|c| c.parent == Some(Parent::X11(0x2a00007)))
    );
}

#[test]
fn cancel_denial_and_a_missing_portal_map_to_their_codes() {
    for (failure, code) in failures() {
        let mut screen = PortalScreen::new(Fake::failing(failure.clone()));
        let err = screen
            .capture(request(CaptureMode::Area, false))
            .unwrap_err();
        assert_eq!(err.code, code, "{failure:?}");
        assert_eq!(Error::from(failure).code, code);
    }
}

#[test]
fn a_file_over_the_cap_is_bad_params_and_not_read_whole() {
    let dir = TempDir::new("m2.7-cap").unwrap();
    let png = sample().unwrap().to_png().unwrap();
    let fake = Fake::answering_uri(&saved(&dir, &png).unwrap());
    let limit = u64::try_from(png.len()).unwrap() - 1;
    let err = PortalScreen::new(fake)
        .with_limit(limit)
        .capture(request(CaptureMode::Screen, false))
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::BadParams, "{err}");

    // At exactly the cap it reads.
    let fake = Fake::answering_uri(&saved(&dir, &png).unwrap());
    let limit = u64::try_from(png.len()).unwrap();
    assert!(
        PortalScreen::new(fake)
            .with_limit(limit)
            .capture(request(CaptureMode::Screen, false))
            .is_ok()
    );
}

#[test]
fn a_huge_sparse_file_is_refused_after_reading_only_the_cap() {
    let dir = TempDir::new("m2.7-huge").unwrap();
    let path = dir.path().join("huge.png");
    let file = std::fs::File::create(&path).unwrap();
    // Sparse: takes no disk, but is far over the cap. `load` stops at the cap plus one byte.
    file.set_len(MAX_FILE_BYTES * 4).unwrap();
    drop(file);
    let err = load(&uri_of(&path), 1 << 10, ScaleFactor::ONE).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadParams);
}

#[test]
fn a_file_that_is_not_a_png_or_is_gone_fails_cleanly() {
    let dir = TempDir::new("m2.7-bad").unwrap();
    let uri = saved(&dir, b"not a png at all").unwrap();
    let err = load(&uri, MAX_FILE_BYTES, ScaleFactor::ONE).unwrap_err();
    assert_eq!(err.code, ErrorCode::Io, "{err}");

    let gone = uri_of(&dir.path().join("gone.png"));
    let err = load(&gone, MAX_FILE_BYTES, ScaleFactor::ONE).unwrap_err();
    assert!(
        matches!(err.code, ErrorCode::Io | ErrorCode::NotFound),
        "{err}"
    );
}

#[test]
fn file_uris_decode_to_local_paths() {
    assert_eq!(
        path_of("file:///home/me/Pictures/Screenshot%20from%202026.png").unwrap(),
        Path::new("/home/me/Pictures/Screenshot from 2026.png")
    );
    assert_eq!(
        path_of("file://localhost/tmp/a%2Fb.png").unwrap(),
        Path::new("/tmp/a/b.png")
    );
    for bad in [
        "https://example.com/a.png",
        "file://otherhost/a.png",
        "file:///tmp/%zz.png",
        "file:///tmp/%4",
        "file:///tmp/nul%00.png",
        "/tmp/plain.png",
    ] {
        assert_eq!(path_of(bad).unwrap_err().code, ErrorCode::Io, "{bad}");
    }
}

#[test]
fn parent_handles_parse_and_print_in_portal_form() {
    assert_eq!(
        Parent::parse("x11:2a00007").unwrap(),
        Parent::X11(0x2a00007)
    );
    assert_eq!(Parent::parse("x11:0x1F").unwrap(), Parent::X11(0x1f));
    assert_eq!(
        Parent::parse("wayland:abc-123").unwrap(),
        Parent::Wayland("abc-123".into())
    );
    assert_eq!(Parent::X11(0x2a00007).to_string(), "x11:2a00007");
    assert_eq!(Parent::Wayland("h".into()).to_string(), "wayland:h");
    for bad in ["", "x11:", "x11:zz", "wayland:", "win32:1"] {
        assert_eq!(
            Parent::parse(bad).unwrap_err().code,
            ErrorCode::BadParams,
            "{bad}"
        );
    }
}

#[test]
fn the_linux_platform_builds_without_touching_the_desktop() {
    let mut platform = shade_platform_linux::platform();
    assert_eq!(platform.name(), "linux");
    // Services not built yet are fixtures: they answer without a desktop.
    assert!(platform.shortcuts().bindings().is_empty());
}
