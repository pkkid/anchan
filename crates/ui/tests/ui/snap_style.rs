//! The Snap Style and Layers tabs: snapshots against the mockups, a width drag as one undo
//! step, tool styles, choices and colors, and selecting, reordering and deleting in Layers.

use std::path::PathBuf;

use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Vec2};
use egui_kittest::kittest::NodeT;
use serde_json::{Value, json};
use shade_core::{Color, RgbaImage};
use shade_engine::{Session, Tool};
use shade_ui::snap::layers::drop_index;
use shade_ui::snap::style::recolor;
use shade_ui::{Cx, Dispatcher, Run};
use shade_ui_kit::testing::TestUi;
use shade_ui_kit::tokens::ADWAITA_BLUE;
use shade_ui_kit::widgets::Icon;
use shade_ui_kit::{Scheme, Tokens, assert_snapshot};

use crate::support::{App, WIDE, app, harness, sent};

/// A PNG on disk for `snap.open`, removed on drop.
struct TempPng(PathBuf);

impl TempPng {
    fn new(tag: &str) -> TempPng {
        // A folder per process keeps the file name (the window title) the same every run.
        let dir = std::env::temp_dir().join(format!("shade-M3.17-{}", std::process::id()));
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
        // Removed once the last test of this process is done with it.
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

/// Adds an annotation and returns its id.
fn add(app: &App, params: Value) -> Value {
    run(app, "snap.annot.add", params)["id"].clone()
}

/// A curved 5 px arrow, as in the mockup.
fn arrow(app: &App) -> Value {
    add(
        app,
        json!({
            "kind": "arrow",
            "geometry": { "start": { "x": 300, "y": 60 }, "end": { "x": 360, "y": 180 },
                          "control": { "x": 320, "y": 150 } },
            "style": { "width": 5, "path": "curved" },
        }),
    )
}

/// The annotations of the document, bottom first.
fn annotations(app: &App) -> Vec<Value> {
    run(app, "snap.inspect", json!({}))["annotations"]
        .as_array()
        .cloned()
        .unwrap()
}

/// Presses or releases the primary button at `at`.
fn press(ui: &mut TestUi<'static>, at: Pos2, pressed: bool) {
    ui.harness().event(Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
}

/// Drags from `from` to `to` over several frames.
fn drag(ui: &mut TestUi<'static>, from: Pos2, to: Pos2) {
    ui.harness().hover_at(from);
    press(ui, from, true);
    ui.step();
    for k in 1..=6 {
        ui.harness().hover_at(from + (to - from) * (k as f32 / 6.0));
        ui.step();
    }
    press(ui, to, false);
    ui.step();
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

#[test]
fn style_arrow_snapshot_matches() {
    let (app, _png) = open("snapshot");
    let id = arrow(&app);
    run(&app, "snap.annot.select", json!({ "ids": [id] }));
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    for label in [
        "Style tab",
        "Width",
        "Solid",
        "End",
        "Curved",
        "Contrast outline",
        "Drop shadow",
        "Save as default",
    ] {
        assert!(ui.has(label), "the arrow style shows {label:?}");
    }
    let image = ui.render().unwrap();
    assert_snapshot!("snap-style-arrow", &image);
}

#[test]
fn save_as_default_makes_the_selection_style_the_tool_default_once() {
    let (app, _png) = open("save-default");
    let id = run(
        &app,
        "snap.annot.add",
        json!({ "kind": "rect", "geometry": { "rect": { "x": 40, "y": 40, "width": 200, "height": 120 } } }),
    )["id"]
        .clone();
    run(&app, "snap.annot.select", json!({ "ids": [id.clone()] }));
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let disabled = |ui: &TestUi<'static>| {
        ui.get("Save as default")
            .unwrap()
            .accesskit_node()
            .is_disabled()
    };
    assert!(
        disabled(&ui),
        "a fresh rectangle already has the tool's style"
    );

    // Editing the selection leaves the tool alone and offers to save.
    run(
        &app,
        "snap.annot.update",
        json!({ "ids": [id], "style": { "width": 12 } }),
    );
    ui.run().unwrap();
    let tool_width = |app: &App| {
        app.borrow()
            .session()
            .settings()
            .get("snap.style.rect")
            .unwrap()["width"]
            .as_f64()
    };
    assert_eq!(tool_width(&app), Some(4.0));
    assert!(!disabled(&ui));

    ui.click("Save as default").unwrap();
    ui.run().unwrap();
    assert!(sent(&app, "snap.tool.style.save", Some(json!({}))));
    assert_eq!(tool_width(&app), Some(12.0));
    let toast = app.borrow().dispatcher().toasts().current().cloned();
    assert_eq!(
        toast.map(|t| (t.title, t.icon)),
        Some(("Saved as default".to_string(), Some(Icon::Check)))
    );
    assert!(disabled(&ui), "saved: nothing left to save");
}

#[test]
fn a_width_drag_on_the_selection_is_one_undo_step() {
    let (app, _png) = open("width");
    let id = arrow(&app);
    run(&app, "snap.annot.select", json!({ "ids": [id.clone()] }));
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let track = rect(&ui, "Width");
    // The knob sits at 5 px of 1..=40; drag it most of the way right.
    let knob = Pos2::new(
        track.min.x + 10.0 + (track.width() - 20.0) * (4.0 / 39.0),
        track.center().y,
    );
    drag(&mut ui, knob, Pos2::new(track.max.x - 30.0, knob.y));

    let updates = sent_params(&app, "snap.annot.update");
    assert!(
        updates.len() > 1,
        "the drag sends live updates: {updates:?}"
    );
    let keys: Vec<&Value> = updates.iter().map(|p| &p["coalesce"]).collect();
    assert!(keys[0].is_string(), "{keys:?}");
    assert!(
        keys.iter().all(|k| *k == keys[0]),
        "one coalesce key: {keys:?}"
    );
    let width = |app: &App| annotations(app)[0]["shape"]["style"]["line"]["width"].as_f64();
    assert!(width(&app).unwrap() > 30.0, "{:?}", width(&app));

    run(&app, "snap.undo", json!({}));
    assert_eq!(width(&app), Some(5.0), "one undo puts the width back");
    assert_eq!(annotations(&app).len(), 1, "and keeps the arrow");

    // A second drag is its own step.
    ui.run().unwrap();
    drag(&mut ui, knob, Pos2::new(track.center().x, knob.y));
    let second = sent_params(&app, "snap.annot.update");
    assert_ne!(second.last().unwrap()["coalesce"], keys[0].clone());
}

#[test]
fn with_nothing_selected_the_tab_edits_the_tool_and_saves_a_drag_once() {
    let (app, _png) = open("tool");
    run(&app, "snap.tool.set", json!({ "tool": "rect" }));
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    assert!(ui.has("New annotations"));
    assert!(ui.has("Corners") && ui.has("No fill"));
    assert!(!ui.has("Save as default"), "a tool style is the default");

    let track = rect(&ui, "Width");
    drag(
        &mut ui,
        Pos2::new(
            track.min.x + 10.0 + (track.width() - 20.0) * (3.0 / 39.0),
            track.center().y,
        ),
        Pos2::new(track.center().x, track.center().y),
    );
    let sets = sent_params(&app, "snap.tool.style.set");
    assert_eq!(sets.len(), 1, "saved once, on release: {sets:?}");
    assert_eq!(sets[0]["tool"], "rect");
    let saved = app
        .borrow()
        .session()
        .settings()
        .get("snap.style.rect")
        .unwrap();
    assert!(saved["width"].as_f64().unwrap() > 10.0, "{saved}");

    ui.click("Dashed").unwrap();
    let style = app
        .borrow()
        .session()
        .settings()
        .get("snap.style.rect")
        .unwrap();
    assert_eq!(style["dash"], "dashed");
    ui.click("Blue fill").unwrap();
    let style = app
        .borrow()
        .session()
        .settings()
        .get("snap.style.rect")
        .unwrap();
    assert!(style["fill"].is_object(), "{style}");
}

#[test]
fn choices_switches_and_colors_restyle_the_selection() {
    let (app, _png) = open("choices");
    let id = arrow(&app);
    run(&app, "snap.annot.select", json!({ "ids": [id.clone()] }));
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Both").unwrap();
    ui.click("Elbow").unwrap();
    ui.click("Contrast outline").unwrap();
    ui.click("Blue").unwrap();
    let style = annotations(&app)[0]["shape"]["style"].clone();
    assert_eq!(style["heads"], "both");
    assert_eq!(style["path"], "elbow");
    assert_eq!(style["line"]["outline"], true);
    let blue = serde_json::to_value(Color::from_rgba8(53, 132, 228, 255)).unwrap();
    assert_eq!(style["line"]["color"], blue);
    // Editing the selection leaves the arrow tool alone.
    let tool = app
        .borrow()
        .session()
        .settings()
        .get("snap.style.arrow")
        .unwrap();
    assert_eq!(tool["heads"], "end");

    // A custom color is sent as text; the engine parses it.
    ui.click("Custom color").unwrap();
    ui.type_text("color hex", "#00ff00").unwrap();
    ui.press_key(Modifiers::NONE, egui::Key::Enter).unwrap();
    let green = serde_json::to_value(Color::from_rgba8(0, 255, 0, 255)).unwrap();
    assert_eq!(
        annotations(&app)[0]["shape"]["style"]["line"]["color"],
        green
    );
}

#[test]
fn every_kind_shows_its_options() {
    let (app, _png) = open("kinds");
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let cases: [(&str, &[&str]); 6] = [
        ("pen", &["Width", "Red"]),
        ("highlighter", &["Width"]),
        ("oval", &["Width", "Solid", "No fill"]),
        ("text", &["Font", "Size", "Left", "Pill", "Bold", "Italic"]),
        ("number", &["Size", "Custom number color"]),
        (
            "hide",
            &["Blur", "Pixelate", "Redact", "Strength", "Ellipse"],
        ),
    ];
    for (tool, labels) in cases {
        run(&app, "snap.tool.set", json!({ "tool": tool }));
        ui.run().unwrap();
        for label in labels {
            assert!(ui.has(label), "{tool} shows {label:?}");
        }
    }
    run(&app, "snap.tool.set", json!({ "tool": "select" }));
    ui.run().unwrap();
    assert!(ui.has("Style tab"));
    assert!(ui.has("Nothing selected"));
    assert!(
        !ui.has("Width"),
        "the select tool alone has nothing to style"
    );
}

#[test]
fn recolor_keeps_a_highlighter_translucent() {
    let mut session = Session::new().unwrap();
    session
        .execute("snap.tool.set", json!({ "tool": "highlighter" }))
        .unwrap();
    let mut dispatch = Dispatcher::new();
    let tokens = Tokens::adwaita(Scheme::Dark, ADWAITA_BLUE);
    let mut cx = Cx::new(&mut session, &mut dispatch, tokens);
    recolor(&mut cx, Color::from_rgba8(53, 132, 228, 255));
    let style = session.settings().get("snap.style.highlighter").unwrap();
    let color: Color = serde_json::from_value(style["color"].clone()).unwrap();
    assert_eq!(color.to_rgba8()[..3], [53, 132, 228]);
    assert!(color.a() < 0.5, "still translucent: {color:?}");
}

/// A document with the mockup's layers, bottom first: pixelate, blur, rectangle, two badges,
/// an arrow and a text.
fn layered(tag: &str) -> (App, TempPng, Vec<Value>) {
    let (app, png) = open(tag);
    let ids = vec![
        add(
            &app,
            json!({ "kind": "hide", "geometry": { "rect": { "x": 20, "y": 300, "width": 80, "height": 30 } },
                    "style": { "mode": "pixelate", "strength": 10 } }),
        ),
        add(
            &app,
            json!({ "kind": "hide", "geometry": { "rect": { "x": 120, "y": 300, "width": 80, "height": 30 } },
                    "style": { "mode": "blur", "strength": 12 } }),
        ),
        add(
            &app,
            json!({ "kind": "rect", "geometry": { "rect": { "x": 200, "y": 100, "width": 200, "height": 40 } },
                    "style": { "width": 3 } }),
        ),
        add(
            &app,
            json!({ "kind": "number", "geometry": { "center": { "x": 190, "y": 240 } } }),
        ),
        add(
            &app,
            json!({ "kind": "number", "geometry": { "center": { "x": 190, "y": 120 } } }),
        ),
        arrow(&app),
        add(
            &app,
            json!({ "kind": "text", "geometry": { "origin": { "x": 300, "y": 20 } },
                    "text": "Turn this on first" }),
        ),
    ];
    (app, png, ids)
}

#[test]
fn layers_snapshot_matches() {
    let (app, _png, ids) = layered("layers-snapshot");
    run(
        &app,
        "snap.annot.select",
        json!({ "ids": [ids[6], ids[5]] }),
    );
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Layers").unwrap();
    for label in [
        "Layers tab",
        "Turn this on first, Text",
        "Arrow, Curved · 5 px",
        "Step 1, Badge",
        "Step 2, Badge",
        "Rectangle, 3 px",
        "Blur, Strength 12",
        "Pixelate, Strength 10",
        "Screenshot, 640 × 400",
        "Bring forward",
        "Send back",
        "Delete",
    ] {
        assert!(ui.has(label), "layers show {label:?}");
    }
    let image = ui.render().unwrap();
    assert_snapshot!("snap-layers", &image);
}

#[test]
fn dragging_a_layer_sends_reorder() {
    let (app, _png, ids) = layered("layers-drag");
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Layers").unwrap();
    // Drag the text (top) to just above the rectangle's row center + below: between
    // "Rectangle" and "Blur".
    let from = rect(&ui, "Turn this on first, Text").center();
    let blur = rect(&ui, "Blur, Strength 12");
    drag(&mut ui, from, Pos2::new(from.x, blur.min.y - 2.0));
    let reorders = sent_params(&app, "snap.annot.reorder");
    assert_eq!(reorders, vec![json!({ "ids": [ids[6]], "to": 2 })]);
    let order: Vec<Value> = annotations(&app).iter().map(|a| a["id"].clone()).collect();
    assert_eq!(
        order[2], ids[6],
        "the text now sits above blur and pixelate: {order:?}"
    );
}

#[test]
fn layers_select_bring_forward_and_delete() {
    let (app, _png, ids) = layered("layers-select");
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Layers").unwrap();
    ui.click("Step 1, Badge").unwrap();
    assert!(sent(
        &app,
        "snap.annot.select",
        Some(json!({ "ids": [ids[3]] }))
    ));

    // Ctrl-click adds to the selection.
    ui.harness()
        .event(Event::ModifiersChanged(Modifiers::COMMAND));
    ui.click("Rectangle, 3 px").unwrap();
    ui.harness().event(Event::ModifiersChanged(Modifiers::NONE));
    let selection = run(&app, "snap.inspect", json!({}))["selection"].clone();
    assert_eq!(selection, json!([ids[3], ids[2]]));

    ui.click("Bring forward").unwrap();
    assert!(sent(
        &app,
        "snap.annot.reorder",
        Some(json!({ "ids": [ids[3], ids[2]], "to": "forward" }))
    ));
    ui.click("Delete").unwrap();
    assert_eq!(
        annotations(&app).len(),
        5,
        "both are gone, without a question"
    );
    run(&app, "snap.undo", json!({}));
    assert_eq!(annotations(&app).len(), 7, "one undo brings them back");
}

#[test]
fn drop_index_counts_from_the_bottom_among_the_others() {
    let rows: Vec<Rect> = (0..4)
        .map(|i| Rect::from_min_size(Pos2::new(0.0, 50.0 * i as f32), Vec2::new(100.0, 48.0)))
        .collect();
    let top_moving = [true, false, false, false];
    assert_eq!(drop_index(&rows, &top_moving, 0.0), 3, "back on top");
    assert_eq!(drop_index(&rows, &top_moving, 200.0), 0, "to the bottom");
    assert_eq!(
        drop_index(&rows, &top_moving, 99.0),
        2,
        "under the second row"
    );
}

#[test]
fn a_release_that_moves_in_the_same_frame_commits_where_it_lands() {
    let (app, _png) = open("release");
    let id = arrow(&app);
    run(&app, "snap.annot.select", json!({ "ids": [id] }));
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let track = rect(&ui, "Width");
    let knob = Pos2::new(
        track.min.x + 10.0 + (track.width() - 20.0) * (4.0 / 39.0),
        track.center().y,
    );
    ui.harness().hover_at(knob);
    press(&mut ui, knob, true);
    ui.step();
    for k in 1..=3 {
        ui.harness()
            .hover_at(knob + Vec2::new(10.0 * k as f32, 0.0));
        ui.step();
    }
    // The last move and the release arrive together, at the far end.
    let end = Pos2::new(track.max.x, knob.y);
    ui.harness().hover_at(end);
    press(&mut ui, end, false);
    ui.step();
    ui.run().unwrap();
    let width = annotations(&app)[0]["shape"]["style"]["line"]["width"].as_f64();
    assert_eq!(width, Some(40.0), "the release position wins");
    run(&app, "snap.undo", json!({}));
    let width = annotations(&app)[0]["shape"]["style"]["line"]["width"].as_f64();
    assert_eq!(width, Some(5.0), "still one undo step");
}
