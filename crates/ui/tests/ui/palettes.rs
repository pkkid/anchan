//! The palette tray and the palettes library on a Fixture session: "+" and "Add current",
//! delete with its dialog and the toast's Undo, Ctrl+Z in and out of the library, import and
//! export through a scripted file choice, dragging cards, the tray in Snap, and snapshots
//! against the mockup.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use shade_core::RgbaImage;
use shade_engine::{Fixture, History, Platform, Session, Tool};
use shade_ui::kit::testing::TestUi;
use shade_ui::{Run, ShadeApp};
use shade_ui_kit::{Scheme, assert_snapshot};

use crate::support::{App, NARROW, WIDE, app, harness, pick_hex, sent};

/// The mockup's "Shade Brand" palette.
const BRAND: &[(&str, &str)] = &[
    ("Ink", "#1E1E2E"),
    ("Cloud", "#F5F5F4"),
    ("Shade Blue", "#3584E4"),
    ("Signal Red", "#E01B24"),
    ("Sun", "#F6D32D"),
    ("Leaf", "#33D17A"),
    ("Grape", "#9141AC"),
    ("Tangerine", "#FF7800"),
    ("Sky", "#99C1F1"),
    ("Rose", "#F66151"),
    ("Slate", "#5E5C64"),
];

/// The other palettes of the mockup's list.
const OTHERS: &[(&str, &[&str])] = &[
    (
        "GNOME",
        &["#3584E4", "#33D17A", "#F6D32D", "#FF7800", "#E01B24"],
    ),
    (
        "Gruvbox",
        &["#282828", "#CC241D", "#98971A", "#D79921", "#458588"],
    ),
    (
        "Website 2026",
        &["#1A1A2E", "#F5A623", "#FF7800", "#7EC8E3", "#1FA2C2"],
    ),
    ("Logo ideas", &["#9141AC", "#C061CB", "#DC8ADD"]),
];

/// Recent picks: the fixture screen's stripes, picked left to right.
const PICKS: &[[u8; 3]] = &[
    [0x33, 0xD1, 0x7A],
    [0xC0, 0x61, 0xCB],
    [0x1C, 0x71, 0xD8],
    [0xFF, 0xBE, 0x6F],
];

/// Runs a command on the app and returns its result.
fn run(app: &App, id: &str, params: Value) -> Value {
    match app.borrow_mut().run(id, params) {
        Run::Done(v) => v,
        other => panic!("{id}: {other:?}"),
    }
}

