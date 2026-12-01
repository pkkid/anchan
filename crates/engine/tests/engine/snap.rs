//! The Snap engine core through `Session::execute`: capture, open, paste, new, inspect, crop,
//! rotate and their undo steps.
#![cfg(test)]

use std::sync::Arc;
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde_json::{Value, json};
use shade_core::{Clock, Color, ErrorCode, ManualClock, PixelRect};
use shade_doc::Document;
use shade_engine::history;
use shade_engine::snap::SnapState;
use shade_engine::{History, Session};
use shade_fs::testing::TempDir;
use shade_platform::{ClipboardData, Fixture, Platform, RgbaImage, Service};

/// An 8 x 4 baseline JPEG, solid rgb(200, 40, 40), 4:4:4, made once with an image tool.
const JPEG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x02, 0x01, 0x01, 0x01, 0x01, 0x01, 0x02,
    0x01, 0x01, 0x01, 0x02, 0x02, 0x02, 0x02, 0x02, 0x04, 0x03, 0x02, 0x02, 0x02, 0x02, 0x05, 0x04,
    0x04, 0x03, 0x04, 0x06, 0x05, 0x06, 0x06, 0x06, 0x05, 0x06, 0x06, 0x06, 0x07, 0x09, 0x08, 0x06,
    0x07, 0x09, 0x07, 0x06, 0x06, 0x08, 0x0B, 0x08, 0x09, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x06, 0x08,
    0x0B, 0x0C, 0x0B, 0x0A, 0x0C, 0x09, 0x0A, 0x0A, 0x0A, 0xFF, 0xDB, 0x00, 0x43, 0x01, 0x02, 0x02,
    0x02, 0x02, 0x02, 0x02, 0x05, 0x03, 0x03, 0x05, 0x0A, 0x07, 0x06, 0x07, 0x0A, 0x0A, 0x0A, 0x0A,
    0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A,
    0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A,
    0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0xFF, 0xC0,
    0x00, 0x11, 0x08, 0x00, 0x04, 0x00, 0x08, 0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11,
    0x01, 0xFF, 0xC4, 0x00, 0x14, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x08, 0xFF, 0xC4, 0x00, 0x14, 0x10, 0x01, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xC4, 0x00,
    0x15, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x07, 0x09, 0xFF, 0xC4, 0x00, 0x14, 0x11, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xDA, 0x00, 0x0C, 0x03, 0x01,
    0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3F, 0x00, 0x2F, 0x84, 0xD5, 0x01, 0xFF, 0xD9,
];

/// A 6 x 4 screen where every pixel differs, so a crop is checkable.
fn screen() -> RgbaImage {
    let mut px = Vec::new();
    for y in 0..4u8 {
        for x in 0..6u8 {
            px.extend_from_slice(&[x * 40, y * 60, 100, 255]);
        }
    }
    RgbaImage::new(6, 4, px).unwrap()
}

fn rect(x: i32, y: i32, width: u32, height: u32) -> PixelRect {
    PixelRect {
        x,
        y,
        width,
        height,
    }
}

/// A session on a fixture with [`screen`] and a manual clock, plus handles to both.
fn session() -> (Session, Fixture, Arc<ManualClock>) {
    let fixture = Fixture::with_screen(screen());
    let clock = Arc::new(ManualClock::default());
    let s = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fixture))
        .with_clock(clock.clone());
    (s, fixture, clock)
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.execute(id, params)
        .unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn fails(s: &mut Session, id: &str, params: Value) -> ErrorCode {
    s.execute(id, params).unwrap_err().code
}

fn steps(s: &Session) -> usize {
    s.undo().undo_len(History::Doc)
}

/// Runs `id` and checks it is exactly one Doc undo step that undoes to the state before and
/// redoes to the state after.
fn one_exact_step(s: &mut Session, id: &str, params: Value) -> SnapState {
    let before = s.snap().clone();
    let n = steps(s);
    run(s, id, params);
    let after = s.snap().clone();
    assert_ne!(after, before, "{id} changed nothing");
    assert_eq!(steps(s), n + 1, "{id} is not one undo step");
    run(s, "snap.undo", json!({}));
    assert_eq!(s.snap(), &before, "{id} did not undo exactly");
    run(s, "snap.redo", json!({}));
    assert_eq!(s.snap(), &after, "{id} did not redo exactly");
    after
}

