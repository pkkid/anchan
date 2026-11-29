//! The Pick editor: the stage (hero, tints, harmonies) and the Adjust tab (Was, the value
//! entry, the model dropdown and the sliders), driven through the harness on a Fixture session.

use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use serde_json::json;
use shade_engine::{History, Tool};
use shade_ui::kit::testing::TestUi;
use shade_ui_kit::{Scheme, assert_snapshot};

use crate::support::{App, WIDE, app, harness, pick_hex, sent};

/// Undo steps on the Pick stack.
fn pick_steps(app: &App) -> usize {
    app.borrow().session().undo().undo_len(History::Pick)
}

/// The x of `f` (`0..=1`) along the slider track labelled `label`, and the track's center y.
fn track(ui: &TestUi<'_>, label: &str, f: f32) -> Pos2 {
    let rect = ui.get(label).unwrap().rect();
    let r = 7.0;
    Pos2::new(
        rect.left() + r + (rect.width() - 2.0 * r) * f,
        rect.center().y,
    )
}

fn press(ui: &mut TestUi<'_>, pos: Pos2, pressed: bool, modifiers: Modifiers) {
    ui.harness().event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers,
    });
}

/// Drags from `from` to `to` in a few steps, with Shift held when `shift`.
fn drag(ui: &mut TestUi<'_>, from: Pos2, to: Pos2, shift: bool) {
    let modifiers = if shift {
        Modifiers::SHIFT
    } else {
        Modifiers::NONE
    };
    if shift {
        ui.harness()
            .event(Event::ModifiersChanged(Modifiers::SHIFT));
    }
    ui.harness().hover_at(from);
    press(ui, from, true, modifiers);
    ui.step();
    for k in 1..=4 {
        ui.harness().hover_at(from + (to - from) * (k as f32 / 4.0));
        ui.step();
    }
    press(ui, to, false, modifiers);
    ui.step();
    if shift {
        ui.harness().event(Event::ModifiersChanged(Modifiers::NONE));
    }
    ui.run().unwrap();
}

/// Empties the focused entry.
fn clear(ui: &mut TestUi<'_>) {
    ui.harness().key_press(Key::End);
    for _ in 0..12 {
        ui.harness().key_press(Key::Backspace);
    }
    ui.run().unwrap();
}

#[test]
fn editor_snapshots_match_rgb_hsl_and_light() {
    let dark = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&dark, Scheme::Dark, WIDE);
    assert_snapshot!("pick-editor-rgb", &ui.render().unwrap());

    ui.click("Color model").unwrap();
    ui.click("HSL").unwrap();
    assert!(ui.has("Hue") && ui.has("Saturation") && ui.has("Lightness"));
    assert!(!ui.has("Red"));
    assert_snapshot!("pick-editor-hsl", &ui.render().unwrap());

    let light = app(Scheme::Light, Tool::Pick);
    let mut ui = harness(&light, Scheme::Light, WIDE);
    assert_snapshot!("pick-editor-light", &ui.render().unwrap());
}

#[test]
fn the_stage_shows_the_color_tints_and_harmonies() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    for label in [
        "Tints and shades",
        "Harmonies",
        "Tint #3584E4",
        "Harmony #3584E4",
        "Triadic",
    ] {
        assert!(ui.has(label), "the stage shows {label:?}");
    }
    // Clicking a tint makes it the color; the lightest tint is not the current color.
    let tints = app
        .borrow_mut()
        .run("pick.tints", json!({ "steps": 11 }))
        .ok()
        .unwrap();
    let lightest = tints["colors"][0]["hex"].as_str().unwrap().to_string();
    ui.click(&format!("Tint {lightest}")).unwrap();
    assert!(sent(&app, "pick.set", Some(json!({ "value": lightest }))));
    assert_eq!(pick_hex(&app), lightest);

    // Another harmony kind asks for its colors.
    ui.click("Complement").unwrap();
    let complement = app
        .borrow_mut()
        .run("pick.harmony", json!({ "kind": "complement" }))
        .ok()
        .unwrap();
    let other = complement["colors"][1]["hex"].as_str().unwrap();
    assert!(ui.has(&format!("Harmony {other}")));
}

#[test]
fn a_slider_drag_is_one_pick_undo_step() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let before = pick_hex(&app);
    let steps = pick_steps(&app);
    let (from, to) = (track(&ui, "Red", 53.0 / 255.0), track(&ui, "Red", 0.9));
    drag(&mut ui, from, to, false);

    let adjusts: Vec<_> = app
        .borrow()
        .dispatcher()
        .sent()
        .filter(|(id, _)| *id == "pick.adjust")
        .map(|(_, p)| p.clone())
        .collect();
    assert!(adjusts.len() >= 2, "{adjusts:?}");
    let key = adjusts[0]["coalesce"].clone();
    assert!(key.is_string(), "{adjusts:?}");
    assert!(
        adjusts
            .iter()
            .all(|p| p["coalesce"] == key && p["channel"] == "r")
    );
    assert_ne!(pick_hex(&app), before);
    assert_eq!(pick_steps(&app), steps + 1, "the drag is one undo step");

    // Ctrl+Z undoes the whole drag.
    ui.press_key(Modifiers::CTRL, Key::Z).unwrap();
    assert!(sent(&app, "pick.undo", None));
    assert_eq!(pick_hex(&app), before);

    // A second drag gets its own key, so it is its own step.
    drag(&mut ui, from, to, false);
    drag(&mut ui, to, from, false);
    assert_eq!(pick_steps(&app), steps + 2);
}

