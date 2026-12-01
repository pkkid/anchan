//! The Snap stage and canvas: synthetic drags through the harness draw annotations whose
//! render matches a fingerprint, select drags and keys edit them as one step each, the OSD
//! zooms, undoes and crops, a click on a shape opens Style (from Frame) or highlights its
//! layer, and a dropped file or Ctrl+V brings an image in.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use egui::{DroppedFile, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use shade_core::RgbaImage;
use shade_engine::Tool;
use shade_ui::Run;
use shade_ui::snap::stage::IMAGE_LABEL;
use shade_ui_kit::testing::TestUi;
use shade_ui_kit::{Scheme, assert_snapshot};

use crate::support::{App, WIDE, app, harness, sent};

/// The test image's size.
const W: u32 = 320;
const H: u32 = 200;

/// A PNG on disk, `<tag>.png` in a folder of its own (so the window title, which is the file
/// name, is the same on every run), removed on drop.
struct TempPng(PathBuf);

impl TempPng {
    /// A `W` x `H` gradient, so a misplaced annotation shows in the fingerprint.
    fn new(tag: &str) -> TempPng {
        let dir = std::env::temp_dir().join(format!("shade-M3.16-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{tag}.png"));
        let mut px = Vec::new();
        for y in 0..H {
            for x in 0..W {
                px.extend_from_slice(&[(x * 255 / W) as u8, (y * 255 / H) as u8, 160, 255]);
            }
        }
        let image = RgbaImage::new(W, H, px).unwrap();
        std::fs::write(&path, image.to_png().unwrap()).unwrap();
        TempPng(path)
    }

    fn path(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl Drop for TempPng {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        if let Some(dir) = self.0.parent() {
            let _ = std::fs::remove_dir(dir);
        }
    }
}

/// A file dropped on the window. Only its path is read.
#[derive(Debug)]
struct Dropped(PathBuf);

impl DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("the stage opens dropped files by path".into())
    }
}

/// The app with the test image open and its harness, settled.
fn editor(tag: &str) -> (App, TestUi<'static>, TempPng) {
    let app = app(Scheme::Dark, Tool::Snap);
    let png = TempPng::new(tag);
    let run = app
        .borrow_mut()
        .run("snap.open", json!({ "path": png.path() }));
    assert!(matches!(run, Run::Done(_)), "{run:?}");
    let ui = harness(&app, Scheme::Dark, WIDE);
    (app, ui, png)
}

/// The screen point over document pixel position `(x, y)`, from where the image is drawn.
fn at(ui: &TestUi<'_>, x: f32, y: f32) -> Pos2 {
    let rect = ui.get(IMAGE_LABEL).unwrap().rect();
    rect.min + Vec2::new(x, y) * (rect.width() / W as f32)
}