/// The hexes of a palette, in order.
fn colors(app: &App, name: &str) -> Vec<String> {
    run(app, "palette.get", json!({ "name": name }))["colors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["color"]["hex"].as_str().unwrap().to_owned())
        .collect()
}

/// The palette names, in order.
fn names(app: &App) -> Vec<String> {
    run(app, "palette.list", json!({}))["palettes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_owned())
        .collect()
}

/// Adds the mockup's palettes, "Shade Brand" active.
fn seed(app: &App) {
    let brand: Vec<Value> = BRAND
        .iter()
        .map(|(name, hex)| json!({ "color": hex, "name": name }))
        .collect();
    run(
        app,
        "palette.create",
        json!({ "name": "Shade Brand", "colors": brand }),
    );
    for (name, hexes) in OTHERS {
        run(
            app,
            "palette.create",
            json!({ "name": name, "colors": hexes }),
        );
    }
    run(app, "palette.activate", json!({ "name": "Shade Brand" }));
    run(app, "pick.set", json!({ "value": "#3584E4" }));
}

/// A Fixture screen of vertical stripes in the [`PICKS`] colors, 10 px each.
fn stripes() -> RgbaImage {
    let (w, h) = (10 * PICKS.len() as u32, 10);
    let mut px = Vec::new();
    for _ in 0..h {
        for x in 0..w {
            let [r, g, b] = PICKS[(x / 10) as usize];
            px.extend_from_slice(&[r, g, b, 255]);
        }
    }
    RgbaImage::new(w, h, px).unwrap()
}

/// An app on a Fixture whose "Picked today" holds [`PICKS`], styled `scheme`, `tool` open.
fn fixture_app(scheme: Scheme, tool: Tool) -> (Fixture, App) {
    let fx = Fixture::with_screen(stripes());
    let mut session = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    for k in 0..PICKS.len() as u32 {
        fx.set_pointer(10 * k + 5, 5);
        session.execute("pick.sample", json!({})).unwrap();
    }
    let mut app = ShadeApp::new(session, tool).unwrap();
    let set = app.run(
        "settings.set",
        json!({ "key": "general.style", "value": scheme.name() }),
    );
    assert!(matches!(set, Run::Done(_)), "{set:?}");
    (fx, Rc::new(RefCell::new(app)))
}

/// Switches the Pick stage to the palettes library.
fn library(ui: &mut TestUi<'_>) {
    ui.click("Palettes").unwrap();
    assert!(ui.has("Search palettes"), "the library shows");
}

/// Palette undo steps.
fn palette_steps(app: &App) -> usize {
    app.borrow().session().undo().undo_len(History::Palette)
}

/// A folder of its own for files a test writes, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("shade-M2.16-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn library_and_tray_snapshots_match_the_mockup() {
    let (_fx, app) = fixture_app(Scheme::Dark, Tool::Pick);
    seed(&app);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    assert_snapshot!("palette-tray", &ui.render().unwrap());
    library(&mut ui);
    for label in [
        "Palette Shade Brand",
        "Palette Picked today",
        "Color Shade Blue #3584E4",
        "Add current",
        "Export",
        "New",
        "Import",
        "Active palette",
        "Add current color",
    ] {
        assert!(ui.has(label), "the library shows {label:?}");
    }
    assert_snapshot!("palettes-library", &ui.render().unwrap());
}

#[test]
fn plus_adds_the_current_color_and_undo_in_the_toast_takes_it_back() {
    let app = app(Scheme::Dark, Tool::Pick);
    seed(&app);
    run(&app, "pick.set", json!({ "value": "#123456" }));
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let before = colors(&app, "Shade Brand");

    ui.click("Add current color").unwrap();
    assert!(sent(
        &app,
        "palette.color.add",
        Some(json!({ "color": "#123456" }))
    ));
    let after = colors(&app, "Shade Brand");
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(after.last().map(String::as_str), Some("#123456"));
    let toast = app
        .borrow()
        .dispatcher()
        .toasts()
        .current()
        .cloned()
        .unwrap();
    assert!(toast.undo && toast.title.starts_with("Added"), "{toast:?}");

    toast_undo(&mut ui);
    assert!(sent(&app, "palette.undo", None));
    assert_eq!(colors(&app, "Shade Brand"), before);
}

#[test]
fn a_later_palette_change_takes_undo_off_an_earlier_toast() {
    let app = app(Scheme::Dark, Tool::Pick);
    seed(&app);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Add current color").unwrap();
    // Another palette change through the dispatcher (the toast now covers "+").
    run(&app, "palette.color.add", json!({ "color": "#ABCDEF" }));
    let toast = app
        .borrow()
        .dispatcher()
        .toasts()
        .current()
        .cloned()
        .unwrap();
    assert!(
        !toast.undo,
        "the first toast's Undo would reverse the second add: {toast:?}"
    );
}

#[test]
fn plus_without_a_palette_creates_one() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    assert!(ui.has("No palettes"));
    let hex = pick_hex(&app);
    ui.click("Add current color").unwrap();
    assert_eq!(names(&app), ["My colors"]);
    assert_eq!(colors(&app, "My colors"), [hex]);
}

#[test]
fn delete_asks_first_and_undo_in_the_toast_brings_it_back() {
    let app = app(Scheme::Dark, Tool::Pick);
    seed(&app);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    library(&mut ui);

    // Cancel keeps it.
    ui.click("Palette menu").unwrap();
    ui.click("Delete…").unwrap();
    assert!(ui.has("Delete Shade Brand?"), "the dialog asks first");
    assert!(!sent(&app, "palette.delete", None));
    ui.click("Cancel").unwrap();
    assert!(!ui.has("Delete Shade Brand?"));
    assert!(names(&app).contains(&"Shade Brand".to_string()));

    // Delete removes it, with an Undo toast.
    ui.click("Palette menu").unwrap();
    ui.click("Delete…").unwrap();
    ui.click("Delete").unwrap();
    assert!(sent(
        &app,
        "palette.delete",
        Some(json!({ "name": "Shade Brand", "confirm": true }))
    ));
    assert!(!names(&app).contains(&"Shade Brand".to_string()));
    let toast = app
        .borrow()
        .dispatcher()
        .toasts()
        .current()
        .cloned()
        .unwrap();
    assert!(
        toast.undo && toast.title == "Deleted Shade Brand",
        "{toast:?}"
    );

    toast_undo(&mut ui);
    assert!(names(&app).contains(&"Shade Brand".to_string()));
    assert_eq!(colors(&app, "Shade Brand").len(), BRAND.len());
}