#[test]
fn shift_drag_changes_only_brightness() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let (from, to) = (track(&ui, "Green", 0.5), track(&ui, "Green", 0.3));
    drag(&mut ui, from, to, true);
    let last = app
        .borrow()
        .dispatcher()
        .sent()
        .filter(|(id, _)| *id == "pick.adjust")
        .last()
        .map(|(_, p)| p.clone())
        .unwrap();
    assert_eq!(last["model"], "hsv");
    assert_eq!(last["channel"], "v");
    assert_eq!(
        ui.get("Color model").unwrap().value().as_deref(),
        Some("RGB"),
        "the shown model stays put"
    );
    let state = app.borrow_mut().run("pick.get", json!({})).ok().unwrap();
    let values = &state["values"];
    assert!(
        (values["h"].as_f64().unwrap() - 213.0).abs() < 1.0,
        "{state}"
    );
    assert!(
        (values["v"].as_f64().unwrap() - 0.3).abs() < 0.02,
        "{state}"
    );
}

#[test]
fn typing_a_value_and_enter_sets_the_color() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let entry = ui.get("Color value").unwrap();
    entry.focus();
    ui.run().unwrap();
    clear(&mut ui);
    ui.get("Color value").unwrap().type_text("0x3584e4");
    ui.run().unwrap();
    // Change the color first so the typed value is a change.
    let _ = app
        .borrow_mut()
        .run("pick.set", json!({ "value": "#ff0000" }));
    ui.run().unwrap();
    assert_eq!(
        ui.get("Color value").unwrap().value().as_deref(),
        Some("0x3584e4"),
        "the draft survives while typing"
    );
    ui.press_key(Modifiers::NONE, Key::Enter).unwrap();
    assert!(sent(&app, "pick.set", Some(json!({ "value": "0x3584e4" }))));
    assert_eq!(pick_hex(&app), "#3584E4");
    assert_eq!(
        ui.get("Color value").unwrap().value().as_deref(),
        Some("#3584E4")
    );
}

#[test]
fn escape_restores_the_text() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.get("Color value").unwrap().focus();
    ui.run().unwrap();
    clear(&mut ui);
    ui.get("Color value").unwrap().type_text("not a color");
    ui.run().unwrap();
    assert_eq!(
        ui.get("Color value").unwrap().value().as_deref(),
        Some("not a color")
    );
    ui.press_key(Modifiers::NONE, Key::Escape).unwrap();
    assert_eq!(
        ui.get("Color value").unwrap().value().as_deref(),
        Some("#3584E4")
    );
    assert!(!sent(&app, "pick.set", None));
    assert_eq!(pick_hex(&app), "#3584E4");
}

#[test]
fn clicking_was_reverts() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let before = pick_hex(&app);
    let _ = app
        .borrow_mut()
        .run("pick.set", json!({ "value": "#ff0000" }));
    ui.run().unwrap();
    assert_eq!(pick_hex(&app), "#FF0000");
    ui.click("Was").unwrap();
    assert!(sent(&app, "pick.revert", None));
    assert_eq!(pick_hex(&app), before);
}

#[test]
fn header_buttons_open_the_loupe_and_undo_and_redo() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let before = pick_hex(&app);
    let _ = app
        .borrow_mut()
        .run("pick.set", json!({ "value": "#00ff00" }));
    ui.run().unwrap();
    ui.click("Undo").unwrap();
    assert!(sent(&app, "pick.undo", None));
    assert_eq!(pick_hex(&app), before);
    ui.click("Redo").unwrap();
    assert!(sent(&app, "pick.redo", None));
    assert_eq!(pick_hex(&app), "#00FF00");

    // The fixture session has no screen: the loupe is queued, fails and shows a toast.
    ui.click("Pick color").unwrap();
    assert!(sent(&app, "pick.loupe.open", None));
    assert!(app.borrow().dispatcher().toasts().current().is_some());
}

#[test]
fn the_model_dropdown_switches_the_sliders_and_send_edits_in_that_model() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let steps = pick_steps(&app);
    ui.click("Color model").unwrap();
    ui.click("OKLCH").unwrap();
    assert!(ui.has("Chroma"));
    assert_eq!(pick_steps(&app), steps, "switching models is not an edit");
    let (from, to) = (track(&ui, "Chroma", 0.2), track(&ui, "Chroma", 0.1));
    drag(&mut ui, from, to, false);
    assert!(
        app.borrow()
            .dispatcher()
            .sent()
            .any(|(id, p)| id == "pick.adjust" && p["model"] == "oklch" && p["channel"] == "c")
    );
    let (from, to) = (track(&ui, "Alpha", 1.0), track(&ui, "Alpha", 0.5));
    drag(&mut ui, from, to, false);
    let state = app.borrow_mut().run("pick.get", json!({})).ok().unwrap();
    assert!((state["a"].as_f64().unwrap() - 0.5).abs() < 0.02, "{state}");
    assert!(sent(&app, "pick.alpha.set", None));
}