/// Feeds `events` one frame each, then lets the UI settle.
fn frames(ui: &mut TestUi<'_>, events: Vec<Event>) {
    for event in events {
        ui.harness().input_mut().events.push(event);
        ui.step();
    }
    ui.run().unwrap();
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// A primary drag between two document positions, in a few moves.
fn drag(ui: &mut TestUi<'_>, from: (f32, f32), to: (f32, f32)) {
    let (a, b) = (at(ui, from.0, from.1), at(ui, to.0, to.1));
    frames(
        ui,
        vec![
            Event::PointerMoved(a),
            button(a, true),
            Event::PointerMoved(a + (b - a) * 0.25),
            Event::PointerMoved(a + (b - a) * 0.6),
            Event::PointerMoved(b),
            button(b, false),
        ],
    );
}

fn annotations(app: &App) -> Vec<Value> {
    let state = app.borrow().session().snap().to_json();
    state["annotations"].as_array().cloned().unwrap_or_default()
}

fn tool(app: &App) -> Value {
    app.borrow().session().settings().get("snap.tool").unwrap()
}

/// The document as `snap.render` draws it at 1x.
fn rendered(app: &App) -> tiny_skia::Pixmap {
    let out = match app.borrow_mut().run("snap.render", json!({})) {
        Run::Done(v) => v,
        other => panic!("snap.render: {other:?}"),
    };
    let png = base64::engine::general_purpose::STANDARD
        .decode(out["png"].as_str().unwrap())
        .unwrap();
    tiny_skia::Pixmap::decode_png(&png).unwrap()
}

#[test]
fn drawing_an_arrow_and_a_rectangle_then_undo_renders_the_arrow() {
    let (app, mut ui, _png) = editor("draw");
    assert_eq!(
        ui.get(IMAGE_LABEL).unwrap().rect().width(),
        W as f32,
        "a small image fits at 1:1"
    );

    ui.press_key(Modifiers::NONE, Key::A).unwrap();
    assert_eq!(tool(&app), json!("arrow"), "the A key picks the arrow");
    drag(&mut ui, (40.0, 40.0), (200.0, 120.0));
    let arrow = annotations(&app);
    assert_eq!(arrow.len(), 1, "{arrow:?}");
    assert_eq!(arrow[0]["shape"]["kind"], "arrow");
    assert_eq!(arrow[0]["shape"]["start"], json!({ "x": 40.0, "y": 40.0 }));
    assert_eq!(arrow[0]["shape"]["end"], json!({ "x": 200.0, "y": 120.0 }));

    ui.press_key(Modifiers::NONE, Key::R).unwrap();
    assert_eq!(tool(&app), json!("rect"));
    drag(&mut ui, (60.0, 130.0), (280.0, 185.0));
    let both = annotations(&app);
    assert_eq!(both.len(), 2, "{both:?}");
    assert_eq!(
        both[1]["shape"]["rect"],
        json!({ "x": 60.0, "y": 130.0, "width": 220.0, "height": 55.0 })
    );

    // Ctrl+Z through the keymap: each drawn shape is one step.
    ui.press_key(Modifiers::CTRL, Key::Z).unwrap();
    assert!(sent(&app, "snap.undo", None));
    assert_eq!(annotations(&app), arrow, "undo takes the rectangle back");
    assert_snapshot!("snap-stage-arrow", &rendered(&app));
}

#[test]
fn a_select_drag_moves_as_one_step_and_delete_removes_the_selection() {
    let (app, mut ui, _png) = editor("select");
    ui.press_key(Modifiers::NONE, Key::A).unwrap();
    drag(&mut ui, (40.0, 40.0), (200.0, 120.0));
    let drawn = annotations(&app);

    ui.press_key(Modifiers::NONE, Key::V).unwrap();
    assert_eq!(tool(&app), json!("select"));
    // Grab the arrow halfway along (the default curve bends near there, so aim at the tail).
    drag(&mut ui, (42.0, 41.0), (72.0, 61.0));
    let moved = annotations(&app);
    assert_eq!(moved[0]["shape"]["start"], json!({ "x": 70.0, "y": 60.0 }));
    assert_eq!(moved[0]["shape"]["end"], json!({ "x": 230.0, "y": 140.0 }));
    let id = moved[0]["id"].clone();
    let selection = app.borrow().session().snap().to_json()["selection"].clone();
    assert_eq!(selection, json!([id]));
    assert!(ui.has(IMAGE_LABEL));

    ui.press_key(Modifiers::NONE, Key::Delete).unwrap();
    assert!(annotations(&app).is_empty(), "Delete removes the selection");

    ui.click("Undo").unwrap();
    assert_eq!(annotations(&app), moved, "the OSD undoes the delete");
    ui.click("Undo").unwrap();
    assert_eq!(annotations(&app), drawn, "the whole move undoes at once");
}

#[test]
fn a_drag_uploads_only_what_changed_and_shows_what_a_full_upload_shows() {
    let (app, mut ui, _png) = editor("partial");
    ui.press_key(Modifiers::NONE, Key::R).unwrap();
    drag(&mut ui, (40.0, 40.0), (140.0, 100.0));
    ui.press_key(Modifiers::NONE, Key::V).unwrap();
    // Each move of this drag edits the document and uploads only the box that changed.
    drag(&mut ui, (40.0, 70.0), (95.0, 120.0));
    ui.press_key(Modifiers::NONE, Key::Escape).unwrap();
    let moved = annotations(&app);
    assert_eq!(
        moved[0]["shape"]["rect"],
        json!({ "x": 95.0, "y": 90.0, "width": 100.0, "height": 60.0 })
    );
    assert!(
        app.borrow()
            .session()
            .snap_preview()
            .unwrap()
            .changed()
            .is_some(),
        "the last frames were partial uploads"
    );
    ui.click("Fit").unwrap();
    let partial = ui.render().unwrap();
    // A zoom away and back renders at a new size and uploads the whole texture again.
    ui.click("Zoom in").unwrap();
    ui.click("Fit").unwrap();
    let whole = ui.render().unwrap();
    assert!(
        partial.data() == whole.data(),
        "the partly updated texture differs from a whole upload"
    );
}

#[test]
fn the_osd_and_ctrl_wheel_zoom_and_fit_brings_it_back() {
    let (app, mut ui, png) = editor("zoom");
    let width = |ui: &TestUi<'_>| ui.get(IMAGE_LABEL).unwrap().rect().width();
    assert_eq!(width(&ui), W as f32);
    assert!(ui.has("100%"), "the zoom shows beside the OSD");

    ui.click("Zoom in").unwrap();
    assert!((width(&ui) - W as f32 * 1.25).abs() < 0.5, "{}", width(&ui));
    assert!(ui.has("125%"));

    let over = at(&ui, 100.0, 100.0);
    ui.harness()
        .input_mut()
        .events
        .push(Event::PointerMoved(over));
    ui.step();
    ui.harness().event_modifiers(
        Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: Vec2::new(0.0, 1.0),
            modifiers: Modifiers::CTRL,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        },
        Modifiers::CTRL,
    );
    ui.run().unwrap();
    assert!(width(&ui) > W as f32 * 1.25 + 1.0, "Ctrl+wheel zooms in");

    ui.click("Fit").unwrap();
    assert_eq!(width(&ui), W as f32);

    // Opening the same file again is a new document: it comes back at Fit.
    ui.click("Zoom in").unwrap();
    let reopen = app
        .borrow_mut()
        .run("snap.open", json!({ "path": png.path() }));
    assert!(matches!(reopen, Run::Done(_)), "{reopen:?}");
    ui.run().unwrap();
    assert_eq!(width(&ui), W as f32, "a reopened image fits");
}