#[test]
fn ctrl_z_undoes_a_palette_edit_in_the_library_and_the_pick_color_outside_it() {
    let app = app(Scheme::Dark, Tool::Pick);
    seed(&app);
    let mut ui = harness(&app, Scheme::Dark, WIDE);

    // Outside the library, Ctrl+Z belongs to the Pick color.
    run(&app, "pick.set", json!({ "value": "#00FF00" }));
    run(
        &app,
        "palette.color.add",
        json!({ "palette": "Gruvbox", "color": "#ABCDEF" }),
    );
    let gruvbox = colors(&app, "Gruvbox");
    ui.press_key(Modifiers::CTRL, Key::Z).unwrap();
    assert!(sent(&app, "pick.undo", None));
    assert_eq!(pick_hex(&app), "#3584E4");
    assert_eq!(
        colors(&app, "Gruvbox"),
        gruvbox,
        "the palette keeps its edit"
    );

    // In the library, it undoes the palette edit and leaves the color.
    library(&mut ui);
    ui.click("Palette Logo ideas").unwrap();
    let palette = colors(&app, "Logo ideas");
    ui.click("Add current").unwrap();
    assert_eq!(colors(&app, "Logo ideas").len(), palette.len() + 1);
    let steps = palette_steps(&app);
    ui.press_key(Modifiers::CTRL, Key::Z).unwrap();
    assert!(sent(&app, "palette.undo", None));
    assert_eq!(palette_steps(&app), steps - 1);
    assert_eq!(colors(&app, "Logo ideas"), palette);
    assert_eq!(pick_hex(&app), "#3584E4", "the Pick color stays");
    ui.press_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Z)
        .unwrap();
    assert!(sent(&app, "palette.redo", None));
    assert_eq!(colors(&app, "Logo ideas").len(), palette.len() + 1);
}