fn image(s: &Session) -> &RgbaImage {
    s.snap().document().unwrap().source().image()
}

#[test]
fn capture_waits_on_the_session_clock_and_takes_no_real_time() {
    let (mut s, fixture, clock) = session();
    fixture.set_area(Some(rect(1, 1, 3, 2)));
    let started = Instant::now();
    let out = run(
        &mut s,
        "snap.capture",
        json!({"mode": "area", "delay_ms": 5000, "pointer": true}),
    );
    assert!(started.elapsed() < Duration::from_secs(2), "slept for real");
    assert_eq!(clock.now(), UNIX_EPOCH + Duration::from_secs(5));

    let expected = screen().crop(rect(1, 1, 3, 2)).unwrap();
    assert_eq!(image(&s), &expected);
    assert_eq!(out["open"], true);
    assert_eq!(
        (out["width"].clone(), out["height"].clone()),
        (json!(3), json!(2))
    );
    assert_eq!(out["dirty"], true);
    assert_eq!(out["path"], Value::Null);
    assert_eq!(out["scale"], 1.0);
    // snap.after_capture.copy defaults to true; there is no window to open.
    assert_eq!(out["after"], json!({"copied": true, "opened": false}));
    assert_eq!(fixture.clipboard(), Some(ClipboardData::Image(expected)));
    assert_eq!(steps(&s), 1);
    run(&mut s, "snap.undo", json!({}));
    assert_eq!(s.snap(), &SnapState::default());
}

#[test]
fn capture_screen_and_window_with_no_delay() {
    let (mut s, fixture, clock) = session();
    run(&mut s, "snap.capture", json!({"mode": "screen"}));
    assert_eq!(image(&s), &screen());
    assert_eq!(clock.now(), UNIX_EPOCH);
    fixture.set_window(Some(rect(0, 0, 2, 2)));
    one_exact_step(&mut s, "snap.capture", json!({"mode": "window"}));
    assert_eq!(image(&s).width(), 2);
}

#[test]
fn capture_follows_the_after_capture_settings() {
    let (mut s, fixture, _) = session();
    s.set_has_window(true);
    run(
        &mut s,
        "settings.set",
        json!({"key": "snap.after_capture.copy", "value": false}),
    );
    // A window capture still goes through the platform's picker, with a window too.
    let out = run(&mut s, "snap.capture", json!({"mode": "window"}));
    assert_eq!(out["after"], json!({"opened": true}));
    assert_eq!(fixture.clipboard(), None);
    assert_eq!(
        s.take_window_requests(),
        [shade_engine::WindowRequest::OpenTool {
            tool: shade_engine::Tool::Snap
        }]
    );
}

#[test]
fn a_failed_copy_after_capture_keeps_the_capture() {
    let (mut s, fixture, _) = session();
    fixture.fail_next(Service::Clipboard, ErrorCode::Io);
    let out = run(&mut s, "snap.capture", json!({"mode": "screen"}));
    assert_eq!(out["after"]["copied"], false);
    assert!(out["after"]["copy_error"].is_string());
    assert!(s.snap().document().is_some());
}

#[test]
fn a_cancelled_capture_changes_nothing() {
    let (mut s, fixture, _) = session();
    run(&mut s, "snap.capture", json!({"mode": "screen"}));
    run(&mut s, "snap.rotate", json!({"quarter_turns": 1}));
    fixture.set_clipboard(Some(ClipboardData::Text("keep".into())));
    let before = format!("{s:?}");
    let snap = s.snap().clone();
    for code in [ErrorCode::Cancelled, ErrorCode::PermissionDenied] {
        fixture.fail_next(Service::Screen, code);
        let got = fails(
            &mut s,
            "snap.capture",
            json!({"mode": "area", "delay_ms": 3000}),
        );
        assert_eq!(got, code);
        assert_eq!(s.snap(), &snap);
        assert_eq!(format!("{s:?}"), before);
        assert_eq!(
            fixture.clipboard(),
            Some(ClipboardData::Text("keep".into()))
        );
    }
    // A selection outside the screen is the fixture's cancel too.
    fixture.set_area(Some(rect(5, 5, 9, 9)));
    assert_eq!(
        fails(&mut s, "snap.capture", json!({"mode": "area"})),
        ErrorCode::Cancelled
    );
    assert_eq!(s.snap(), &snap);
}

