//! The Snap screen: the start screen (snapshot, capture params per card and option, the hidden
//! window around a capture, the defaults in the inspector, Open), and the editor slots once a
//! document is open.

use std::path::PathBuf;

use egui::{ViewportCommand, ViewportId};
use egui_kittest::kittest::NodeT;
use serde_json::json;
use shade_core::{Color, RgbaImage};
use shade_engine::Tool;
use shade_ui::snap::{RAIL, open_dialog};
use shade_ui_kit::testing::TestUi;
use shade_ui_kit::{Scheme, assert_snapshot};

use crate::support::{App, WIDE, app, harness, sent};

/// The viewport commands the last frame sent to the main window.
fn root_commands(ui: &mut TestUi<'static>) -> Vec<ViewportCommand> {
    ui.harness()
        .output()
        .viewport_output
        .get(&ViewportId::ROOT)
        .map(|v| v.commands.clone())
        .unwrap_or_default()
}

/// Clicks `label` and runs a fixed number of frames: a failed capture's toast keeps
/// animating, so the UI does not settle.
fn click(ui: &mut TestUi<'static>, label: &str) {
    ui.get(label).unwrap().click();
    for _ in 0..8 {
        ui.step();
    }
}

/// The last `snap.capture` params sent.
fn last_capture(app: &App) -> Option<serde_json::Value> {
    app.borrow()
        .dispatcher()
        .sent()
        .filter(|(id, _)| *id == "snap.capture")
        .last()
        .map(|(_, p)| p.clone())
}

/// A PNG on disk for `snap.open`, removed on drop.
struct TempPng(PathBuf);

impl TempPng {
    fn new(tag: &str) -> TempPng {
        let path =
            std::env::temp_dir().join(format!("shade-M3.15-{tag}-{}.png", std::process::id()));
        let image = RgbaImage::filled(64, 48, Color::from_rgba8(200, 40, 40, 255)).unwrap();
        std::fs::write(&path, image.to_png().unwrap()).unwrap();
        TempPng(path)
    }
}

