//! Integration tests for anchan-platform: the Fixture backend through the `Platform` handle.

use std::path::PathBuf;

use anchan_core::{Color, ErrorCode, PixelRect, ScaleFactor};
use anchan_platform::raw_window_handle;
use anchan_platform::{
    CaptureMode, CaptureRequest, ClipboardData, ColorScheme, FileFilter, FileRequest, Fixture,
    InstanceRequest, Monitor, Notification, Platform, RegionRect, RgbaImage, Role, Service,
    Shortcut, TrayItem, TrayMenu,
};

/// A 4x2 screen where pixel (x, y) is `[x, y, 0, 255]`. (`cfg(test)` lets clippy allow its
/// `unwrap`, as in a test.)
#[cfg(test)]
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
    std::env::temp_dir().join(format!("anchan-m1.12-{}-{name}", std::process::id()))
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
        tooltip: "Anchan".into(),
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

#[test]
fn appearance_reports_the_scripted_scheme_and_accent() {
    let fx = Fixture::new();
    let mut p = Platform::fixture(&fx);
    assert_eq!(
        p.appearance().color_scheme().unwrap(),
        ColorScheme::NoPreference
    );
    assert_eq!(p.appearance().accent().unwrap(), None);
    let blue = Color::from_rgba8(53, 132, 228, 255);
    fx.set_appearance(ColorScheme::Dark, Some(blue));
    assert_eq!(p.appearance().color_scheme().unwrap(), ColorScheme::Dark);
    assert_eq!(p.appearance().accent().unwrap(), Some(blue));
}

fn file_request() -> FileRequest {
    FileRequest {
        title: "Export palette".into(),
        filters: vec![FileFilter {
            name: "GIMP palette".into(),
            patterns: vec!["*.gpl".into()],
        }],
        suggested_name: Some("Blues.gpl".into()),
    }
}

#[test]
fn file_chooser_answers_the_scripted_path_or_cancelled() {
    let fx = Fixture::new();
    let mut p = Platform::fixture(&fx);
    // Nothing scripted: the user dismissed the dialog.
    let err = p.files().open(file_request()).unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    let path = PathBuf::from("/home/me/Blues.gpl");
    fx.set_chosen_file(Some(path.clone()));
    assert_eq!(p.files().save(file_request()).unwrap(), path);
    assert_eq!(p.files().open(FileRequest::default()).unwrap(), path);
    assert_eq!(
        fx.file_requests(),
        [file_request(), file_request(), FileRequest::default()]
    );
}

#[test]
fn fail_next_scripts_one_failure_per_call() {
    let fx = Fixture::with_screen(screen());
    fx.set_chosen_file(Some(PathBuf::from("/tmp/x.png")));
    let mut p = Platform::fixture(&fx);
    fx.fail_next(Service::Screen, ErrorCode::Cancelled);
    fx.fail_next(Service::Sampler, ErrorCode::Cancelled);
    fx.fail_next(Service::Files, ErrorCode::Cancelled);
    fx.fail_next(Service::Files, ErrorCode::PermissionDenied);
    let err = p.screen().capture(req(CaptureMode::Area)).unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert!(err.message.contains("scripted"), "{}", err.message);
    assert_eq!(p.sampler().pick().unwrap_err().code, ErrorCode::Cancelled);
    assert_eq!(
        p.files().open(file_request()).unwrap_err().code,
        ErrorCode::Cancelled
    );
    assert_eq!(
        p.files().save(file_request()).unwrap_err().code,
        ErrorCode::PermissionDenied
    );
    // Each failure fires once; then the services work again.
    assert!(p.screen().capture(req(CaptureMode::Area)).is_ok());
    assert!(p.sampler().pick().is_ok());
    assert!(p.files().open(file_request()).is_ok());
    // Scripted requests that failed are not recorded as shown dialogs.
    assert_eq!(fx.file_requests().len(), 1);
}