#[test]
fn capture_without_a_screen_is_unsupported_and_huge_delays_are_refused() {
    let mut s = Session::new().unwrap();
    assert_eq!(
        fails(&mut s, "snap.capture", json!({"mode": "screen"})),
        ErrorCode::Unsupported
    );
    let (mut s, _, clock) = session();
    for delay in [3_600_001u64, u64::MAX] {
        assert_eq!(
            fails(
                &mut s,
                "snap.capture",
                json!({"mode": "screen", "delay_ms": delay})
            ),
            ErrorCode::BadParams
        );
    }
    assert_eq!(clock.now(), UNIX_EPOCH);
    assert_eq!(
        fails(&mut s, "snap.capture", json!({"mode": "region"})),
        ErrorCode::BadParams
    );
}

/// Writes one file of each format into `dir`.
fn files(dir: &TempDir) -> Vec<(std::path::PathBuf, &'static str)> {
    let png = dir.path().join("shot.png");
    std::fs::write(&png, screen().to_png().unwrap()).unwrap();
    let jpg = dir.path().join("photo.jpg");
    std::fs::write(&jpg, JPEG).unwrap();
    let webp = dir.path().join("pic.webp");
    let mut bytes = Vec::new();
    image_webp::WebPEncoder::new(&mut bytes)
        .encode(screen().pixels(), 6, 4, image_webp::ColorType::Rgba8)
        .unwrap();
    std::fs::write(&webp, bytes).unwrap();
    let shade = dir.path().join("doc.shade");
    let mut doc = Document::new(screen()).unwrap();
    doc.apply(shade_doc::Op::Rotate { quarter_turns: 3 })
        .unwrap();
    std::fs::write(&shade, doc.to_shade().unwrap()).unwrap();
    vec![
        (png, "png"),
        (jpg, "jpeg"),
        (webp, "webp"),
        (shade, "shade"),
    ]
}

#[test]
fn open_reads_each_format_as_one_exact_undo_step() {
    let dir = TempDir::new("m3.5-open").unwrap();
    let (mut s, _, _) = session();
    for (path, format) in files(&dir) {
        let path_str = path.to_string_lossy().into_owned();
        let after = one_exact_step(&mut s, "snap.open", json!({"path": path_str}));
        let out = after.to_json();
        assert_eq!(out["format"], format);
        assert_eq!(out["path"], path_str.as_str());
        assert_eq!(out["dirty"], false);
        let img = after.document().unwrap().source().image();
        match format {
            "jpeg" => {
                assert_eq!((img.width(), img.height()), (8, 4));
                let c = img.pixel(3, 2).unwrap().to_rgba8();
                let near = |a: u8, b: u8| a.abs_diff(b) <= 3;
                assert!(near(c[0], 200) && near(c[1], 40) && near(c[2], 40), "{c:?}");
                assert_eq!(c[3], 255);
            }
            _ => assert_eq!(img, &screen(), "{format}"),
        }
        if format == "shade" {
            assert_eq!(out["rotation"], 3);
        }
    }
}

