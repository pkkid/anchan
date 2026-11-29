//! Integration tests for shade-platform: the Fixture backend through the `Platform` handle.

use std::path::PathBuf;

use shade_core::{Color, ErrorCode, PixelRect, ScaleFactor};
use shade_platform::{
    CaptureMode, CaptureRequest, ClipboardData, Fixture, Notification, Platform, RgbaImage,
    Shortcut, TrayItem, TrayMenu,
};

#[cfg(test)]
/// A 4x2 screen where pixel (x, y) is `[x, y, 0, 255]`.
fn screen() -> RgbaImage {
    let mut px = Vec::new();
    for y in 0..2u8 {
        for x in 0..4u8 {
            px.extend([x, y, 0, 255]);
        }
    }
    RgbaImage::new(4, 2, px).unwrap()
}

fn req(mode: CaptureMode) -> CaptureRequest {
    CaptureRequest {
        mode,
        pointer: false,
    }
}

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("shade-m1.12-{}-{name}", std::process::id()))
}

#[test]
fn without_a_screen_capture_and_pick_are_unsupported() {
    let mut p = Platform::default();
    assert_eq!(p.name(), "fixture");
    let err = p.screen().capture(req(CaptureMode::Screen)).unwrap_err();
    assert_eq!(err.code, ErrorCode::Unsupported);
    assert!(err.message.contains("--screen"), "{}", err.message);
    assert_eq!(p.sampler().pick().unwrap_err().code, ErrorCode::Unsupported);
}

#[test]
fn capture_serves_the_screen_and_scripted_selections() {
    let fx = Fixture::with_screen(screen());
    fx.set_scale(ScaleFactor::new(2.0).unwrap());
    let mut p = Platform::fixture(&fx);
    let shot = p.screen().capture(req(CaptureMode::Screen)).unwrap();
    assert_eq!(shot.image, screen());
    assert_eq!(shot.scale.get(), 2.0);
    // Area and window default to the whole screen.
    assert_eq!(
        p.screen().capture(req(CaptureMode::Area)).unwrap().image,
        screen()
    );
    let rect = |x, y, width, height| PixelRect {
        x,
        y,
        width,
        height,
    };
    fx.set_area(Some(rect(1, 1, 2, 1)));
    fx.set_window(Some(rect(3, 0, 1, 2)));
    let area = p.screen().capture(req(CaptureMode::Area)).unwrap().image;
    assert_eq!(area.pixels(), &[1, 1, 0, 255, 2, 1, 0, 255]);
    let window = p.screen().capture(req(CaptureMode::Window)).unwrap().image;
    assert_eq!((window.width(), window.height()), (1, 2));
    fx.set_area(Some(rect(10, 10, 1, 1)));
    let err = p.screen().capture(req(CaptureMode::Area)).unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
}

#[test]
fn pick_reads_the_pixel_under_the_pointer() {
    let fx = Fixture::with_screen(screen());
    let mut p = Platform::fixture(&fx);
    fx.set_pointer(3, 1);
    assert_eq!(p.sampler().pick().unwrap(), Color::from_rgba8(3, 1, 0, 255));
    fx.set_pointer(4, 0);
    assert_eq!(p.sampler().pick().unwrap_err().code, ErrorCode::Cancelled);
}

#[test]
fn screen_loads_from_a_png_file() {
    let path = scratch("screen.png");
    std::fs::write(&path, screen().to_png().unwrap()).unwrap();
    let fx = Fixture::from_screen_file(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let shot = Platform::fixture(&fx)
        .screen()
        .capture(req(CaptureMode::Screen))
        .unwrap();
    assert_eq!(shot.image, screen());

    let missing = Fixture::from_screen_file(&scratch("missing.png")).unwrap_err();
    assert_eq!(missing.code, ErrorCode::Io);
    let junk = scratch("junk.png");
    std::fs::write(&junk, b"not a png").unwrap();
    let err = Fixture::from_screen_file(&junk).unwrap_err();
    std::fs::remove_file(&junk).unwrap();
    assert_eq!(err.code, ErrorCode::BadParams);
    assert!(err.message.contains("junk.png"), "{}", err.message);
}

#[test]
fn clipboard_is_shared_with_the_fixture_handle() {
    let fx = Fixture::new();
    let mut p = Platform::fixture(&fx);
    assert_eq!(p.clipboard().read().unwrap(), None);
    p.clipboard()
        .write(ClipboardData::Text("#ff0000".into()))
        .unwrap();
    assert_eq!(fx.clipboard(), Some(ClipboardData::Text("#ff0000".into())));
    fx.set_clipboard(Some(ClipboardData::Image(screen())));
    assert_eq!(
        p.clipboard().read().unwrap(),
        Some(ClipboardData::Image(screen()))
    );
    let files = ClipboardData::Files(vec![PathBuf::from("/tmp/a.png")]);
    p.clipboard().write(files.clone()).unwrap();
    assert_eq!(fx.clipboard(), Some(files));
}

#[test]
fn shortcuts_bind_press_and_unbind() {
    let fx = Fixture::new();
    let mut p = Platform::fixture(&fx);
    let bind = |command: &str, accel: &str| Shortcut {
        command: command.into(),
        accel: accel.into(),
    };
    p.shortcuts()
        .bind(bind("snap.capture", "<Super>s"))
        .unwrap();
    p.shortcuts().bind(bind("pick.sample", "<Super>p")).unwrap();
    // Rebinding a command replaces its old accelerator.
    p.shortcuts().bind(bind("snap.capture", "Print")).unwrap();
    assert_eq!(p.shortcuts().bindings().len(), 2);
    // One accelerator runs one command.
    let clash = p.shortcuts().bind(bind("app.quit", "Print")).unwrap_err();
    assert_eq!(clash.code, ErrorCode::BadParams);
    assert_eq!(p.shortcuts().bindings().len(), 2);
    assert!(!fx.press("<Super>s"));
    assert!(fx.press("Print"));
    assert!(fx.press("<Super>p"));
    assert_eq!(
        p.shortcuts().take_activations(),
        ["snap.capture", "pick.sample"]
    );
    assert!(p.shortcuts().take_activations().is_empty());
    p.shortcuts().unbind("pick.sample").unwrap();
    p.shortcuts().unbind("pick.sample").unwrap();
    assert!(!fx.press("<Super>p"));
}

#[test]
fn tray_shows_menus_and_reports_clicks() {
    let fx = Fixture::new();
    let mut p = Platform::fixture(&fx);
    assert!(!fx.click_tray("snap.capture"));
    let menu = TrayMenu {
        tooltip: "Shade".into(),
        items: vec![TrayItem {
            command: "snap.capture".into(),
            label: "Take screenshot".into(),
        }],
    };
    p.tray().show(menu.clone()).unwrap();
    assert_eq!(fx.tray(), Some(menu));
    assert!(fx.click_tray("snap.capture"));
    assert!(!fx.click_tray("app.quit"));
    assert_eq!(p.tray().take_clicks(), ["snap.capture"]);
    p.tray().hide().unwrap();
    p.tray().hide().unwrap();
    assert_eq!(fx.tray(), None);
}

#[test]
fn notifier_records_notifications() {
    let fx = Fixture::new();
    let mut p = Platform::fixture(&fx);
    let n = Notification {
        title: "Saved".into(),
        body: "shot.png".into(),
    };
    p.notifier().notify(n.clone()).unwrap();
    assert_eq!(fx.notifications(), [n]);
}

#[test]
fn platform_is_send() {
    fn send<T: Send>() {}
    send::<Platform>();
    send::<Fixture>();
}