#[test]
fn a_middle_drag_pans_through_its_release_even_in_one_frame() {
    let (_app, mut ui, _png) = editor("pan");
    let left = |ui: &TestUi<'_>| ui.get(IMAGE_LABEL).unwrap().rect().left();
    let start = left(&ui);
    let from = at(&ui, 100.0, 100.0);
    let middle = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Middle,
        pressed,
        modifiers: Modifiers::NONE,
    };
    // Press, a move off the stage and the release, all in one frame.
    let far = from + Vec2::new(-400.0, 0.0);
    ui.harness().input_mut().events.extend([
        Event::PointerMoved(from),
        middle(from, true),
        Event::PointerMoved(far),
        middle(far + Vec2::new(-50.0, 0.0), false),
    ]);
    ui.run().unwrap();
    assert_eq!(
        left(&ui),
        start - 450.0,
        "the whole drag pans, release included"
    );
}

#[test]
fn a_secondary_press_mid_drag_does_not_lose_the_release() {
    let (app, mut ui, _png) = editor("secondary");
    ui.press_key(Modifiers::NONE, Key::R).unwrap();
    let (a, b) = (at(&ui, 20.0, 20.0), at(&ui, 120.0, 90.0));
    let secondary = |pressed| Event::PointerButton {
        pos: b,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frames(
        &mut ui,
        vec![
            Event::PointerMoved(a),
            button(a, true),
            Event::PointerMoved(b),
            secondary(true),
            secondary(false),
            button(b, false),
        ],
    );
    let drawn = annotations(&app);
    assert_eq!(drawn.len(), 1, "{drawn:?}");
    // The drag is over: moving on changes nothing.
    let away = at(&ui, 200.0, 150.0);
    frames(&mut ui, vec![Event::PointerMoved(away)]);
    assert_eq!(annotations(&app), drawn);
}

#[test]
fn cropping_shows_apply_and_reset_in_the_osd() {
    let (app, mut ui, _png) = editor("crop");
    let crop = app.borrow_mut().run(
        "snap.crop.set",
        json!({ "target": "shot", "rect": { "x": 20, "y": 10, "width": 240, "height": 160 } }),
    );
    assert!(matches!(crop, Run::Done(_)), "{crop:?}");
    ui.press_key(Modifiers::NONE, Key::C).unwrap();
    assert_eq!(tool(&app), json!("crop"));
    ui.run().unwrap();
    assert_eq!(
        ui.get(IMAGE_LABEL).unwrap().rect().width(),
        240.0,
        "the stage shows the cropped render"
    );
    // Each OSD icon button is still found by its accessible name (the tooltip).
    for label in [
        "Zoom out",
        "Fit",
        "Actual size",
        "Zoom in",
        "Undo",
        "Redo",
        "Delete selection",
        "Crop the whole export",
        "Apply",
        "Reset",
    ] {
        assert!(ui.has(label), "the OSD has {label:?}");
    }
    let image = ui.render().unwrap();
    assert_snapshot!("snap-stage-crop", &image);

    ui.click("Reset").unwrap();
    assert!(sent(&app, "snap.crop.reset", None));
    let state = app.borrow().session().snap().to_json();
    assert_eq!(state["crop"]["shot"], Value::Null);
    ui.run().unwrap();
    assert_eq!(ui.get(IMAGE_LABEL).unwrap().rect().width(), W as f32);

    ui.press_key(Modifiers::NONE, Key::V).unwrap();
    assert!(!ui.has("Apply"), "Apply and Reset show only while cropping");
}

#[test]
fn a_dropped_file_opens_on_the_start_screen_and_over_an_image() {
    let app = app(Scheme::Dark, Tool::Snap);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    assert!(ui.has("Take a screenshot"));
    let png = TempPng::new("drop");
    ui.harness()
        .input_mut()
        .dropped_files
        .push(Arc::new(Dropped(png.0.clone())));
    ui.run().unwrap();
    assert!(sent(&app, "snap.open", Some(json!({ "path": png.path() }))));
    assert!(ui.has(IMAGE_LABEL), "the image is on the stage");
    let path = app.borrow().session().snap().path().map(Path::to_path_buf);
    assert_eq!(path, Some(png.0.clone()));

    let other = TempPng::new("drop-again");
    ui.harness()
        .input_mut()
        .dropped_files
        .push(Arc::new(Dropped(other.0.clone())));
    ui.run().unwrap();
    let path = app.borrow().session().snap().path().map(Path::to_path_buf);
    assert_eq!(path, Some(other.0.clone()), "a drop replaces the image");
}

#[test]
fn ctrl_v_pastes_the_clipboard_image() {
    let (app, mut ui, _png) = editor("paste");
    // Put the image on the Fixture clipboard the way the user would: Copy.
    let copy = app.borrow_mut().run("snap.copy", json!({}));
    assert!(matches!(copy, Run::Started(_)), "{copy:?}");
    ui.run().unwrap();
    let new = app.borrow_mut().run("snap.new", json!({}));
    assert!(matches!(new, Run::Done(_)), "{new:?}");
    ui.run().unwrap();
    assert!(ui.has("Take a screenshot"));

    ui.press_key(Modifiers::CTRL, Key::V).unwrap();
    ui.run().unwrap();
    assert!(sent(&app, "snap.paste", None));
    let state = app.borrow().session().snap().to_json();
    assert_eq!(
        (state["width"].clone(), state["height"].clone()),
        (json!(W), json!(H))
    );
    assert_eq!(state["path"], Value::Null, "a paste is not tied to a file");
    assert!(ui.has(IMAGE_LABEL));
}

#[test]
fn typing_with_the_text_tool_adds_shifted_text_and_draws_the_caret() {
    let (app, mut ui, _png) = editor("text");
    ui.press_key(Modifiers::NONE, Key::T).unwrap();
    assert_eq!(tool(&app), json!("text"));
    let p = at(&ui, 40.0, 60.0);
    frames(
        &mut ui,
        vec![Event::PointerMoved(p), button(p, true), button(p, false)],
    );
    // Characters come from text events: capitals, spaces and punctuation, and tool letters
    // (v is select) insert instead of switching tools.
    frames(&mut ui, vec![Event::Text("Hi v!".into())]);
    let text = annotations(&app);
    assert_eq!(text.len(), 1, "{text:?}");
    assert_eq!(text[0]["shape"]["kind"], "text");
    assert_eq!(text[0]["shape"]["text"], "Hi v!");
    assert_eq!(text[0]["shape"]["origin"], json!({ "x": 40.0, "y": 60.0 }));
    assert_eq!(tool(&app), json!("text"), "v typed into the text");
    // A real keyboard sends the key and its text; the text is what inserts.
    frames(
        &mut ui,
        vec![
            Event::Key {
                key: Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            Event::Text("a".into()),
            // AltGr arrives as Ctrl+Alt with the character it composes.
            Event::Key {
                key: Key::Q,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::CTRL | Modifiers::ALT,
            },
            Event::Text("@".into()),
        ],
    );
    assert_eq!(
        annotations(&app)[0]["shape"]["text"],
        "Hi v!a@",
        "inserted once"
    );
    ui.press_key(Modifiers::NONE, Key::Backspace).unwrap();
    ui.press_key(Modifiers::NONE, Key::Backspace).unwrap();

    // Shift+Left twice selects "v!"; the stage tints it and draws the caret before it.
    ui.press_key(Modifiers::SHIFT, Key::ArrowLeft).unwrap();
    ui.press_key(Modifiers::SHIFT, Key::ArrowLeft).unwrap();
    ui.run().unwrap();
    let image = ui.render().unwrap();
    assert_snapshot!("snap-stage-text", &image);

    // Typing replaces the selection. The first character added the text; every later change
    // is one coalesced step.
    frames(&mut ui, vec![Event::Text("there".into())]);
    assert_eq!(annotations(&app)[0]["shape"]["text"], "Hi there");
    ui.press_key(Modifiers::NONE, Key::Escape).unwrap();
    ui.press_key(Modifiers::CTRL, Key::Z).unwrap();
    assert_eq!(
        annotations(&app)[0]["shape"]["text"],
        "H",
        "the edits undo at once"
    );
    ui.press_key(Modifiers::CTRL, Key::Z).unwrap();
    assert!(annotations(&app).is_empty(), "then the add");

    // With no text being edited, a letter's text event is a tool shortcut.
    frames(&mut ui, vec![Event::Text("v".into())]);
    assert_eq!(tool(&app), json!("select"));
}

#[test]
fn the_eyedropper_picks_for_the_previous_tool_and_returns_to_it() {
    let (app, mut ui, _png) = editor("eyedropper");
    ui.press_key(Modifiers::NONE, Key::P).unwrap();
    assert_eq!(tool(&app), json!("pen"));
    ui.press_key(Modifiers::NONE, Key::I).unwrap();
    assert_eq!(tool(&app), json!("eyedropper"));
    // The gradient at (160, 100) is (127, 127, 160).
    let p = at(&ui, 160.5, 100.5);
    frames(
        &mut ui,
        vec![Event::PointerMoved(p), button(p, true), button(p, false)],
    );
    let pen = app
        .borrow()
        .session()
        .settings()
        .get("snap.style.pen")
        .unwrap();
    let want = json!([
        (160 * 255 / W) as f64 / 255.0,
        (100 * 255 / H) as f64 / 255.0,
        160.0 / 255.0
    ]);
    let got = &pen["color"];
    let channels = ["r", "g", "b"].map(|c| got[c].as_f64().unwrap_or(-1.0));
    for (i, c) in channels.iter().enumerate() {
        assert!(
            (c - want[i].as_f64().unwrap()).abs() < 1e-6,
            "the pen got the pixel: {got}"
        );
    }
    assert!(sent(&app, "snap.tool.style.set", None));
    assert_eq!(tool(&app), json!("pen"), "the pick returns to the pen");
}

#[test]
fn the_osd_crops_the_whole_export_with_the_image_target() {
    let (app, mut ui, _png) = editor("crop-image");
    ui.press_key(Modifiers::NONE, Key::C).unwrap();
    ui.run().unwrap();
    ui.click("Crop the whole export").unwrap();
    ui.run().unwrap();
    drag(&mut ui, (20.0, 10.0), (220.0, 150.0));
    ui.press_key(Modifiers::NONE, Key::Enter).unwrap();
    let state = app.borrow().session().snap().to_json();
    assert_eq!(state["crop"]["shot"], Value::Null, "{state}");
    assert_eq!(
        state["crop"]["image"],
        json!({ "x": 20, "y": 10, "width": 200, "height": 140 })
    );

    // Back to the screenshot: the next crop is a shot crop.
    ui.click("Crop the whole export").unwrap();
    ui.run().unwrap();
    ui.click("Reset").unwrap();
    ui.run().unwrap();
    drag(&mut ui, (10.0, 10.0), (110.0, 60.0));
    ui.click("Apply").unwrap();
    let state = app.borrow().session().snap().to_json();
    assert_eq!(
        state["crop"]["shot"],
        json!({ "x": 10, "y": 10, "width": 100, "height": 50 })
    );
}

#[test]
fn the_image_target_crops_in_export_pixels_with_a_padded_frame() {
    let (app, mut ui, _png) = editor("crop-padded");
    let pad = app
        .borrow_mut()
        .run("snap.frame.padding.set", json!({ "percent": 10 }));
    assert!(matches!(pad, Run::Done(_)), "{pad:?}");
    // Where the source's top left lands in the export at 1x.
    let out = match app.borrow_mut().run("snap.render", json!({})) {
        Run::Done(v) => v,
        other => panic!("snap.render: {other:?}"),
    };
    let (e, f) = (
        out["transform"][4].as_f64().unwrap(),
        out["transform"][5].as_f64().unwrap(),
    );
    assert!(e > 0.0 && f > 0.0, "the frame pads the source: {out}");
    ui.run().unwrap();
    ui.press_key(Modifiers::NONE, Key::C).unwrap();
    ui.run().unwrap();
    ui.click("Crop the whole export").unwrap();
    ui.run().unwrap();
    // The stage shows the whole export; drag from the padding into the source, in export
    // pixels.
    let rect = ui.get(IMAGE_LABEL).unwrap().rect();
    let k = rect.width() / out["width"].as_f64().unwrap() as f32;
    let export = |x: f32, y: f32| rect.min + Vec2::new(x, y) * k;
    let (a, b) = (export(10.0, 10.0), export(110.0, 60.0));
    frames(
        &mut ui,
        vec![
            Event::PointerMoved(a),
            button(a, true),
            Event::PointerMoved(a + (b - a) * 0.5),
            Event::PointerMoved(b),
            button(b, false),
        ],
    );
    ui.press_key(Modifiers::NONE, Key::Enter).unwrap();
    let state = app.borrow().session().snap().to_json();
    assert_eq!(
        state["crop"]["image"],
        json!({ "x": 10, "y": 10, "width": 100, "height": 50 }),
        "{state}"
    );
}

#[test]
fn a_rotated_document_crops_the_screenshot_only() {
    let (app, mut ui, _png) = editor("crop-rotated");
    ui.press_key(Modifiers::NONE, Key::C).unwrap();
    ui.run().unwrap();
    ui.click("Crop the whole export").unwrap();
    ui.run().unwrap();
    let turn = app
        .borrow_mut()
        .run("snap.rotate", json!({ "quarter_turns": 1 }));
    assert!(matches!(turn, Run::Done(_)), "{turn:?}");
    ui.run().unwrap();
    assert!(
        !ui.has("Crop the whole export"),
        "the whole export is not croppable when rotated"
    );
    assert!(ui.has("Apply") && ui.has("Reset"));
    let rect = ui.get(IMAGE_LABEL).unwrap().rect();
    let (a, b) = (
        rect.min + Vec2::splat(10.0),
        rect.min + Vec2::new(110.0, 60.0),
    );
    frames(
        &mut ui,
        vec![
            Event::PointerMoved(a),
            button(a, true),
            Event::PointerMoved(b),
            button(b, false),
        ],
    );
    ui.press_key(Modifiers::NONE, Key::Enter).unwrap();
    let state = app.borrow().session().snap().to_json();
    assert_eq!(state["crop"]["image"], Value::Null, "{state}");
    assert!(
        state["crop"]["shot"].is_object(),
        "the screenshot crops: {state}"
    );
}

/// A primary click at document position `(x, y)`.
fn click_at(ui: &mut TestUi<'_>, x: f32, y: f32) {
    let p = at(ui, x, y);
    frames(
        ui,
        vec![Event::PointerMoved(p), button(p, true), button(p, false)],
    );
}

/// Whether any node's label starts with `prefix`.
fn shows(ui: &mut TestUi<'_>, prefix: &str) -> bool {
    ui.harness()
        .query_all_by(|n| n.label().is_some_and(|l| l.starts_with(prefix)))
        .next()
        .is_some()
}

fn selection(app: &App) -> Value {
    app.borrow().session().snap().to_json()["selection"].clone()
}

#[test]
fn a_click_on_the_stage_shows_the_shape_in_style_or_highlights_its_layer() {
    let (app, mut ui, _png) = editor("pick");
    ui.press_key(Modifiers::NONE, Key::A).unwrap();
    drag(&mut ui, (20.0, 20.0), (60.0, 30.0));
    ui.press_key(Modifiers::NONE, Key::R).unwrap();
    drag(&mut ui, (100.0, 60.0), (260.0, 170.0));
    let drawn = annotations(&app);
    let (arrow, rect) = (drawn[0]["id"].clone(), drawn[1]["id"].clone());
    ui.press_key(Modifiers::NONE, Key::V).unwrap();
    click_at(&mut ui, 300.0, 190.0);
    assert_eq!(selection(&app), json!([]));

    // Frame open: a click inside the unfilled rectangle selects it and Style shows it.
    ui.click("Frame").unwrap();
    assert!(ui.has("Frame tab"));
    click_at(&mut ui, 180.0, 115.0);
    assert_eq!(selection(&app), json!([rect]));
    assert!(ui.has("Style tab"), "the inspector switched to Style");
    assert!(!ui.has("Frame tab"));
    assert!(ui.has("1 selected"));
    assert!(
        shows(&mut ui, "Corners"),
        "the rectangle's own style rows show"
    );

    // Already selected: a click on it still brings Style back from Frame.
    ui.click("Frame").unwrap();
    assert!(ui.has("Frame tab"));
    click_at(&mut ui, 180.0, 115.0);
    assert_eq!(selection(&app), json!([rect]));
    assert!(
        ui.has("Style tab"),
        "a click on the selected shape opens Style"
    );

    // Layers open: it stays, and the clicked shape's row is the highlighted one.
    ui.click("Layers").unwrap();
    click_at(&mut ui, 40.0, 25.0);
    assert_eq!(selection(&app), json!([arrow]));
    assert!(ui.has("Layers tab"), "Layers stays open");
    let row = |ui: &mut TestUi<'_>, prefix: &str| {
        let node = ui
            .harness()
            .query_all_by(|n| n.label().is_some_and(|l| l.starts_with(prefix)))
            .next()
            .unwrap();
        node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
    };
    assert!(row(&mut ui, "Arrow,"), "the arrow row is highlighted");
    assert!(!row(&mut ui, "Rectangle,"));
    // Style stays put too.
    ui.click("Style").unwrap();
    click_at(&mut ui, 180.0, 115.0);
    assert!(ui.has("Style tab") && shows(&mut ui, "Corners"));
}

#[test]
fn deleting_the_top_badge_then_clicking_shows_its_number_again() {
    let (app, mut ui, _png) = editor("numbers");
    ui.press_key(Modifiers::NONE, Key::N).unwrap();
    for x in [40.0, 120.0, 200.0] {
        click_at(&mut ui, x, 40.0);
    }
    ui.press_key(Modifiers::NONE, Key::V).unwrap();
    click_at(&mut ui, 200.0, 40.0);
    let top = annotations(&app)[2]["id"].clone();
    assert_eq!(selection(&app), json!([top]));
    ui.press_key(Modifiers::NONE, Key::Delete).unwrap();
    assert_eq!(annotations(&app).len(), 2);

    ui.press_key(Modifiers::NONE, Key::N).unwrap();
    click_at(&mut ui, 200.0, 120.0);
    let numbers: Vec<Option<usize>> = {
        let app = app.borrow();
        let doc = app.session().snap().document().unwrap();
        doc.annotations()
            .iter()
            .map(|a| doc.number_of(a.id))
            .collect()
    };
    assert_eq!(numbers, [Some(1), Some(2), Some(3)]);
    // The stage, updated in parts, shows what a whole upload shows.
    let partial = ui.render().unwrap();
    ui.click("Zoom in").unwrap();
    ui.click("Fit").unwrap();
    assert!(ui.render().unwrap().data() == partial.data());
}

/// The stage's preview pixels now.
fn preview_pixels(app: &App) -> Vec<u8> {
    app.borrow()
        .session()
        .snap_preview()
        .unwrap()
        .pixels()
        .to_vec()
}

#[test]
fn the_shape_being_drawn_shows_as_it_will_be_added_in_the_frame_that_drew_it() {
    let (app, mut ui, _png) = editor("draft");
    // A shape under the others, for the highlighter to tint and the hide to blur.
    ui.press_key(Modifiers::NONE, Key::R).unwrap();
    drag(&mut ui, (60.0, 50.0), (200.0, 140.0));
    let run = app.borrow_mut().run(
        "snap.tool.style.set",
        json!({ "tool": "hide", "style": { "mode": "blur" } }),
    );
    assert!(matches!(run, Run::Done(_)), "{run:?}");
    for (key, what) in [
        (Key::A, "arrow"),
        (Key::L, "line"),
        (Key::H, "highlighter"),
        (Key::B, "hide"),
    ] {
        ui.press_key(Modifiers::NONE, key).unwrap();
        let count = annotations(&app).len();
        let untouched = preview_pixels(&app);
        let (a, b) = (at(&ui, 40.0, 40.0), at(&ui, 230.0, 160.0));
        // One frame per event and no settling: each frame must show its own move.
        for event in [
            Event::PointerMoved(a),
            button(a, true),
            Event::PointerMoved(a + (b - a) * 0.5),
            Event::PointerMoved(b),
        ] {
            ui.harness().input_mut().events.push(event);
            ui.step();
        }
        let drawing = preview_pixels(&app);
        assert_eq!(
            annotations(&app).len(),
            count,
            "{what}: nothing is added mid-drag"
        );
        assert!(drawing != untouched, "{what}: the shape being drawn shows");
        ui.harness().input_mut().events.push(button(b, false));
        ui.step();
        ui.run().unwrap();
        assert_eq!(
            annotations(&app).len(),
            count + 1,
            "{what}: added on release"
        );
        assert!(
            preview_pixels(&app) == drawing,
            "{what}: the last frame of the drag is exactly the added shape"
        );
        // Esc mid-drag drops the shape and its pixels.
        ui.harness().input_mut().events.push(button(a, true));
        ui.step();
        ui.harness().input_mut().events.push(Event::PointerMoved(b));
        ui.step();
        let added = annotations(&app);
        ui.press_key(Modifiers::NONE, Key::Escape).unwrap();
        ui.harness().input_mut().events.push(button(b, false));
        ui.step();
        ui.run().unwrap();
        assert_eq!(annotations(&app), added, "{what}: Esc adds nothing");
        assert!(
            preview_pixels(&app) == drawing,
            "{what}: Esc leaves no trace"
        );
    }
}
