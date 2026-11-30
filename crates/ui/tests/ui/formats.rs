//! Copying the color: the Formats tab, the "Copy as" menu and list, the stars and Ctrl+1..3,
//! driven through the harness on a Fixture session.

use egui::{Key, Modifiers};
use egui_kittest::kittest::NodeT;
use serde_json::{Value, json};
use shade_engine::Tool;
use shade_ui::kit::testing::TestUi;
use shade_ui::{Run, egui};
use shade_ui_kit::{Scheme, assert_snapshot};

use crate::support::{App, WIDE, app, harness, sent};

/// Runs a command the way the UI does and returns its result.
fn run(app: &App, id: &str, params: Value) -> Value {
    match app.borrow_mut().run(id, params) {
        Run::Done(v) => v,
        other => panic!("{id}: {other:?}"),
    }
}

/// Runs frames until queued commands (`pick.copy` waits a frame) have run.
fn settle(ui: &mut TestUi<'_>) {
    for _ in 0..4 {
        ui.step();
    }
    ui.run().unwrap();
}

/// Every format id with the current color written in it.
fn formats(app: &App) -> Vec<(String, String, String)> {
    let list = run(app, "pick.format.list", json!({}));
    list["formats"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["id"].as_str().unwrap().to_string(),
                f["label"].as_str().unwrap().to_string(),
                f["example"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn starred(app: &App) -> Value {
    run(
        app,
        "settings.get",
        json!({ "key": "pick.starred_formats" }),
    )["value"]
        .clone()
}

/// Whether the widget labelled `label` is toggled on (a starred format, the marked entry).
fn on(ui: &TestUi<'_>, label: &str) -> bool {
    ui.get(label).unwrap().accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
}

/// The toasts queued, as their debug text.
fn toasts(app: &App) -> String {
    format!("{:?}", app.borrow().dispatcher().toasts())
}

/// What the clipboard holds, read back the only way the UI can: `pick.paste` sets the color
/// from it, then the color is written in `format` again.
fn clipboard_as(ui: &mut TestUi<'_>, app: &App, format: &str) -> String {
    let before = run(app, "pick.get", json!({}))["hex"].clone();
    run(app, "pick.set", json!({ "value": "#000000" }));
    // `pick.paste` reads the desktop clipboard, so it waits a frame like `pick.copy`.
    let paste = app.borrow_mut().run("pick.paste", json!({}));
    assert!(matches!(paste, Run::Started(_)), "{paste:?}");
    settle(ui);
    let text = run(app, "pick.format", json!({ "format": format }))["text"]
        .as_str()
        .unwrap()
        .to_string();
    run(app, "pick.set", json!({ "value": before }));
    text
}

#[test]
fn each_formats_row_copies_its_own_text() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Formats").unwrap();
    let all = formats(&app);
    assert_eq!(all.len(), 8, "{all:?}");
    for (id, label, text) in &all {
        ui.click(&format!("Copy {label}")).unwrap();
        settle(&mut ui);
        assert!(
            sent(&app, "pick.copy", Some(json!({ "format": id }))),
            "{label} copies {id}"
        );
        assert!(
            toasts(&app).contains(&format!("Copied {text}")),
            "{label}: {}",
            toasts(&app)
        );
        assert_eq!(
            &clipboard_as(&mut ui, &app, id),
            text,
            "{label} is on the clipboard"
        );
    }
}

#[test]
fn starring_a_fourth_format_is_refused_with_a_reason() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Formats").unwrap();
    assert_eq!(starred(&app), json!(["hex", "rgb", "hsl"]));
    assert!(on(&ui, "Star HEX"));
    assert!(!on(&ui, "Star OKLCH"));

    ui.click("Star OKLCH").unwrap();
    assert_eq!(starred(&app), json!(["hex", "rgb", "hsl"]), "unchanged");
    assert!(
        toasts(&app).contains("Only 3 formats can be starred. Unstar one to star OKLCH."),
        "{}",
        toasts(&app)
    );

    // Unstarring one makes room; the new star takes the last slot.
    ui.click("Star RGB").unwrap();
    ui.click("Star OKLCH").unwrap();
    assert_eq!(starred(&app), json!(["hex", "hsl", "oklch"]));
    assert!(on(&ui, "Star OKLCH"));
}

#[test]
fn ctrl_2_copies_the_second_starred_format() {
    let app = app(Scheme::Dark, Tool::Pick);
    run(
        &app,
        "settings.set",
        json!({ "key": "pick.starred_formats", "value": ["hex", "cmyk"] }),
    );
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let cmyk = run(&app, "pick.format", json!({ "format": "cmyk" }))["text"]
        .as_str()
        .unwrap()
        .to_string();
    ui.press_key(Modifiers::CTRL, Key::Num2).unwrap();
    settle(&mut ui);
    assert!(sent(&app, "pick.copy", Some(json!({ "starred": 2 }))));
    assert!(
        toasts(&app).contains(&format!("Copied {cmyk}")),
        "{}",
        toasts(&app)
    );
    assert_eq!(clipboard_as(&mut ui, &app, "cmyk"), cmyk);
}

#[test]
fn the_copy_menu_lists_live_values_and_copies_the_chosen_one() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Color model").unwrap();
    ui.click("HSL").unwrap();
    ui.click("Copy color").unwrap();
    for (_, _, text) in formats(&app) {
        assert!(ui.has(&text), "the menu shows {text}");
    }
    assert!(on(&ui, "#3584E4"), "the default is marked");
    assert_snapshot!("pick-copy-menu", &ui.render().unwrap());

    ui.click("rgb(53, 132, 228)").unwrap();
    settle(&mut ui);
    assert!(sent(&app, "pick.copy", Some(json!({ "format": "rgb" }))));
    assert!(!ui.has("rgb(53, 132, 228)"), "the menu closed");
    assert_eq!(clipboard_as(&mut ui, &app, "rgb"), "rgb(53, 132, 228)");

    // With nothing starred, `pick.copy {}` falls back to hex, and the menu marks it.
    run(
        &app,
        "settings.set",
        json!({ "key": "pick.starred_formats", "value": [] }),
    );
    ui.click("Copy color").unwrap();
    assert!(on(&ui, "#3584E4"), "hex is the default with no stars");
}

#[test]
fn the_adjust_tab_lists_quick_formats_to_copy() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    for label in ["HEX", "RGB", "HSL", "HSV"] {
        assert!(ui.has(&format!("Copy {label}")), "Copy as lists {label}");
    }
    assert!(!ui.has("Copy CMYK"));
    ui.click("Copy HSV").unwrap();
    settle(&mut ui);
    assert!(sent(&app, "pick.copy", Some(json!({ "format": "hsv" }))));
}

#[test]
fn formats_tab_snapshot() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Formats").unwrap();
    assert_snapshot!("pick-formats", &ui.render().unwrap());
}
