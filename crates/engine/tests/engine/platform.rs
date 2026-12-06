//! The session's platform handle: commands reach the desktop only through it, and a test
//! scripts and inspects the Fixture behind it.

use anchan_core::ErrorCode;
use anchan_engine::Session;
use anchan_platform::{CaptureMode, CaptureRequest, ClipboardData, Fixture, Platform, RgbaImage};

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

// ---------------------------------------------------------------------------------------------
// app.open, app.appearance and app.choose_file over the Fixture.

use anchan_core::Color;
use anchan_engine::{Mode, Tool, WindowRequest};
use anchan_platform::{ColorScheme, FileFilter, FileRequest, Service};
use serde_json::json;

#[test]
fn app_open_is_unsupported_headless_and_queues_one_request_with_a_window() {
    let mut s = Session::new().unwrap();
    let err = s.execute("app.open", json!({"tool": "pick"})).unwrap_err();
    assert_eq!(err.code, ErrorCode::Unsupported);
    assert_eq!(s.pending_window_requests(), 0);

    s.set_has_window(true);
    let v = s
        .execute("app.open", json!({"tool": "pick", "mode": "mini"}))
        .unwrap();
    assert_eq!(v, json!({"tool": "pick", "mode": "mini"}));
    assert_eq!(s.mode(Tool::Pick), Mode::Mini, "the mode is saved first");
    assert_eq!(
        s.take_window_requests(),
        [WindowRequest::OpenTool { tool: Tool::Pick }]
    );
    assert!(s.take_window_requests().is_empty());
    let v = s.execute("app.open", json!({"tool": "ruler"})).unwrap();
    assert_eq!(v, json!({"tool": "ruler"}), "the ruler has no mode");
    s.take_window_requests();
    for bad in [
        json!({"tool": "paint"}),
        json!({"tool": "pick-mini"}),
        json!({"tool": "ruler", "mode": "mini"}),
    ] {
        let err = s.execute("app.open", bad.clone()).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams, "{bad}");
    }
    assert_eq!(s.pending_window_requests(), 0);
}

#[test]
fn app_mode_saves_the_size_per_tool_and_toggles_without_a_mode() {
    let mut s = Session::new().unwrap();
    assert_eq!(s.mode(Tool::Snap), Mode::Full, "full by default");
    let v = s.execute("app.mode", json!({"tool": "snap"})).unwrap();
    assert_eq!(
        v,
        json!({"tool": "snap", "mode": "mini", "previous": "full"})
    );
    assert_eq!(s.mode(Tool::Snap), Mode::Mini);
    assert_eq!(s.mode(Tool::Pick), Mode::Full, "each tool keeps its own");
    let v = s
        .execute("app.mode", json!({"tool": "snap", "mode": "mini"}))
        .unwrap();
    assert_eq!(v["previous"], "mini");
    s.execute("app.mode", json!({"tool": "snap"})).unwrap();
    assert_eq!(s.settings().get_str("snap.mode"), "full");
    let err = s.execute("app.mode", json!({"tool": "ruler"})).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadParams);
    assert_eq!(
        s.pending_window_requests(),
        0,
        "the window follows the setting"
    );
}

#[cfg(test)]
fn appearance(s: &mut Session) -> serde_json::Value {
    s.execute("app.appearance", json!({})).unwrap()
}

#[test]
fn app_appearance_follows_the_setting_then_the_desktop() {
    let fx = Fixture::new();
    let mut s = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    // No preference and no accent: Adwaita's light style.
    assert_eq!(
        appearance(&mut s),
        json!({"style": "light", "accent": null})
    );

    let accent = Color::from_rgba8(0x35, 0x84, 0xe4, 255);
    fx.set_appearance(ColorScheme::Dark, Some(accent));
    let v = appearance(&mut s);
    assert_eq!(v["style"], "dark");
    assert_eq!(v["accent"]["hex"], "#3584E4");
    fx.set_appearance(ColorScheme::Light, None);
    assert_eq!(appearance(&mut s)["style"], "light");

    // general.style wins over the desktop; the accent still comes from the desktop.
    fx.set_appearance(ColorScheme::Light, Some(accent));
    s.execute(
        "settings.set",
        json!({"key": "general.style", "value": "dark"}),
    )
    .unwrap();
    let v = appearance(&mut s);
    assert_eq!(v["style"], "dark");
    assert_eq!(v["accent"]["hex"], "#3584E4");
    fx.set_appearance(ColorScheme::Dark, None);
    s.execute(
        "settings.set",
        json!({"key": "general.style", "value": "light"}),
    )
    .unwrap();
    assert_eq!(appearance(&mut s)["style"], "light");
    s.execute(
        "settings.set",
        json!({"key": "general.style", "value": "system"}),
    )
    .unwrap();
    assert_eq!(appearance(&mut s)["style"], "dark");

    // A desktop that cannot answer reads as no preference.
    fx.fail_next(Service::Appearance, ErrorCode::Unsupported);
    assert_eq!(appearance(&mut s)["style"], "light");
}