#[test]
fn import_with_a_chosen_file_adds_a_palette() {
    let dir = TempDir::new("import");
    let path = dir.0.join("sunset.gpl");
    std::fs::write(
        &path,
        "GIMP Palette\nName: Sunset\n#\n255 120   0 Orange\n224  27  36 Red\n",
    )
    .unwrap();
    let fx = Fixture::new();
    fx.set_chosen_file(Some(path.clone()));
    let session = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    let app: App = Rc::new(RefCell::new(ShadeApp::new(session, Tool::Pick).unwrap()));
    seed(&app);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    library(&mut ui);

    ui.click("Import").unwrap();
    assert!(sent(
        &app,
        "app.choose_file",
        Some(shade_ui::pick::library::import_dialog())
    ));
    let path = path.to_string_lossy().into_owned();
    assert!(sent(&app, "palette.import", Some(json!({ "path": path }))));
    assert!(names(&app).contains(&"Sunset".to_string()));
    assert_eq!(colors(&app, "Sunset"), ["#FF7800", "#E01B24"]);
    assert!(ui.has("Palette Sunset"), "the list shows it");
    let listing = run(&app, "palette.list", json!({}));
    let active = listing["palettes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["active"] == true)
        .map(|p| p["name"].clone());
    assert_eq!(
        active,
        Some(json!("Sunset")),
        "the imported palette is shown"
    );
}

#[test]
fn export_over_a_file_asks_first() {
    let dir = TempDir::new("export");
    let path = dir.0.join("brand.gpl");
    std::fs::write(&path, "old").unwrap();
    let fx = Fixture::new();
    fx.set_chosen_file(Some(path.clone()));
    let session = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    let app: App = Rc::new(RefCell::new(ShadeApp::new(session, Tool::Pick).unwrap()));
    seed(&app);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    library(&mut ui);

    ui.click("Export").unwrap();
    assert!(ui.has("Replace brand.gpl?"), "the overwrite dialog asks");
    assert!(
        app.borrow().dispatcher().toasts().current().is_none(),
        "needs_confirm is not a failure toast"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
    ui.click("Replace").unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("GIMP Palette"), "{text}");
    assert!(text.contains("Shade Blue"), "{text}");
}

#[test]
fn library_cards_load_reorder_and_move_between_palettes() {
    let app = app(Scheme::Dark, Tool::Pick);
    seed(&app);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    library(&mut ui);

    ui.click("Color Leaf #33D17A").unwrap();
    assert!(sent(&app, "pick.set", Some(json!({ "value": "#33D17A" }))));
    assert_eq!(pick_hex(&app), "#33D17A");

    // Drag Ink onto Shade Blue: it moves to index 2.
    let from = ui.get("Color Ink #1E1E2E").unwrap().rect().center();
    let to = ui.get("Color Shade Blue #3584E4").unwrap().rect().center();
    drag(&mut ui, from, to);
    assert!(sent(
        &app,
        "palette.color.move",
        Some(json!({ "palette": "Shade Brand", "index": 0, "to_index": 2 }))
    ));
    assert_eq!(
        colors(&app, "Shade Brand")[..3],
        ["#F5F5F4", "#3584E4", "#1E1E2E"]
    );

    // Drag Sun onto the Gruvbox row: it moves there.
    let from = ui.get("Color Sun #F6D32D").unwrap().rect().center();
    let to = ui.get("Palette Gruvbox").unwrap().rect().center();
    drag(&mut ui, from, to);
    assert!(sent(
        &app,
        "palette.color.move",
        Some(json!({ "palette": "Shade Brand", "index": 4, "to_palette": "Gruvbox" }))
    ));
    assert_eq!(
        colors(&app, "Gruvbox").last().map(String::as_str),
        Some("#F6D32D")
    );
    assert!(!colors(&app, "Shade Brand").contains(&"#F6D32D".to_string()));
}

#[test]
fn the_list_searches_activates_and_creates() {
    let app = app(Scheme::Dark, Tool::Pick);
    seed(&app);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    library(&mut ui);

    ui.type_text("Search palettes", "gruv").unwrap();
    assert!(ui.has("Palette Gruvbox"));
    assert!(!ui.has("Palette GNOME"));

    ui.click("Palette Gruvbox").unwrap();
    assert!(sent(
        &app,
        "palette.activate",
        Some(json!({ "name": "Gruvbox" }))
    ));
    assert!(ui.has("Color #CC241D #CC241D") || ui.has("Gruvbox"));

    ui.click("New").unwrap();
    assert!(names(&app).contains(&"New palette".to_string()));
    assert!(ui.has("Palette name"), "the new palette is being renamed");
    ui.type_text("Palette name", " 2").unwrap();
    ui.press_key(Modifiers::NONE, Key::Enter).unwrap();
    assert!(sent(
        &app,
        "palette.rename",
        Some(json!({ "name": "New palette", "to": "New palette 2" }))
    ));
    assert!(names(&app).contains(&"New palette 2".to_string()));
}

#[test]
fn rename_from_the_list_opens_the_entry_for_that_palette() {
    let app = app(Scheme::Dark, Tool::Pick);
    seed(&app);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    library(&mut ui);
    let row = ui.get("Palette GNOME").unwrap().rect().center();
    ui.harness().hover_at(row);
    for pressed in [true, false] {
        ui.harness().event(Event::PointerButton {
            pos: row,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    ui.run().unwrap();
    ui.click("Rename…").unwrap();
    assert!(ui.has("Palette name"), "the rename entry shows");
    ui.type_text("Palette name", " 2").unwrap();
    ui.press_key(Modifiers::NONE, Key::Enter).unwrap();
    assert!(sent(
        &app,
        "palette.rename",
        Some(json!({ "name": "GNOME", "to": "GNOME 2" }))
    ));
}

#[test]
fn tray_swatches_load_in_pick_and_recolor_in_snap() {
    let app = app(Scheme::Dark, Tool::Pick);
    seed(&app);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Signal Red").unwrap();
    assert!(sent(&app, "pick.set", Some(json!({ "value": "#E01B24" }))));
    assert_eq!(pick_hex(&app), "#E01B24");

    // The dropdown activates another palette.
    ui.click("Active palette").unwrap();
    ui.click("Gruvbox").unwrap();
    assert!(sent(
        &app,
        "palette.activate",
        Some(json!({ "name": "Gruvbox" }))
    ));

    let snap = crate::support::app(Scheme::Dark, Tool::Snap);
    seed(&snap);
    run(&snap, "snap.tool.set", json!({ "tool": "arrow" }));
    let mut ui = harness(&snap, Scheme::Dark, WIDE);
    let hex = pick_hex(&snap);
    ui.click("Signal Red").unwrap();
    assert!(
        sent(&snap, "snap.tool.style.set", None),
        "Snap recolors the tool"
    );
    assert_eq!(pick_hex(&snap), hex, "Snap leaves the Pick color");
    assert!(!ui.has("Add current color"), "\"+\" is Pick's");
}

#[test]
fn the_narrow_tray_shows_the_active_palette_only() {
    let app = app(Scheme::Dark, Tool::Pick);
    seed(&app);
    let ui = harness(&app, Scheme::Dark, NARROW);
    assert!(ui.has("Active palette"));
    assert!(!ui.has("Signal Red"));
    assert!(!ui.has("Add current color"));
}

/// Clicks Undo in the toast (the header has an Undo of its own, drawn first).
fn toast_undo(ui: &mut TestUi<'_>) {
    ui.harness()
        .query_all_by_label("Undo")
        .last()
        .unwrap()
        .click();
    ui.run().unwrap();
}

fn press(ui: &mut TestUi<'_>, pos: Pos2, pressed: bool) {
    ui.harness().event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
}

/// Drags from `from` to `to` in a few steps.
fn drag(ui: &mut TestUi<'_>, from: Pos2, to: Pos2) {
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
