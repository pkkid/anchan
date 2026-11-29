//! The headless `pick.*` commands through `Session::execute`.
#![cfg(test)]

use serde_json::{Value, json};
use shade_core::{Color, ErrorCode};
use shade_engine::Session;
use shade_fs::testing::TempDir;
use shade_platform::RgbaImage;

fn session() -> Session {
    Session::new().unwrap()
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.execute(id, params)
        .unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn fails(s: &mut Session, id: &str, params: Value) -> ErrorCode {
    s.execute(id, params).unwrap_err().code
}

fn hex(s: &Session) -> String {
    s.pick().to_json()["hex"].as_str().unwrap().to_owned()
}

#[test]
fn get_returns_the_default_state() {
    let mut s = session();
    let v = run(&mut s, "pick.get", json!({}));
    assert_eq!(v["hex"], "#3584E4");
    assert_eq!(v["model"], "rgb");
    assert_eq!(v["was"]["hex"], "#3584E4");
    assert_eq!(v["values"]["r"], json!(0x35 as f64 / 255.0));
    assert_eq!(v["a"], 1.0);
}

#[test]
fn set_parses_any_format_and_records_one_step() {
    let mut s = session();
    let v = run(
        &mut s,
        "pick.set",
        json!({ "value": "color: rgb(255, 0, 0)" }),
    );
    assert_eq!(v["hex"], "#FF0000");
    assert_eq!(v["was"]["hex"], "#3584E4");
    assert_eq!(s.undo().undo_len(shade_engine::History::Pick), 1);
    run(&mut s, "pick.undo", json!({}));
    assert_eq!(hex(&s), "#3584E4");
    run(&mut s, "pick.redo", json!({}));
    assert_eq!(hex(&s), "#FF0000");
}

#[test]
fn set_errors() {
    let mut s = session();
    for params in [
        json!({ "value": "not a color" }),
        json!({ "value": "" }),
        json!({ "value": "#".repeat(5000) }),
        json!({}),
        json!({ "value": 3 }),
    ] {
        assert_eq!(
            fails(&mut s, "pick.set", params.clone()),
            ErrorCode::BadParams,
            "{params}"
        );
    }
    assert_eq!(hex(&s), "#3584E4", "a failed set changes nothing");
    assert!(!s.undo().can_undo(shade_engine::History::Pick));
}

#[test]
fn setting_the_same_color_records_nothing() {
    let mut s = session();
    run(&mut s, "pick.set", json!({ "value": "#3584E4" }));
    assert!(!s.undo().can_undo(shade_engine::History::Pick));
}

#[test]
fn adjust_is_model_preserving() {
    let mut s = session();
    run(&mut s, "pick.set", json!({ "value": "hsl(200, 50%, 50%)" }));
    // Saturation to zero, then back: the hue survives because HSL values are kept.
    run(
        &mut s,
        "pick.adjust",
        json!({ "model": "hsl", "channel": "s", "value": 0.0 }),
    );
    let v = run(
        &mut s,
        "pick.adjust",
        json!({ "model": "hsl", "channel": "h", "value": 120.0 }),
    );
    assert_eq!(v["model"], "hsl");
    assert_eq!(v["values"]["s"], 0.0);
    let v = run(
        &mut s,
        "pick.adjust",
        json!({ "model": "hsl", "channel": "s", "value": 1.0 }),
    );
    assert_eq!(v["values"]["h"], 120.0);
    assert_eq!(v["values"]["l"], 0.5);
    assert_eq!(v["hex"], "#00FF00");
}

#[test]
fn adjust_hue_wraps_and_channels_clamp() {
    let mut s = session();
    let v = run(
        &mut s,
        "pick.adjust",
        json!({ "model": "oklch", "channel": "h", "value": 400.0 }),
    );
    assert!((v["values"]["h"].as_f64().unwrap() - 40.0).abs() < 1e-9);
    let v = run(
        &mut s,
        "pick.adjust",
        json!({ "model": "rgb", "channel": "g", "value": 7.0 }),
    );
    assert_eq!(v["values"]["g"], 1.0);
}

#[test]
fn adjust_drag_coalesces_into_one_undo_step() {
    let mut s = session();
    for i in 0..50 {
        let value = f64::from(i) / 49.0;
        run(
            &mut s,
            "pick.adjust",
            json!({ "model": "hsv", "channel": "v", "value": value, "coalesce": "drag-1" }),
        );
        // "Was" stays the color the drag started from.
        assert_eq!(s.pick().to_json()["was"]["hex"], "#3584E4");
    }
    assert_eq!(s.undo().undo_len(shade_engine::History::Pick), 1);
    run(&mut s, "pick.undo", json!({}));
    assert_eq!(hex(&s), "#3584E4");
    assert_eq!(
        s.pick().to_json()["model"],
        "rgb",
        "undo restores the model too"
    );
    // A new drag after the undo is its own step, even with the same key.
    run(
        &mut s,
        "pick.adjust",
        json!({ "model": "hsv", "channel": "v", "value": 0.2, "coalesce": "drag-1" }),
    );
    assert_eq!(s.undo().undo_len(shade_engine::History::Pick), 1);
    assert_eq!(s.pick().to_json()["was"]["hex"], "#3584E4");
}

fn drag_v(s: &mut Session, value: f64, key: &str) {
    run(
        s,
        "pick.adjust",
        json!({ "model": "hsv", "channel": "v", "value": value, "coalesce": key }),
    );
}

fn was(s: &Session) -> String {
    s.pick().to_json()["was"]["hex"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn a_drag_after_clearing_the_pick_stack_sets_a_fresh_was() {
    let mut s = session();
    drag_v(&mut s, 0.5, "drag-1");
    drag_v(&mut s, 0.3, "drag-1");
    assert_eq!(was(&s), "#3584E4");
    let dragged = hex(&s);
    s.undo_mut().clear(shade_engine::History::Pick);
    drag_v(&mut s, 0.1, "drag-1");
    assert_eq!(
        was(&s),
        dragged,
        "the old key starts a new drag after a clear"
    );
    drag_v(&mut s, 0.2, "drag-1");
    assert_eq!(was(&s), dragged, "and that drag keeps its own start");
    assert_eq!(s.undo().undo_len(shade_engine::History::Pick), 1);
}

#[test]
fn a_drag_after_undo_or_redo_sets_a_fresh_was() {
    let mut s = session();
    drag_v(&mut s, 0.5, "drag-1");
    let first = hex(&s);
    drag_v(&mut s, 0.3, "drag-2");
    run(&mut s, "pick.undo", json!({}));
    assert_eq!(hex(&s), first);
    // "drag-1" is the key of the step now on top, but the undo closed it.
    drag_v(&mut s, 0.4, "drag-1");
    assert_eq!(was(&s), first, "undo ends the drag");
    let second = hex(&s);
    run(&mut s, "pick.undo", json!({}));
    run(&mut s, "pick.redo", json!({}));
    assert_eq!(hex(&s), second);
    drag_v(&mut s, 0.2, "drag-1");
    assert_eq!(was(&s), second, "redo ends the drag too");
}

#[test]
fn adjust_errors() {
    let mut s = session();
    let cases = [
        json!({ "model": "hsl", "channel": "x", "value": 1.0 }),
        json!({ "model": "oklab", "channel": "l", "value": 1.0 }),
        json!({ "model": "rgb", "channel": "r" }),
        json!({ "model": "rgb", "channel": "r", "value": "1" }),
        json!({ "model": "cmyk", "channel": "h", "value": 1.0 }),
        json!({ "model": "rgb", "channel": "r", "value": 1.0, "coalesce": 3 }),
    ];
    for params in cases {
        assert_eq!(
            fails(&mut s, "pick.adjust", params.clone()),
            ErrorCode::BadParams,
            "{params}"
        );
    }
    let err = s
        .execute(
            "pick.adjust",
            json!({ "model": "hsl", "channel": "x", "value": 1.0 }),
        )
        .unwrap_err();
    assert!(err.message.contains("h, s, l"), "{err}");
}

#[test]
fn alpha_set_clamps_coalesces_and_shows_in_hex() {
    let mut s = session();
    let v = run(
        &mut s,
        "pick.alpha.set",
        json!({ "value": 0.5, "coalesce": "a" }),
    );
    assert_eq!(v["hex"], "#3584E480");
    let v = run(
        &mut s,
        "pick.alpha.set",
        json!({ "value": -3.0, "coalesce": "a" }),
    );
    assert_eq!(v["a"], 0.0);
    assert_eq!(s.undo().undo_len(shade_engine::History::Pick), 1);
    assert_eq!(
        fails(&mut s, "pick.alpha.set", json!({})),
        ErrorCode::BadParams
    );
    assert_eq!(
        fails(&mut s, "pick.alpha.set", json!({ "value": null })),
        ErrorCode::BadParams
    );
}

#[test]
fn revert_restores_was_and_is_disabled_when_there_is_nothing_to_revert() {
    let mut s = session();
    assert_eq!(fails(&mut s, "pick.revert", json!({})), ErrorCode::Disabled);
    run(
        &mut s,
        "pick.adjust",
        json!({ "model": "hsl", "channel": "l", "value": 0.9 }),
    );
    let v = run(&mut s, "pick.revert", json!({}));
    assert_eq!(v["hex"], "#3584E4");
    assert_eq!(v["model"], "hsl", "revert keeps the model being edited");
    assert_eq!(fails(&mut s, "pick.revert", json!({})), ErrorCode::Disabled);
    run(&mut s, "pick.undo", json!({}));
    let lightened = hex(&s);
    assert_ne!(lightened, "#3584E4");
    assert_eq!(
        fails(&mut s, "pick.revert", json!({ "x": 1 })),
        ErrorCode::BadParams
    );
}

#[test]
fn parse_reports_color_and_format_without_changing_state() {
    let mut s = session();
    let v = run(
        &mut s,
        "pick.parse",
        json!({ "text": "fill: hsl(0 100% 50%)" }),
    );
    assert_eq!(v["hex"], "#FF0000");
    assert_eq!(v["format"], "hsl");
    assert_eq!(v["name"], "Red");
    assert_eq!(hex(&s), "#3584E4");
    assert_eq!(
        fails(&mut s, "pick.parse", json!({ "text": "nothing" })),
        ErrorCode::BadParams
    );
    assert_eq!(fails(&mut s, "pick.parse", json!({})), ErrorCode::BadParams);
}

#[test]
fn format_writes_current_or_given_color_by_id() {
    let mut s = session();
    let ids = [
        ("hex", "#3584E4"),
        ("rgb", "rgb(53, 132, 228)"),
        ("rgb_percent", "rgb(20.8%, 51.8%, 89.4%)"),
        ("rgb_unit", "0.208, 0.518, 0.894"),
        ("hsl", "hsl(213, 76%, 55%)"),
        ("hsv", "hsv(213, 77%, 89%)"),
        ("cmyk", "cmyk(77%, 42%, 0%, 11%)"),
    ];
    for (id, text) in ids {
        let v = run(&mut s, "pick.format", json!({ "format": id }));
        assert_eq!(v, json!({ "format": id, "text": text }));
    }
    let v = run(
        &mut s,
        "pick.format",
        json!({ "format": "hex", "color": "rgb(0 0 0 / 50%)" }),
    );
    assert_eq!(v["text"], "#00000080");
    for params in [
        json!({ "format": "rgb-percent" }),
        json!({ "format": "HEX" }),
        json!({}),
        json!({ "format": "hex", "color": "nope" }),
    ] {
        assert_eq!(
            fails(&mut s, "pick.format", params.clone()),
            ErrorCode::BadParams,
            "{params}"
        );
    }
}

#[test]
fn format_list_gives_every_format_with_a_live_example() {
    let mut s = session();
    let v = run(&mut s, "pick.format.list", json!({}));
    let formats = v["formats"].as_array().unwrap();
    let ids: Vec<&str> = formats.iter().map(|f| f["id"].as_str().unwrap()).collect();
    assert_eq!(
        ids,
        [
            "hex",
            "rgb",
            "rgb_percent",
            "rgb_unit",
            "hsl",
            "hsv",
            "oklch",
            "cmyk"
        ]
    );
    assert_eq!(formats[0]["example"], "#3584E4");
    assert_eq!(formats[0]["label"], "HEX");
    run(&mut s, "pick.set", json!({ "value": "#000" }));
    let v = run(&mut s, "pick.format.list", json!({}));
    assert_eq!(v["formats"][0]["example"], "#000000");
}

#[test]
fn tints_default_to_eleven_with_the_color_in_the_middle() {
    let mut s = session();
    let v = run(&mut s, "pick.tints", json!({}));
    let colors = v["colors"].as_array().unwrap();
    assert_eq!(colors.len(), 11);
    assert_eq!(colors[5]["hex"], "#3584E4");
    let v = run(
        &mut s,
        "pick.tints",
        json!({ "steps": 3, "color": "#808080" }),
    );
    assert_eq!(v["colors"][1]["hex"], "#808080");
    let v = run(&mut s, "pick.tints", json!({ "steps": 0 }));
    assert_eq!(v["colors"], json!([]));
    assert_eq!(
        fails(&mut s, "pick.tints", json!({ "steps": 257 })),
        ErrorCode::BadParams
    );
    assert_eq!(
        fails(&mut s, "pick.tints", json!({ "steps": -1 })),
        ErrorCode::BadParams
    );
    assert_eq!(
        fails(&mut s, "pick.tints", json!({ "color": "?" })),
        ErrorCode::BadParams
    );
}

#[test]
fn harmony_ids_give_base_first() {
    let mut s = session();
    for (kind, n) in [
        ("complement", 2),
        ("analogous", 3),
        ("triadic", 3),
        ("split", 3),
    ] {
        let v = run(&mut s, "pick.harmony", json!({ "kind": kind }));
        assert_eq!(v["kind"], kind);
        let colors = v["colors"].as_array().unwrap();
        assert_eq!(colors.len(), n, "{kind}");
        assert_eq!(colors[0]["hex"], "#3584E4", "{kind}");
    }
    let v = run(
        &mut s,
        "pick.harmony",
        json!({ "kind": "triadic", "color": "#777" }),
    );
    assert!(
        v["colors"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["hex"] == "#777777")
    );
    for params in [
        json!({ "kind": "square" }),
        json!({}),
        json!({ "kind": "split", "color": "" }),
    ] {
        assert_eq!(
            fails(&mut s, "pick.harmony", params.clone()),
            ErrorCode::BadParams,
            "{params}"
        );
    }
}

/// A 6x4 PNG: pixel (x, y) is rgb(40x, 60y, 100), opaque, except (5, 3), which is clear.
fn write_test_png(dir: &TempDir) -> String {
    let (w, h) = (6u32, 4u32);
    let mut pixels = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let a = if (x, y) == (5, 3) { 0 } else { 255 };
            pixels.extend_from_slice(&[(40 * x) as u8, (60 * y) as u8, 100, a]);
        }
    }
    let png = RgbaImage::new(w, h, pixels).unwrap().to_png().unwrap();
    let path = dir.path().join("m1-11-sample.png");
    shade_fs::write(&path, &png, &shade_fs::Version::Absent).unwrap();
    path.to_str().unwrap().to_owned()
}

fn rgba(v: &Value) -> [f64; 4] {
    ["r", "g", "b", "a"].map(|k| v[k].as_f64().unwrap())
}

#[test]
fn sample_image_reads_one_pixel_and_averages_squares() {
    let dir = TempDir::new("m1-11-pick").unwrap();
    let path = write_test_png(&dir);
    let mut s = session();

    let v = run(
        &mut s,
        "pick.sample_image",
        json!({ "path": path, "x": 2, "y": 1 }),
    );
    assert_eq!(v["hex"], "#503C64");
    assert_eq!(v["pixels"], 1);

    // 3x3 around (2, 1): x 1..=3, y 0..=2, so the means are 40*2 and 60*1.
    let v = run(
        &mut s,
        "pick.sample_image",
        json!({ "path": path, "x": 2, "y": 1, "size": 3 }),
    );
    assert_eq!(v["pixels"], 9);
    let c = Color::from_rgba8(80, 60, 100, 255);
    assert_eq!(rgba(&v), [c.r(), c.g(), c.b(), 1.0]);

    // 5x5 around (2, 2): x 0..=4, y 0..=3 inside the image (y 4 is past the edge).
    let v = run(
        &mut s,
        "pick.sample_image",
        json!({ "path": path, "x": 2, "y": 2, "size": 5 }),
    );
    assert_eq!(v["pixels"], 20);
    let [r, g, b, a] = rgba(&v);
    assert!((r - 80.0 / 255.0).abs() < 1e-12);
    assert!((g - 90.0 / 255.0).abs() < 1e-12);
    assert!((b - 100.0 / 255.0).abs() < 1e-12);
    assert_eq!(a, 1.0);

    // The corner: only 4 pixels are inside, one of them clear, so alpha is 3/4 and the
    // clear pixel adds no color.
    let v = run(
        &mut s,
        "pick.sample_image",
        json!({ "path": path, "x": 5, "y": 3, "size": 3 }),
    );
    assert_eq!(v["pixels"], 4);
    let [r, g, _, a] = rgba(&v);
    assert!((a - 0.75).abs() < 1e-12);
    assert!((r - (160.0 + 200.0 + 160.0) / 3.0 / 255.0).abs() < 1e-12);
    assert!((g - (120.0 + 120.0 + 180.0) / 3.0 / 255.0).abs() < 1e-12);

    assert_eq!(hex(&s), "#3584E4", "sampling is a query");
}

#[test]
fn sample_image_errors() {
    let dir = TempDir::new("m1-11-pick").unwrap();
    let path = write_test_png(&dir);
    let mut s = session();
    let bad = [
        json!({ "path": path, "x": 6, "y": 0 }),
        json!({ "path": path, "x": 0, "y": 4 }),
        json!({ "path": path, "x": 0, "y": 0, "size": 2 }),
        json!({ "path": path, "x": 0, "y": 0, "size": 7 }),
        json!({ "path": path, "x": -1, "y": 0 }),
        json!({ "path": path, "x": 0 }),
    ];
    for params in bad {
        assert_eq!(
            fails(&mut s, "pick.sample_image", params.clone()),
            ErrorCode::BadParams,
            "{params}"
        );
    }
    let err = s
        .execute("pick.sample_image", json!({ "path": path, "x": 9, "y": 9 }))
        .unwrap_err();
    assert!(err.message.contains("outside the 6x4 image"), "{err}");

    let missing = dir.path().join("missing.png");
    let code = fails(
        &mut s,
        "pick.sample_image",
        json!({ "path": missing, "x": 0, "y": 0 }),
    );
    assert_eq!(code, ErrorCode::NotFound);

    let junk = dir.path().join("junk.png");
    shade_fs::write(&junk, b"not a png", &shade_fs::Version::Absent).unwrap();
    let code = fails(
        &mut s,
        "pick.sample_image",
        json!({ "path": junk, "x": 0, "y": 0 }),
    );
    assert_eq!(code, ErrorCode::BadParams);
}

// ---------------------------------------------------------------------------------------------
// pick.copy and pick.paste through the Fixture clipboard.

use shade_platform::{ClipboardData, Fixture, Platform, Service};

fn with_fixture() -> (Fixture, Session) {
    let fx = Fixture::new();
    let s = session().with_platform(Platform::fixture(&fx));
    (fx, s)
}

fn clipboard_text(fx: &Fixture) -> Option<String> {
    match fx.clipboard() {
        Some(ClipboardData::Text(t)) => Some(t),
        _ => None,
    }
}

#[test]
fn copy_uses_a_format_a_starred_slot_or_the_first_starred() {
    let (fx, mut s) = with_fixture();
    run(
        &mut s,
        "settings.set",
        json!({ "key": "pick.starred_formats", "value": ["hex", "rgb"] }),
    );
    let v = run(&mut s, "pick.copy", json!({}));
    assert_eq!(v, json!({ "format": "hex", "text": "#3584E4" }));
    assert_eq!(clipboard_text(&fx).as_deref(), Some("#3584E4"));

    let v = run(&mut s, "pick.copy", json!({ "starred": 2 }));
    assert_eq!(v["format"], "rgb");
    assert_eq!(clipboard_text(&fx).as_deref(), Some("rgb(53, 132, 228)"));

    run(&mut s, "pick.copy", json!({ "format": "hsl" }));
    assert!(clipboard_text(&fx).unwrap().starts_with("hsl("));

    assert_eq!(
        fails(&mut s, "pick.copy", json!({ "starred": 3 })),
        ErrorCode::Disabled,
        "slot 3 is empty"
    );
    for bad in [
        json!({ "starred": 0 }),
        json!({ "starred": 4 }),
        json!({ "format": "hex", "starred": 1 }),
        json!({ "format": "css" }),
    ] {
        assert_eq!(
            fails(&mut s, "pick.copy", bad.clone()),
            ErrorCode::BadParams,
            "{bad}"
        );
    }
    assert!(
        !s.undo().can_undo(shade_engine::History::Pick),
        "copy is no edit"
    );
}

#[test]
fn ctrl_digits_copy_the_starred_formats() {
    let keymap = shade_engine::Keymap::builtin().unwrap();
    for n in 1..=3 {
        let b = keymap
            .resolve(shade_engine::Context::Pick, &format!("Ctrl+{n}"))
            .unwrap();
        assert_eq!(b.id, "pick.copy");
        assert_eq!(b.params, json!({ "starred": n }));
    }
}

#[test]
fn paste_sets_the_color_from_clipboard_text() {
    let (fx, mut s) = with_fixture();
    fx.set_clipboard(Some(ClipboardData::Text("color: rgb(255 0 0)".into())));
    let v = run(&mut s, "pick.paste", json!({}));
    assert_eq!(v["hex"], "#FF0000");
    assert_eq!(v["was"]["hex"], "#3584E4");
    run(&mut s, "pick.undo", json!({}));
    assert_eq!(hex(&s), "#3584E4");

    fx.set_clipboard(Some(ClipboardData::Text("no color here".into())));
    assert_eq!(fails(&mut s, "pick.paste", json!({})), ErrorCode::BadParams);
    fx.set_clipboard(None);
    assert_eq!(fails(&mut s, "pick.paste", json!({})), ErrorCode::NotFound);
    fx.set_clipboard(Some(ClipboardData::Files(vec![])));
    assert_eq!(fails(&mut s, "pick.paste", json!({})), ErrorCode::NotFound);
    fx.fail_next(Service::Clipboard, ErrorCode::PermissionDenied);
    assert_eq!(
        fails(&mut s, "pick.paste", json!({})),
        ErrorCode::PermissionDenied
    );
    assert_eq!(hex(&s), "#3584E4");
}
