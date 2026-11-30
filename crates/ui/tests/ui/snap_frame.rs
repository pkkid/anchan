//! The Snap Frame tab and Looks: the snapshot against the mockup, a padding drag as one undo
//! step, the background, gradient and aspect controls, and saving, applying, replacing,
//! deleting and defaulting Looks.

use std::path::PathBuf;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
use egui_kittest::kittest::NodeT;
use serde_json::{Value, json};
use shade_core::{Color, RgbaImage};
use shade_engine::Tool;
use shade_ui::Run;
use shade_ui::snap::frame::GRADIENTS;
use shade_ui_kit::testing::TestUi;
use shade_ui_kit::{Scheme, assert_snapshot};

use crate::support::{App, WIDE, app, harness, sent};

/// A PNG on disk for `snap.open`, removed on drop.
struct TempPng(PathBuf);

impl TempPng {
    fn new(tag: &str) -> TempPng {
        // A folder per process keeps the file name (the window title) the same every run.
        let dir = std::env::temp_dir().join(format!("shade-M3.18-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{tag}.png"));
        let image = RgbaImage::filled(640, 400, Color::from_rgba8(60, 70, 90, 255)).unwrap();
        std::fs::write(&path, image.to_png().unwrap()).unwrap();
        TempPng(path)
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

/// Runs a command on the app and returns its result.
fn run(app: &App, id: &str, params: Value) -> Value {
    match app.borrow_mut().run(id, params) {
        Run::Done(v) => v,
        other => panic!("{id}: {other:?}"),
    }
}

/// An app with an open 640 × 400 image.
fn open(tag: &str) -> (App, TempPng) {
    let app = app(Scheme::Dark, Tool::Snap);
    let png = TempPng::new(tag);
    let path = png.0.to_string_lossy().into_owned();
    run(&app, "snap.open", json!({ "path": path }));
    (app, png)
}

/// The document's frame.
fn frame(app: &App) -> Value {
    run(app, "snap.inspect", json!({}))["frame"].clone()
}

/// Tall enough to show the whole Frame tab without scrolling, as the mockup does.
const TALL: Vec2 = Vec2::new(WIDE.x, 1100.0);

/// The harness on the Frame tab.
fn frame_tab(app: &App) -> TestUi<'static> {
    let mut ui = harness(app, Scheme::Dark, TALL);
    ui.click("Frame").unwrap();
    ui
}

/// The mockup's frame: the Sunset gradient, 6% padding, 14 px corners, a soft 24 px shadow
/// and a 2 px white border.
fn mockup_frame(app: &App) {
    run(
        app,
        "snap.frame.background.set",
        json!({ "kind": "gradient", "gradient": GRADIENTS[0].gradient() }),
    );
    run(app, "snap.frame.padding.set", json!({ "percent": 6 }));
    run(app, "snap.frame.radius.set", json!({ "px": 14 }));
    run(app, "snap.frame.shadow.set", json!({ "size": 24 }));
    run(
        app,
        "snap.frame.border.set",
        json!({ "width": 2, "color": Color::WHITE }),
    );
}

/// Saves the document's frame as a Look.
fn save_look(app: &App, name: &str) {
    run(
        app,
        "snap.look.save",
        json!({ "name": name, "confirm": true }),
    );
}

/// Presses or releases `button` at `at`.
fn press(ui: &mut TestUi<'static>, at: Pos2, button: PointerButton, pressed: bool) {
    ui.harness().event(Event::PointerButton {
        pos: at,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    });
}

/// Drags from `from` to `to` over several frames.
fn drag(ui: &mut TestUi<'static>, from: Pos2, to: Pos2) {
    ui.harness().hover_at(from);
    press(ui, from, PointerButton::Primary, true);
    ui.step();
    for k in 1..=6 {
        ui.harness().hover_at(from + (to - from) * (k as f32 / 6.0));
        ui.step();
    }
    press(ui, to, PointerButton::Primary, false);
    ui.step();
    ui.run().unwrap();
}

/// Right-clicks the widget labelled `label`.
fn right_click(ui: &mut TestUi<'static>, label: &str) {
    let at = rect(ui, label).center();
    ui.harness().hover_at(at);
    press(ui, at, PointerButton::Secondary, true);
    press(ui, at, PointerButton::Secondary, false);
    ui.run().unwrap();
}

/// The rect of the widget labelled `label`.
fn rect(ui: &TestUi<'static>, label: &str) -> Rect {
    ui.get(label).unwrap().rect()
}

/// The params of every `id` the app sent.
fn sent_params(app: &App, id: &str) -> Vec<Value> {
    app.borrow()
        .dispatcher()
        .sent()
        .filter(|(i, _)| *i == id)
        .map(|(_, p)| p.clone())
        .collect()
}

/// The saved Looks' names.
fn look_names(app: &App) -> Vec<String> {
    run(app, "snap.look.list", json!({}))["looks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn frame_snapshot_matches() {
    let (app, _png) = open("snapshot");
    // The mockup's four Looks: Sunset, Night, Paper and Ocean.
    run(
        &app,
        "snap.frame.background.set",
        json!({ "kind": "solid", "color": Color::from_rgba8(36, 40, 52, 255) }),
    );
    save_look(&app, "Night");
    run(
        &app,
        "snap.frame.background.set",
        json!({ "kind": "solid", "color": Color::from_rgba8(240, 240, 240, 255) }),
    );
    save_look(&app, "Paper");
    run(
        &app,
        "snap.frame.background.set",
        json!({ "kind": "gradient", "gradient": GRADIENTS[1].gradient() }),
    );
    save_look(&app, "Ocean");
    mockup_frame(&app);
    save_look(&app, "Sunset");
    run(
        &app,
        "settings.set",
        json!({ "key": "snap.default_look", "value": "Sunset" }),
    );

    let mut ui = frame_tab(&app);
    for label in [
        "Frame tab",
        "Save current",
        "Look: Sunset, default",
        "Look: Night",
        "Look: Paper",
        "Look: Ocean",
        "None",
        "Solid",
        "Gradient",
        "Image",
        "Linear",
        "Radial",
        "Conic",
        "Gradient stops",
        "Stop 1",
        "Stop 3",
        "Angle",
        "Sunset gradient",
        "Padding",
        "Corner radius",
        "Shadow",
        "Border",
        "Border color",
        "Aspect ratio",
        "Auto balance margins",
    ] {
        assert!(ui.has(label), "the Frame tab shows {label:?}");
    }
    let image = ui.render().unwrap();
    assert_snapshot!("snap-frame", &image);
}

#[test]
fn a_padding_drag_is_one_undo_step() {
    let (app, _png) = open("padding");
    let mut ui = frame_tab(&app);
    let track = rect(&ui, "Padding");
    // The knob sits at 0 of 0..=50, at the track's start.
    let knob = Pos2::new(track.min.x + 10.0, track.center().y);
    drag(&mut ui, knob, Pos2::new(track.center().x, knob.y));

    let sets = sent_params(&app, "snap.frame.padding.set");
    assert!(sets.len() > 1, "the drag previews live: {sets:?}");
    let keys: Vec<&Value> = sets.iter().map(|p| &p["coalesce"]).collect();
    assert!(keys[0].is_string(), "{keys:?}");
    assert!(
        keys.iter().all(|k| *k == keys[0]),
        "one coalesce key: {keys:?}"
    );
    let padding = frame(&app)["padding"].as_f64().unwrap();
    assert!(padding > 15.0, "{padding}");

    run(&app, "snap.undo", json!({}));
    assert_eq!(
        frame(&app)["padding"].as_f64(),
        Some(0.0),
        "one undo puts it back"
    );

    // The next drag is its own step.
    ui.run().unwrap();
    drag(&mut ui, knob, Pos2::new(track.center().x, knob.y));
    let again = sent_params(&app, "snap.frame.padding.set");
    assert_ne!(again.last().unwrap()["coalesce"], keys[0].clone());
}

#[test]
fn saving_then_applying_a_look_restores_the_frame() {
    let (app, _png) = open("looks");
    mockup_frame(&app);
    let saved = frame(&app);
    let mut ui = frame_tab(&app);
    assert!(ui.has("No Looks yet. Save the frame to reuse it on other screenshots."));

    ui.click("Save current").unwrap();
    ui.type_text("Look name", "Mine").unwrap();
    ui.click("Save Look").unwrap();
    assert_eq!(look_names(&app), ["Mine"]);
    assert!(ui.has("Look: Mine"));

    // Change the frame away from the Look.
    ui.click("None").unwrap();
    run(&app, "snap.frame.padding.set", json!({ "percent": 30 }));
    ui.run().unwrap();
    assert_ne!(frame(&app), saved);

    ui.click("Look: Mine").unwrap();
    assert_eq!(frame(&app), saved, "applying the Look restores the frame");
    assert_eq!(
        ui.get("Look: Mine").unwrap().accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True),
        "the card shows the document uses it"
    );

    // It is one undo step.
    run(&app, "snap.undo", json!({}));
    assert_eq!(frame(&app)["padding"].as_f64(), Some(30.0));
}

#[test]
fn saving_over_a_look_asks_and_an_empty_name_takes_the_hint() {
    let (app, _png) = open("replace");
    let mut ui = frame_tab(&app);
    ui.click("Save current").unwrap();
    ui.click("Save Look").unwrap();
    assert_eq!(look_names(&app), ["Look 1"]);

    run(&app, "snap.frame.padding.set", json!({ "percent": 10 }));
    ui.click("Save current").unwrap();
    ui.type_text("Look name", "look 1").unwrap();
    ui.press_key(Modifiers::NONE, Key::Enter).unwrap();
    assert!(ui.has("Replace “look 1”?"), "the dialog asks first");
    ui.click("Cancel").unwrap();
    let list = run(&app, "snap.look.list", json!({}));
    assert_eq!(list["looks"][0]["frame"]["padding"].as_f64(), Some(0.0));

    ui.click("Save current").unwrap();
    ui.type_text("Look name", "Look 1").unwrap();
    ui.click("Save Look").unwrap();
    ui.click("Replace").unwrap();
    let list = run(&app, "snap.look.list", json!({}));
    assert_eq!(list["looks"][0]["frame"]["padding"].as_f64(), Some(10.0));
    assert!(sent(
        &app,
        "snap.look.save",
        Some(json!({ "name": "Look 1", "confirm": true }))
    ));
}

#[test]
fn delete_asks_first_and_the_default_is_picked_here() {
    let (app, _png) = open("delete");
    save_look(&app, "Plain");
    mockup_frame(&app);
    save_look(&app, "Sunset");
    let mut ui = frame_tab(&app);

    // The default Look from the dropdown.
    ui.click("Default Look").unwrap();
    ui.click("Sunset").unwrap();
    let get = |app: &App| {
        app.borrow()
            .session()
            .settings()
            .get("snap.default_look")
            .unwrap()
    };
    assert_eq!(get(&app), json!("Sunset"));
    assert!(ui.has("Look: Sunset, default"));

    // And from a card's menu.
    right_click(&mut ui, "Look: Plain");
    ui.click("Use for new screenshots").unwrap();
    assert_eq!(get(&app), json!("Plain"));

    right_click(&mut ui, "Look: Plain, default");
    ui.click("Delete…").unwrap();
    assert!(ui.has("Delete “Plain”?"), "the dialog asks first");
    assert!(!sent(&app, "snap.look.delete", None));
    ui.click("Cancel").unwrap();
    assert_eq!(look_names(&app), ["Plain", "Sunset"]);

    right_click(&mut ui, "Look: Plain, default");
    ui.click("Delete…").unwrap();
    ui.click("Delete").unwrap();
    assert_eq!(look_names(&app), ["Sunset"]);
    assert!(sent(
        &app,
        "snap.look.delete",
        Some(json!({ "name": "Plain", "confirm": true }))
    ));
}

#[test]
fn background_gradient_and_aspect_controls_send_frame_commands() {
    let (app, _png) = open("controls");
    let mut ui = frame_tab(&app);

    ui.click("Solid").unwrap();
    assert_eq!(frame(&app)["background"]["kind"], "solid");
    ui.click("Background color Blue").unwrap();
    let blue = serde_json::to_value(Color::from_rgba8(53, 132, 228, 255)).unwrap();
    assert_eq!(frame(&app)["background"]["color"], blue);
    ui.click("Custom background color").unwrap();
    ui.type_text("background color hex", "#00ff00").unwrap();
    ui.press_key(Modifiers::NONE, Key::Enter).unwrap();
    let green = serde_json::to_value(Color::from_rgba8(0, 255, 0, 255)).unwrap();
    assert_eq!(frame(&app)["background"]["color"], green);

    ui.click("Gradient").unwrap();
    assert_eq!(frame(&app)["background"]["gradient"]["type"], "linear");
    ui.click("Conic").unwrap();
    assert_eq!(frame(&app)["background"]["gradient"]["type"], "conic");
    ui.click("Amber gradient").unwrap();
    let g = frame(&app)["background"]["gradient"].clone();
    assert_eq!(g, GRADIENTS[2].gradient());

    // A stop drag moves it as one step; the stop color row recolors the selected stop.
    let bar = rect(&ui, "Gradient stops");
    let first = rect(&ui, "Stop 1").center();
    drag(&mut ui, first, Pos2::new(bar.center().x, first.y));
    let moved = frame(&app)["background"]["gradient"]["stops"][0]["offset"]
        .as_f64()
        .unwrap();
    assert!(moved > 0.3, "{moved}");
    run(&app, "snap.undo", json!({}));
    assert_eq!(
        frame(&app)["background"]["gradient"],
        GRADIENTS[2].gradient()
    );
    ui.run().unwrap();
    ui.click("Stop 2").unwrap();
    ui.click("Stop 2 color Red").unwrap();
    let red = serde_json::to_value(Color::from_rgba8(224, 27, 36, 255)).unwrap();
    assert_eq!(
        frame(&app)["background"]["gradient"]["stops"][1]["color"],
        red
    );

    // The angle entry.
    // Focus it, clear "135°" and type the new angle.
    ui.type_text("Angle degrees", "").unwrap();
    for _ in 0..4 {
        ui.press_key(Modifiers::NONE, Key::Backspace).unwrap();
    }
    ui.type_text("Angle degrees", "90").unwrap();
    ui.press_key(Modifiers::NONE, Key::Enter).unwrap();
    assert_eq!(
        frame(&app)["background"]["gradient"]["angle"].as_f64(),
        Some(90.0)
    );

    // Border color, aspect and balance.
    ui.click("Border color").unwrap();
    ui.click("Border color White").unwrap();
    assert_eq!(frame(&app)["border"]["width"].as_f64(), Some(2.0));
    // Close the border colors again, so the card below stays in view.
    ui.click("Border color").unwrap();
    assert!(!ui.has("Border color White"));
    ui.click("Auto balance margins").unwrap();
    assert_eq!(frame(&app)["balance"], true);
    ui.click("Aspect").unwrap();
    ui.click("16:9").unwrap();
    assert_eq!(frame(&app)["aspect"], "16:9");

    ui.click("None").unwrap();
    assert_eq!(frame(&app)["background"]["kind"], "none");
}