#[test]
fn open_refuses_what_it_cannot_read() {
    let dir = TempDir::new("m3.5-open-bad").unwrap();
    let (mut s, _, _) = session();
    let text = dir.path().join("notes.png");
    std::fs::write(&text, "not an image").unwrap();
    let cut = dir.path().join("cut.jpg");
    std::fs::write(&cut, &JPEG[..JPEG.len() / 2]).unwrap();
    let bad_shade = dir.path().join("bad.shade");
    std::fs::write(&bad_shade, r#"{"format":"shade","version":99}"#).unwrap();
    for (path, code) in [
        (text, ErrorCode::BadParams),
        (bad_shade, ErrorCode::BadParams),
        (dir.path().join("missing.png"), ErrorCode::NotFound),
    ] {
        let got = fails(&mut s, "snap.open", json!({"path": path.to_string_lossy()}));
        assert_eq!(got, code, "{}", path.display());
    }
    // A truncated JPEG either fails cleanly or decodes what is there; it never panics.
    let _ = s.execute("snap.open", json!({"path": cut.to_string_lossy()}));
    let _ = s.execute("snap.open", json!({"path": dir.path().to_string_lossy()}));
    assert!(steps(&s) <= 1);
}

#[test]
fn paste_an_image_and_an_image_file_as_exact_undo_steps() {
    let dir = TempDir::new("m3.5-paste").unwrap();
    let (mut s, fixture, _) = session();
    let small = RgbaImage::filled(2, 3, Color::WHITE).unwrap();
    fixture.set_clipboard(Some(ClipboardData::Image(small.clone())));
    let after = one_exact_step(&mut s, "snap.paste", json!({}));
    assert_eq!(after.document().unwrap().source().image(), &small);
    assert!(after.dirty());

    let paths: Vec<_> = files(&dir).into_iter().map(|(p, _)| p).collect();
    let junk = dir.path().join("junk.txt");
    std::fs::write(&junk, "x").unwrap();
    fixture.set_clipboard(Some(ClipboardData::Files(vec![junk, paths[2].clone()])));
    let after = one_exact_step(&mut s, "snap.paste", json!({}));
    assert_eq!(after.document().unwrap().source().image(), &screen());
    assert_eq!(after.path(), None, "a pasted file is not tied to its path");
    assert!(after.dirty());
}

#[test]
fn paste_with_nothing_to_paste_changes_nothing() {
    let dir = TempDir::new("m3.5-paste-none").unwrap();
    let (mut s, fixture, _) = session();
    let junk = dir.path().join("junk.txt");
    std::fs::write(&junk, "x").unwrap();
    for clip in [
        None,
        Some(ClipboardData::Text("hello".into())),
        Some(ClipboardData::Files(vec![])),
    ] {
        fixture.set_clipboard(clip);
        assert_eq!(fails(&mut s, "snap.paste", json!({})), ErrorCode::NotFound);
    }
    fixture.set_clipboard(Some(ClipboardData::Files(vec![junk])));
    assert_eq!(fails(&mut s, "snap.paste", json!({})), ErrorCode::BadParams);
    fixture.fail_next(Service::Clipboard, ErrorCode::PermissionDenied);
    assert_eq!(
        fails(&mut s, "snap.paste", json!({})),
        ErrorCode::PermissionDenied
    );
    assert_eq!(s.snap(), &SnapState::default());
    assert_eq!(steps(&s), 0);
}

#[test]
fn crop_and_rotate_are_exact_undo_steps() {
    let (mut s, _, _) = session();
    run(&mut s, "snap.capture", json!({"mode": "screen"}));
    let after = one_exact_step(
        &mut s,
        "snap.crop.set",
        json!({"target": "shot", "rect": {"x": 1, "y": 0, "width": 4, "height": 3}}),
    );
    assert_eq!(
        after.document().unwrap().crop().shot,
        Some(rect(1, 0, 4, 3))
    );
    let after = one_exact_step(
        &mut s,
        "snap.crop.set",
        json!({"target": "image", "rect": {"x": 0, "y": 0, "width": 500, "height": 300}}),
    );
    assert_eq!(
        after.document().unwrap().crop().image,
        Some(rect(0, 0, 500, 300))
    );
    let after = one_exact_step(&mut s, "snap.crop.reset", json!({}));
    assert_eq!(after.document().unwrap().crop(), shade_doc::Crop::default());
    for turns in [1, -1, 2, 7] {
        one_exact_step(&mut s, "snap.rotate", json!({"quarter_turns": turns}));
    }
    // 1 - 1 + 2 + 7 = 9 quarter turns, which is 1 modulo 4.
    assert_eq!(s.snap().to_json()["rotation"], 1);
    // A full turn records nothing.
    let n = steps(&s);
    run(&mut s, "snap.rotate", json!({"quarter_turns": 4}));
    assert_eq!(steps(&s), n);
}

#[test]
fn crop_by_aspect_and_its_refusals() {
    let (mut s, _, _) = session();
    run(&mut s, "snap.capture", json!({"mode": "screen"}));
    let out = run(
        &mut s,
        "snap.crop.set",
        json!({"target": "shot", "aspect": "1:1"}),
    );
    assert_eq!(
        out["crop"]["shot"],
        json!({"x": 1, "y": 0, "width": 4, "height": 4})
    );
    let out = run(
        &mut s,
        "snap.crop.set",
        json!({"target": "image", "rect": {"x": 0, "y": 0, "width": 160, "height": 160}, "aspect": "16:9"}),
    );
    assert_eq!(
        out["crop"]["image"],
        json!({"x": 0, "y": 35, "width": 160, "height": 90})
    );
    let n = steps(&s);
    let snap = s.snap().clone();
    for params in [
        json!({"target": "shot"}),
        json!({"target": "shot", "aspect": "auto"}),
        json!({"target": "image", "aspect": "4:3"}),
        json!({"target": "shot", "rect": {"x": 0, "y": 0, "width": 7, "height": 1}}),
        json!({"target": "shot", "rect": {"x": -1, "y": 0, "width": 1, "height": 1}}),
        json!({"target": "shot", "aspect": "0:1"}),
        json!({"target": "shot", "aspect": "1:1", "rect": {"x": 0, "y": 0, "width": 0, "height": 3}}),
        json!({"target": "shot", "aspect": "1:1", "rect": {"x": 0, "y": 0, "width": 3, "height": 0}}),
    ] {
        assert_eq!(
            fails(&mut s, "snap.crop.set", params.clone()),
            ErrorCode::BadParams,
            "{params}"
        );
    }
    assert_eq!(s.snap(), &snap);
    assert_eq!(steps(&s), n);
}

#[test]
fn new_closes_the_image_undoably_and_edits_need_one() {
    let (mut s, _, _) = session();
    for (id, params) in [
        ("snap.new", json!({})),
        ("snap.rotate", json!({"quarter_turns": 1})),
        ("snap.crop.set", json!({"target": "shot", "aspect": "1:1"})),
        ("snap.crop.reset", json!({})),
        ("snap.undo", json!({})),
        ("snap.redo", json!({})),
    ] {
        assert_eq!(fails(&mut s, id, params), ErrorCode::Disabled, "{id}");
    }
    run(&mut s, "snap.capture", json!({"mode": "screen"}));
    assert_eq!(
        fails(&mut s, "snap.crop.reset", json!({})),
        ErrorCode::Disabled
    );
    let after = one_exact_step(&mut s, "snap.new", json!({}));
    assert_eq!(after, SnapState::default());
    assert_eq!(after.to_json(), json!({"open": false}));
}

#[test]
fn inspect_describes_without_changing() {
    let (mut s, _, _) = session();
    assert_eq!(
        run(&mut s, "snap.inspect", json!({})),
        json!({"open": false, "can_undo": false, "can_redo": false})
    );
    run(&mut s, "snap.capture", json!({"mode": "screen"}));
    let before = format!("{s:?}");
    let out = run(&mut s, "snap.inspect", json!({}));
    assert_eq!(format!("{s:?}"), before);
    assert_eq!(out["can_undo"], true);
    assert_eq!(out["width"], 6);
    assert_eq!(out["rotation"], 0);
    assert_eq!(out["crop"], json!({"shot": null, "image": null}));
    assert_eq!(out["annotations"], json!([]));
    assert!(out["frame"].is_object());
}

#[test]
fn the_doc_stack_is_its_own() {
    let (mut s, _, _) = session();
    run(&mut s, "snap.capture", json!({"mode": "screen"}));
    run(&mut s, "pick.set", json!({"value": "#ff0000"}));
    run(&mut s, "snap.undo", json!({}));
    assert_eq!(s.snap(), &SnapState::default());
    assert_eq!(s.pick().to_json()["hex"], "#FF0000");
    assert!(history::undo(&mut s, History::Pick).unwrap());
}