#[test]
fn fail_next_covers_every_service() {
    let fx = Fixture::new();
    let mut p = Platform::fixture(&fx);
    let code = ErrorCode::PermissionDenied;
    for service in [
        Service::Clipboard,
        Service::Clipboard,
        Service::Shortcuts,
        Service::Shortcuts,
        Service::Tray,
        Service::Tray,
        Service::Notifier,
        Service::Appearance,
        Service::Appearance,
        Service::Instance,
        Service::Instance,
    ] {
        fx.fail_next(service, code);
    }
    let shortcut = Shortcut {
        command: "pick.sample".into(),
        accel: "<Super>p".into(),
    };
    let note = Notification {
        title: "t".into(),
        body: "b".into(),
    };
    let request = InstanceRequest {
        id: "app.about".into(),
        params: "{}".into(),
    };
    assert_eq!(p.clipboard().read().unwrap_err().code, code);
    let text = ClipboardData::Text("x".into());
    assert_eq!(p.clipboard().write(text).unwrap_err().code, code);
    assert_eq!(p.shortcuts().bind(shortcut).unwrap_err().code, code);
    assert_eq!(p.shortcuts().unbind("pick.sample").unwrap_err().code, code);
    assert_eq!(p.tray().show(TrayMenu::default()).unwrap_err().code, code);
    assert_eq!(p.tray().hide().unwrap_err().code, code);
    assert_eq!(p.notifier().notify(note).unwrap_err().code, code);
    assert_eq!(p.appearance().color_scheme().unwrap_err().code, code);
    assert_eq!(p.appearance().accent().unwrap_err().code, code);
    assert_eq!(p.instance().acquire().unwrap_err().code, code);
    assert_eq!(p.instance().forward(request).unwrap_err().code, code);
    // A failed forward queued nothing.
    assert!(p.instance().take_requests().is_empty());
    assert!(p.clipboard().read().is_ok());
    assert_eq!(fx.notifications(), []);
}

#[test]
fn the_first_instance_is_primary_and_later_ones_forward_to_it() {
    let fx = Fixture::new();
    let mut primary = Platform::fixture(&fx);
    let mut second = Platform::fixture(&fx);
    assert_eq!(primary.instance().acquire().unwrap(), Role::Primary);
    assert_eq!(second.instance().acquire().unwrap(), Role::Secondary);
    assert!(primary.instance().take_requests().is_empty());

    let request = InstanceRequest {
        id: "pick.sample".into(),
        params: r#"{"multi":false}"#.into(),
    };
    let sent = request.clone();
    let waiting = std::thread::spawn(move || second.instance().forward(sent));
    // The primary's frame loop: take queued requests and answer each.
    let incoming = loop {
        let mut taken = primary.instance().take_requests();
        if let Some(one) = taken.pop() {
            assert!(taken.is_empty());
            break one;
        }
        std::thread::yield_now();
    };
    assert_eq!(incoming.request, request);
    incoming.reply(r#"{"ok":true,"result":{}}"#.into());
    let envelope = waiting.join().unwrap().unwrap();
    assert_eq!(envelope, r#"{"ok":true,"result":{}}"#);
}

#[test]
fn a_request_dropped_unanswered_fails_the_forward_with_io() {
    let fx = Fixture::new();
    fx.set_other_instance(true);
    let mut p = Platform::fixture(&fx);
    assert_eq!(p.instance().acquire().unwrap(), Role::Secondary);
    let mut other = Platform::fixture(&fx);
    let waiting = std::thread::spawn(move || {
        other.instance().forward(InstanceRequest {
            id: "app.quit".into(),
            params: "{}".into(),
        })
    });
    loop {
        let taken = p.instance().take_requests();
        if !taken.is_empty() {
            drop(taken);
            break;
        }
        std::thread::yield_now();
    }
    let err = waiting.join().unwrap().unwrap_err();
    assert_eq!(err.code, ErrorCode::Io);
}

#[test]
fn the_launcher_answers_the_scripted_output_and_records_its_calls() {
    let fx = Fixture::new();
    let mut p = Platform::fixture(&fx);
    let file = PathBuf::from("/tmp/shot.png");
    // A plain headless session runs nothing.
    let err = p
        .launcher()
        .run_command("upload \"$1\"", &file)
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Unsupported);
    fx.set_command_output(Some("https://example.com/a.png\n".into()));
    assert_eq!(
        p.launcher().run_command("upload \"$1\"", &file).unwrap(),
        "https://example.com/a.png\n"
    );
    assert_eq!(
        fx.commands(),
        [
            ("upload \"$1\"".to_string(), file.clone()),
            ("upload \"$1\"".to_string(), file.clone())
        ]
    );
    p.launcher().open_with(&file).unwrap();
    assert_eq!(fx.opened(), std::slice::from_ref(&file));

    // A dismissed app chooser and a failed command come back as scripted, recording nothing.
    fx.fail_next(Service::Launcher, ErrorCode::Cancelled);
    fx.fail_next(Service::Launcher, ErrorCode::Io);
    assert_eq!(
        p.launcher().open_with(&file).unwrap_err().code,
        ErrorCode::Cancelled
    );
    assert_eq!(
        p.launcher().run_command("false", &file).unwrap_err().code,
        ErrorCode::Io
    );
    assert_eq!(fx.opened().len(), 1);
    assert_eq!(fx.commands().len(), 2);
}

#[test]
fn a_platform_built_from_services_has_a_launcher_that_runs_nothing() {
    let fx = Fixture::new();
    fx.set_command_output(Some("from the fixture".into()));
    // `Platform::new` does not share the services' fixture for the launcher.
    let mut p = Platform::new(
        "custom",
        anchan_platform::Services {
            screen: Box::new(fx.clone()),
            sampler: Box::new(fx.clone()),
            clipboard: Box::new(fx.clone()),
            shortcuts: Box::new(fx.clone()),
            tray: Box::new(fx.clone()),
            notifier: Box::new(fx.clone()),
            appearance: Box::new(fx.clone()),
            files: Box::new(fx.clone()),
            instance: Box::new(fx.clone()),
        },
    );
    let file = PathBuf::from("/tmp/shot.png");
    assert_eq!(
        p.launcher().run_command("x", &file).unwrap_err().code,
        ErrorCode::Unsupported
    );
    let mut p = p.with_launcher(Box::new(fx.clone()));
    assert_eq!(
        p.launcher().run_command("x", &file).unwrap(),
        "from the fixture"
    );
}

#[test]
fn snap_area_and_window_captures_with_the_pointer_survive_a_cancel_mid_selection() {
    let fx = Fixture::with_screen(screen());
    let mut p = Platform::fixture(&fx);
    for mode in [CaptureMode::Area, CaptureMode::Window] {
        let request = CaptureRequest {
            mode,
            pointer: true,
        };
        // The user presses Escape halfway through the selection.
        fx.fail_next(Service::Screen, ErrorCode::Cancelled);
        let err = p.screen().capture(request).unwrap_err();
        assert_eq!(err.code, ErrorCode::Cancelled, "{mode:?}");
        // The next capture is unaffected and still takes the pointer request.
        assert_eq!(p.screen().capture(request).unwrap().image, screen());
    }
    // A selection that ends off the screen is a cancel too, then the area works again.
    fx.set_area(Some(PixelRect {
        x: 9,
        y: 9,
        width: 1,
        height: 1,
    }));
    let area = CaptureRequest {
        mode: CaptureMode::Area,
        pointer: true,
    };
    assert_eq!(
        p.screen().capture(area).unwrap_err().code,
        ErrorCode::Cancelled
    );
    fx.set_area(None);
    assert!(p.screen().capture(area).is_ok());
}

/// A window with no handles: the fixture never reads them.
struct NoWindow;

impl raw_window_handle::HasWindowHandle for NoWindow {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        Err(raw_window_handle::HandleError::Unavailable)
    }
}

