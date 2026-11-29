//! The session's platform handle: commands reach the desktop only through it, and a test
//! scripts and inspects the Fixture behind it.

use shade_core::ErrorCode;
use shade_engine::Session;
use shade_platform::{CaptureMode, CaptureRequest, ClipboardData, Fixture, Platform, RgbaImage};

const SCREEN: CaptureRequest = CaptureRequest {
    mode: CaptureMode::Screen,
    pointer: false,
};

#[test]
fn a_new_session_has_a_fixture_without_a_screen() {
    let mut s = Session::new().unwrap();
    assert_eq!(s.platform().name(), "fixture");
    let err = s.platform().screen().capture(SCREEN).unwrap_err();
    assert_eq!(err.code, ErrorCode::Unsupported);
}

#[test]
fn the_session_uses_the_fixture_screen_and_clipboard() {
    let img = RgbaImage::new(1, 1, vec![9, 8, 7, 255]).unwrap();
    let fx = Fixture::with_screen(img.clone());
    let mut s = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    let shot = s.platform().screen().capture(SCREEN).unwrap();
    assert_eq!(shot.image, img);
    s.platform()
        .clipboard()
        .write(ClipboardData::Image(shot.image))
        .unwrap();
    assert_eq!(fx.clipboard(), Some(ClipboardData::Image(img)));
    fx.set_clipboard(Some(ClipboardData::Text("hello".into())));
    assert_eq!(
        s.platform().clipboard().read().unwrap(),
        Some(ClipboardData::Text("hello".into()))
    );
}