impl Drop for TempPng {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn start_screen_snapshot_matches() {
    let app = app(Scheme::Dark, Tool::Snap);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let image = ui.render().unwrap();
    assert_snapshot!("snap-start", &image);
}

#[test]
fn start_screen_has_the_cards_options_and_defaults_but_no_editor() {
    let app = app(Scheme::Dark, Tool::Snap);
    let ui = harness(&app, Scheme::Dark, WIDE);
    for label in [
        "Take a screenshot",
        "Area",
        "Window",
        "Screen",
        "0s",
        "3s",
        "5s",
        "10s",
        "Include pointer",
        "Recent screenshots",
        "Open",
        "Defaults for new screenshots",
        "Look: None",
        "Copy to clipboard on capture",
        "Save to Pictures/Screenshots",
        "Open editor after capture",
    ] {
        assert!(ui.has(label), "the start screen shows {label:?}");
    }
    for label in ["Style", "Frame", "Layers", "Select", "Arrow", "New capture"] {
        assert!(!ui.has(label), "no {label:?} without an image");
    }
}

#[test]
fn each_card_sends_its_mode_with_the_options() {
    let app = app(Scheme::Dark, Tool::Snap);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    for (card, mode) in [("Area", "area"), ("Window", "window"), ("Screen", "screen")] {
        click(&mut ui, card);
        assert_eq!(
            last_capture(&app),
            Some(json!({ "mode": mode, "delay_ms": 0, "pointer": false })),
            "{card}"
        );
    }

    for (segment, ms) in [("3s", 3000), ("5s", 5000), ("10s", 10000)] {
        click(&mut ui, segment);
        click(&mut ui, "Area");
        assert_eq!(
            last_capture(&app),
            Some(json!({ "mode": "area", "delay_ms": ms, "pointer": false })),
            "{segment}"
        );
    }

    click(&mut ui, "0s");
    click(&mut ui, "Include pointer");
    click(&mut ui, "Screen");
    assert_eq!(
        last_capture(&app),
        Some(json!({ "mode": "screen", "delay_ms": 0, "pointer": true }))
    );
}

#[test]
fn the_cards_fit_the_narrowest_window() {
    let app = app(Scheme::Dark, Tool::Snap);
    let mut ui = harness(&app, Scheme::Dark, egui::Vec2::new(360.0, 600.0));
    let stage_right = 360.0;
    for card in ["Area", "Window", "Screen"] {
        let rect = ui.get(card).unwrap().rect();
        assert!(
            rect.max.x <= stage_right && rect.width() > 0.0,
            "{card}: {rect:?}"
        );
    }
    click(&mut ui, "Screen");
    assert_eq!(
        last_capture(&app),
        Some(json!({ "mode": "screen", "delay_ms": 0, "pointer": false }))
    );
}

#[test]
fn the_window_hides_before_the_capture_and_comes_back_after() {
    let app = app(Scheme::Dark, Tool::Snap);
    let mut ui = harness(&app, Scheme::Dark, WIDE);

    ui.get("Window").unwrap().click();
    ui.step();
    assert!(sent(&app, "snap.capture", None), "queued this frame");
    let hide = root_commands(&mut ui);
    assert!(
        hide.contains(&ViewportCommand::Visible(false)),
        "the click hides the window: {hide:?}"
    );
    assert!(hide.contains(&ViewportCommand::RequestPaintWhileHidden));
    assert!(
        app.borrow().dispatcher().busy().is_some(),
        "the capture has not run yet, so the hide lands first"
    );

    // The busy frame, then the frame that runs the capture. The fixture has no screen, so it
    // fails; the window comes back all the same.
    let mut shown = Vec::new();
    for _ in 0..3 {
        ui.step();
        shown.extend(root_commands(&mut ui));
        if app.borrow().dispatcher().busy().is_none() {
            break;
        }
    }
    assert_eq!(app.borrow().dispatcher().busy(), None, "the capture ran");
    ui.step();
    shown.extend(root_commands(&mut ui));
    assert!(
        shown.contains(&ViewportCommand::Visible(true)),
        "the window is back: {shown:?}"
    );
    assert!(shown.contains(&ViewportCommand::Focus));
    assert!(
        app.borrow().dispatcher().toasts().current().is_some(),
        "the failure is a toast"
    );
}

#[test]
fn the_inspector_switches_set_the_after_capture_settings() {
    let app = app(Scheme::Dark, Tool::Snap);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    // Defaults: copy on, save off, open the editor on.
    ui.click("Copy to clipboard on capture").unwrap();
    assert!(sent(
        &app,
        "settings.set",
        Some(json!({ "key": "snap.after_capture.copy", "value": false }))
    ));
    ui.click("Save to Pictures/Screenshots").unwrap();
    assert!(sent(
        &app,
        "settings.set",
        Some(json!({ "key": "snap.after_capture.save", "value": true }))
    ));
    ui.click("Open editor after capture").unwrap();
    assert!(sent(
        &app,
        "settings.set",
        Some(json!({ "key": "snap.after_capture.open_editor", "value": false }))
    ));
    let settings = app.borrow();
    let get = |k: &str| settings.session().settings().get(k).unwrap();
    assert_eq!(get("snap.after_capture.copy"), json!(false));
    assert_eq!(get("snap.after_capture.save"), json!(true));
    assert_eq!(get("snap.after_capture.open_editor"), json!(false));
}

#[test]
fn a_look_card_sets_the_default_look() {
    let app = app(Scheme::Dark, Tool::Snap);
    let png = TempPng::new("look");
    let path = png.0.to_string_lossy().into_owned();
    // Save a Look from an open document, then go back to the start screen.
    for (id, params) in [
        ("snap.open", json!({ "path": path })),
        ("snap.look.save", json!({ "name": "Night" })),
        ("snap.new", json!({})),
    ] {
        let run = app.borrow_mut().run(id, params);
        assert!(matches!(run, shade_ui::Run::Done(_)), "{id}: {run:?}");
    }
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Look: Night").unwrap();
    assert!(sent(
        &app,
        "settings.set",
        Some(json!({ "key": "snap.default_look", "value": "Night" }))
    ));
    ui.click("Look: None").unwrap();
    assert!(sent(
        &app,
        "settings.set",
        Some(json!({ "key": "snap.default_look", "value": "" }))
    ));
}

#[test]
fn open_asks_for_a_file_and_a_cancel_changes_nothing() {
    let app = app(Scheme::Dark, Tool::Snap);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Open").unwrap();
    assert!(sent(&app, "app.choose_file", Some(open_dialog())));
    // The fixture's file chooser answers `cancelled`: no toast, no open.
    assert!(!sent(&app, "snap.open", None));
    assert!(app.borrow().dispatcher().toasts().current().is_none());
    assert!(ui.has("Take a screenshot"));
}

#[test]
fn an_open_document_shows_the_editor_slots() {
    let app = app(Scheme::Dark, Tool::Snap);
    let png = TempPng::new("editor");
    let path = png.0.to_string_lossy().into_owned();
    let run = app.borrow_mut().run("snap.open", json!({ "path": path }));
    assert!(matches!(run, shade_ui::Run::Done(_)), "{run:?}");
    let mut ui = harness(&app, Scheme::Dark, WIDE);

    let name = png.0.file_name().unwrap().to_string_lossy().into_owned();
    for label in [
        name.as_str(),
        "New capture",
        "Open",
        "Style",
        "Frame",
        "Layers",
        "Snap stage",
        "Style tab",
    ] {
        assert!(ui.has(label), "the editor shows {label:?}");
    }
    let subtitle = ui.get(&name).unwrap().accesskit_node().description();
    assert_eq!(
        subtitle.as_deref(),
        Some("64 × 48"),
        "the size is the subtitle"
    );
    for tool in RAIL {
        assert!(ui.has(tool.name), "the rail has {}", tool.name);
    }
    assert!(!ui.has("Take a screenshot"));

    ui.click("Frame").unwrap();
    assert!(ui.has("Frame tab"));
    ui.click("Layers").unwrap();
    assert!(ui.has("Layers tab"));

    ui.click("Arrow").unwrap();
    assert!(sent(
        &app,
        "snap.tool.set",
        Some(json!({ "tool": "arrow" }))
    ));
    assert_eq!(
        app.borrow().session().settings().get("snap.tool").unwrap(),
        json!("arrow")
    );

    ui.click("New capture").unwrap();
    assert!(sent(&app, "snap.new", None));
    assert!(ui.has("Take a screenshot"), "back on the start screen");
    assert!(!ui.has("Style"));
}

#[test]
fn rail_keys_match_the_ux_guidelines() {
    let keys: String = RAIL.iter().map(|t| t.key).collect();
    assert_eq!(keys, "VPHLAROTNBCI");
    let tools: Vec<&str> = RAIL.iter().map(|t| t.id).collect();
    assert_eq!(
        tools,
        [
            "select",
            "pen",
            "highlighter",
            "line",
            "arrow",
            "rect",
            "oval",
            "text",
            "number",
            "hide",
            "crop",
            "eyedropper"
        ]
    );
}