impl raw_window_handle::HasDisplayHandle for NoWindow {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Err(raw_window_handle::HandleError::Unavailable)
    }
}

#[test]
fn fixture_blur_is_unsupported_until_scripted_and_records_every_request() {
    let fx = Fixture::new();
    let mut p = Platform::fixture(&fx);
    let region = [RegionRect {
        x: 0,
        y: 0,
        width: 600,
        height: 40,
    }];
    let w = &NoWindow;
    let err = p
        .effects()
        .set_background_blur(w, Some(&region))
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Unsupported);
    fx.set_blur_supported(true);
    p.effects().set_background_blur(w, Some(&region)).unwrap();
    p.effects().set_background_blur(w, None).unwrap();
    fx.fail_next(Service::Effects, ErrorCode::Io);
    assert_eq!(
        p.effects().set_background_blur(w, None).unwrap_err().code,
        ErrorCode::Io
    );
    assert_eq!(
        fx.blur_requests(),
        vec![Some(region.to_vec()), Some(region.to_vec()), None]
    );
}

#[test]
fn fixture_monitors_lay_out_the_screen_and_start_unknown() {
    let fx = Fixture::with_screen(screen());
    let mut p = Platform::fixture(&fx);
    assert!(
        p.monitors().layout().unwrap().is_empty(),
        "unknown by default"
    );
    let half = |name: &str, x: i32| Monitor {
        name: name.into(),
        x,
        y: 0,
        width: 2,
        height: 2,
        scale: 1.0,
    };
    fx.set_monitors(vec![half("DP-1", 0), half("DP-2", 2)]);
    let layout = p.monitors().layout().unwrap();
    assert_eq!(layout.len(), 2);
    let shot = p.screen().capture(req(CaptureMode::Screen)).unwrap();
    let right = layout
        .pixel_rect(1, shot.image.width(), shot.image.height())
        .unwrap();
    assert_eq!(
        right,
        PixelRect {
            x: 2,
            y: 0,
            width: 2,
            height: 2
        }
    );
    assert_eq!(
        shot.image.crop(right).unwrap().pixel(0, 1),
        screen().pixel(2, 1)
    );
    fx.fail_next(Service::Monitors, ErrorCode::Unsupported);
    assert_eq!(
        p.monitors().layout().unwrap_err().code,
        ErrorCode::Unsupported
    );
}