#[test]
fn app_choose_file_runs_the_chooser_and_returns_the_path() {
    let fx = Fixture::new();
    let mut s = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    let params = json!({
        "mode": "save",
        "title": "Export palette",
        "filters": [{"name": "GIMP palette", "patterns": ["*.gpl"]}],
        "suggested_name": "Blues.gpl",
    });
    // Nothing scripted: the dialog was dismissed.
    let err = s.execute("app.choose_file", params.clone()).unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);

    let chosen = std::env::temp_dir().join("anchan-m2.2-Blues.gpl");
    fx.set_chosen_file(Some(chosen.clone()));
    let v = s.execute("app.choose_file", params.clone()).unwrap();
    assert_eq!(v, json!({"path": chosen.to_str().unwrap()}));
    let asked = FileRequest {
        title: "Export palette".into(),
        filters: vec![FileFilter {
            name: "GIMP palette".into(),
            patterns: vec!["*.gpl".into()],
        }],
        suggested_name: Some("Blues.gpl".into()),
    };
    assert_eq!(fx.file_requests(), [asked.clone(), asked]);
    let open = s
        .execute(
            "app.choose_file",
            json!({"mode": "open", "title": "Import"}),
        )
        .unwrap();
    assert_eq!(open["path"], chosen.to_str().unwrap());

    fx.fail_next(Service::Files, ErrorCode::PermissionDenied);
    let err = s.execute("app.choose_file", params).unwrap_err();
    assert_eq!(err.code, ErrorCode::PermissionDenied);
}

#[test]
fn app_choose_file_rejects_odd_requests_before_showing_a_dialog() {
    let fx = Fixture::new();
    fx.set_chosen_file(Some("/tmp/x".into()));
    let mut s = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    let many: Vec<_> = (0..33)
        .map(|i| json!({"name": i.to_string(), "patterns": ["*"]}))
        .collect();
    for params in [
        json!({"mode": "save", "title": "x", "suggested_name": "../evil"}),
        json!({"mode": "save", "title": "x", "suggested_name": "a\\b"}),
        json!({"mode": "save", "title": "x", "suggested_name": ".."}),
        json!({"mode": "save", "title": "x", "suggested_name": ""}),
        json!({"mode": "open", "title": "x".repeat(257)}),
        json!({"mode": "open", "title": "a\nb"}),
        json!({"mode": "open", "title": "x", "filters": [{"name": "n", "patterns": []}]}),
        json!({"mode": "open", "title": "x", "filters": [{"name": "n", "patterns": [""]}]}),
        json!({"mode": "open", "title": "x", "filters": many}),
        json!({"mode": "copy", "title": "x"}),
    ] {
        let err = s.execute("app.choose_file", params.clone()).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams, "{params}");
    }
    assert!(fx.file_requests().is_empty());
}

#[test]
fn scripted_cancels_reach_the_session_platform() {
    let img = RgbaImage::new(1, 1, vec![9, 8, 7, 255]).unwrap();
    let fx = Fixture::with_screen(img);
    let mut s = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    fx.fail_next(Service::Screen, ErrorCode::Cancelled);
    fx.fail_next(Service::Sampler, ErrorCode::Cancelled);
    let err = s.platform().screen().capture(SCREEN).unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert_eq!(
        s.platform().sampler().pick().unwrap_err().code,
        ErrorCode::Cancelled
    );
    assert!(s.platform().screen().capture(SCREEN).is_ok());
}
