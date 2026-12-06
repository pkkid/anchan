//! The Snap screen: the start screen (snapshot, capture params per card and option, the hidden
//! window around a capture, the defaults in the inspector, Open), and the editor slots once a
//! document is open.

use anchan_core::Color;
use anchan_engine::Tool;
use anchan_ui::shell::GRID_COLUMNS;
use anchan_ui::snap::{RAIL, open_dialog};
use anchan_ui_kit::{Scheme, assert_snapshot};
use egui::ViewportCommand;
use egui_kittest::kittest::NodeT;
use serde_json::{Value, json};

use crate::snap_support::{TempPng, click_frames, rect, root_commands, run, sent_params, setting};
use crate::support::{App, NARROW, WIDE, app, harness, sent};

/// The last `snap.capture` params sent.
fn last_capture(app: &App) -> Option<Value> {
    sent_params(app, "snap.capture").pop()
}

/// A 64 × 48 image, `<tag>.png`.
fn png(tag: &str) -> TempPng {
    TempPng::filled(
        &format!("{tag}.png"),
        64,
        48,
        Color::from_rgba8(200, 40, 40, 255),
    )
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
        click_frames(&mut ui, card);
        assert_eq!(
            last_capture(&app),
            Some(json!({ "mode": mode, "delay_ms": 0, "pointer": false })),
            "{card}"
        );
    }

    for (segment, ms) in [("3s", 3000), ("5s", 5000), ("10s", 10000)] {
        click_frames(&mut ui, segment);
        click_frames(&mut ui, "Area");
        assert_eq!(
            last_capture(&app),
            Some(json!({ "mode": "area", "delay_ms": ms, "pointer": false })),
            "{segment}"
        );
    }

    click_frames(&mut ui, "0s");
    click_frames(&mut ui, "Include pointer");
    click_frames(&mut ui, "Screen");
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
    click_frames(&mut ui, "Screen");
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
    // Defaults: copy on, save off, open the editor on; each click flips one.
    for (label, key, value) in [
        (
            "Copy to clipboard on capture",
            "snap.after_capture.copy",
            false,
        ),
        (
            "Save to Pictures/Screenshots",
            "snap.after_capture.save",
            true,
        ),
        (
            "Open editor after capture",
            "snap.after_capture.open_editor",
            false,
        ),
    ] {
        ui.click(label).unwrap();
        let set = json!({ "key": key, "value": value });
        assert!(sent(&app, "settings.set", Some(set)), "{label}");
        assert_eq!(setting(&app, key), json!(value), "{label}");
    }
}

#[test]
fn a_look_card_sets_the_default_look() {
    let app = app(Scheme::Dark, Tool::Snap);
    let png = png("look");
    // Save a Look from an open document, then go back to the start screen.
    run(&app, "snap.open", json!({ "path": png.path() }));
    run(&app, "snap.look.save", json!({ "name": "Night" }));
    run(&app, "snap.new", json!({}));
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
    let png = png("editor");
    run(&app, "snap.open", json!({ "path": png.path() }));
    let mut ui = harness(&app, Scheme::Dark, WIDE);

    let name = "editor.png";
    for label in [
        name,
        "New capture",
        "Open",
        "Style",
        "Frame",
        "Layers",
        "Snap image",
        "Style tab",
    ] {
        assert!(ui.has(label), "the editor shows {label:?}");
    }
    let subtitle = ui.get(name).unwrap().accesskit_node().description();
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
    assert_eq!(setting(&app, "snap.tool"), json!("arrow"));

    ui.click("New capture").unwrap();
    assert!(sent(&app, "snap.new", None));
    assert!(ui.has("Take a screenshot"), "back on the start screen");
    assert!(!ui.has("Style"));
}

#[test]
fn the_tools_sit_in_two_rows_of_six_in_the_left_inspector() {
    let app = app(Scheme::Dark, Tool::Snap);
    let png = png("grid");
    run(&app, "snap.open", json!({ "path": png.path() }));
    let ui = harness(&app, Scheme::Dark, WIDE);
    let tabs = rect(&ui, "Style");
    let stage = rect(&ui, "Snap image");
    assert!(
        tabs.max.x < stage.min.x,
        "the inspector is left of the stage"
    );
    let cells: Vec<_> = RAIL.iter().map(|t| rect(&ui, t.name)).collect();
    for (i, cell) in cells.iter().enumerate() {
        let (row, col) = (i / GRID_COLUMNS, i % GRID_COLUMNS);
        assert!(
            cell.max.y < tabs.min.y,
            "{} is above the tabs",
            RAIL[i].name
        );
        assert!(
            cell.max.x < stage.min.x,
            "{} is in the inspector",
            RAIL[i].name
        );
        let first = cells[row * GRID_COLUMNS];
        let top = cells[col];
        assert_eq!(cell.min.y, first.min.y, "{} is on row {row}", RAIL[i].name);
        assert_eq!(cell.min.x, top.min.x, "{} is in column {col}", RAIL[i].name);
    }
    assert!(cells[GRID_COLUMNS].min.y > cells[0].max.y, "two rows");
}

#[test]
fn a_narrow_window_floats_the_tools_over_the_stage() {
    let app = app(Scheme::Dark, Tool::Snap);
    let png = png("narrow-rail");
    run(&app, "snap.open", json!({ "path": png.path() }));
    let ui = harness(&app, Scheme::Dark, NARROW);
    let select = rect(&ui, "Select");
    let pen = rect(&ui, "Pen");
    assert_eq!(select.min.x, pen.min.x, "one column: the floating rail");
    assert!(pen.min.y >= select.max.y, "Pen is under Select");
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
