//! The mini picker: its two tabs, the context menu and the swatch menu, driven through the
//! harness on a Fixture session. Snapshots draw the window alone at its own size.

use std::cell::RefCell;
use std::rc::Rc;

use anchan_engine::{Fixture, Mode, Platform, Session, Tool};
use anchan_ui::mini::{self, MiniState, adjust, menu, palettes};
use anchan_ui::pick::adjust::ENTRY_NAME as VALUE;
use anchan_ui::{AnchanApp, Cx, Dispatcher, Run, mode};
use anchan_ui_kit::testing::TestUi;
use anchan_ui_kit::tokens::ADWAITA_BLUE;
use anchan_ui_kit::widgets::ButtonLayout;
use anchan_ui_kit::{Scheme, Tokens, assert_snapshot};
use egui::{Event, Modifiers, PointerButton, Pos2, ViewportCommand, pos2};
use egui_kittest::kittest::NodeT;
use serde_json::{Value, json};

use crate::support::{App, WIDE, harness, pick_hex, run, sent, settle};

/// The palettes of the mockups.
const PALETTES: &[(&str, &[&str])] = &[
    (
        "Anchan Brand",
        &[
            "#1E1E2E", "#F6F5F4", "#3584E4", "#E01B24", "#F6D32D", "#33D17A", "#9141AC", "#FF7800",
            "#99C1F1", "#F66151", "#5E5C64",
        ],
    ),
    (
        "GNOME",
        &[
            "#3584E4", "#33D17A", "#F6D32D", "#FF7800", "#E01B24", "#9141AC", "#986A44", "#DEDDDA",
            "#5E5C64", "#241F31",
        ],
    ),
    (
        "Gruvbox",
        &[
            "#282828", "#CC241D", "#98971A", "#D79921", "#458588", "#B16286", "#689D6A", "#A89984",
        ],
    ),
    (
        "Website 2026",
        &["#0B1F3A", "#FFB000", "#FF8C00", "#7EC8E3", "#2A9DB5"],
    ),
];

/// Runs a command on a session and returns its result.
fn exec(session: &mut Session, id: &str, params: Value) -> Value {
    session.execute(id, params).unwrap()
}

/// Adds the mockup palettes; the first one is active.
fn add_palettes(session: &mut Session) {
    for (name, colors) in PALETTES {
        exec(
            session,
            "palette.create",
            json!({ "name": name, "colors": colors }),
        );
    }
}

/// The colors [`pick_recent`] picks, oldest first.
const RECENT: &[[u8; 3]] = &[
    [0x0B, 0x6E, 0x4F],
    [0xC2, 0x18, 0x5B],
    [0x5D, 0x40, 0x37],
    [0x00, 0xAC, 0xC1],
];

/// Picks [`RECENT`] with the eyedropper, so "Recent colors" holds them, newest first.
fn pick_recent(fx: &Fixture, session: &mut Session) {
    let pixels: Vec<u8> = RECENT
        .iter()
        .flat_map(|c| [c[0], c[1], c[2], 255])
        .collect();
    fx.set_screen(Some(
        anchan_core::RgbaImage::new(RECENT.len() as u32, 1, pixels).unwrap(),
    ));
    for x in 0..RECENT.len() as u32 {
        fx.set_pointer(x, 0);
        exec(session, "pick.sample", json!({}));
    }
    // Back to the mockups' color.
    exec(session, "pick.set", json!({ "value": "#3584E4" }));
}

/// A mini-picker-only app on a Fixture, with the mockup palettes.
fn mini_app() -> (Fixture, App) {
    let fx = Fixture::new();
    let mut session = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    add_palettes(&mut session);
    exec(
        &mut session,
        "app.mode",
        json!({ "tool": "pick", "mode": "mini" }),
    );
    let mut app = AnchanApp::new(session, Tool::Pick).unwrap();
    let style = app.run(
        "settings.set",
        json!({ "key": "general.style", "value": "dark" }),
    );
    assert!(matches!(style, Run::Done(_)), "{style:?}");
    (fx, Rc::new(RefCell::new(app)))
}

fn palette(app: &App, name: &str) -> Vec<String> {
    run(app, "palette.get", json!({ "name": name }))["colors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["color"]["hex"].as_str().unwrap().to_owned())
        .collect()
}

/// A right-click at `at`: move, press and release, a frame each.
fn right_click(ui: &mut TestUi<'_>, at: Pos2) {
    ui.harness().event(Event::PointerMoved(at));
    ui.step();
    for pressed in [true, false] {
        ui.harness().event(Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        ui.step();
    }
    ui.run().unwrap();
}

/// Backspaces `n` characters from the end of the focused entry.
fn clear(ui: &mut TestUi<'_>, n: usize) {
    ui.harness().key_press(egui::Key::End);
    for _ in 0..n {
        ui.harness().key_press(egui::Key::Backspace);
    }
    ui.run().unwrap();
}

/// The text of the widget labelled `label` (an entry's value).
fn value_of(ui: &TestUi<'_>, label: &str) -> String {
    ui.get(label)
        .unwrap()
        .accesskit_node()
        .value()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn full_window_swaps_to_the_pick_editor_in_place() {
    for open in [
        |ui: &mut TestUi<'_>| ui.click(mode::TO_FULL).unwrap(),
        |ui: &mut TestUi<'_>| {
            ui.click(mini::MENU_NAME).unwrap();
            ui.click(menu::FULL_WINDOW).unwrap();
        },
    ] {
        let (_fx, app) = mini_app();
        let mut ui = harness(&app, Scheme::Dark, WIDE);
        open(&mut ui);
        ui.run().unwrap();
        assert!(sent(
            &app,
            "app.mode",
            Some(json!({ "tool": "pick", "mode": "full" }))
        ));
        assert_eq!(app.borrow().main_mode(), Some(Mode::Full));
        assert_eq!(app.borrow().main_tool(), Some(Tool::Pick));
        assert!(ui.has(mode::TO_MINI), "the shell, with its mini button");
    }
}

#[test]
fn the_value_entry_dropdown_shows_live_formats_and_sets_the_entry() {
    let (_fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    run(&app, "pick.set", json!({ "value": "#33D17A" }));
    ui.run().unwrap();
    let list = run(&app, "pick.format.list", json!({}));
    let formats = list["formats"].as_array().unwrap().clone();
    let example = |id: &str| -> String {
        formats.iter().find(|f| f["id"] == id).unwrap()["example"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    // Not in the main menu any more.
    ui.click(mini::MENU_NAME).unwrap();
    assert!(!ui.has(&example("hsl")));
    ui.press_key(Modifiers::NONE, egui::Key::Escape).unwrap();
    ui.run().unwrap();

    ui.click(adjust::FORMAT_NAME).unwrap();
    assert_eq!(formats.len(), 8);
    for f in &formats {
        let text = f["example"].as_str().unwrap();
        assert!(ui.has(text), "the dropdown shows {text}");
    }
    assert!(
        ui.has("rgb(51, 209, 122)"),
        "values are the current color's"
    );
    ui.click("rgb(51, 209, 122)").unwrap();
    assert!(!ui.has(&example("hsl")), "the popover closed");
    assert_eq!(value_of(&ui, VALUE), "rgb(51, 209, 122)");

    // The entry still takes typing.
    ui.get(VALUE).unwrap().focus();
    ui.run().unwrap();
    clear(&mut ui, 20);
    ui.get(VALUE).unwrap().type_text("#9141AC");
    ui.run().unwrap();
    ui.press_key(Modifiers::NONE, egui::Key::Enter).unwrap();
    assert_eq!(pick_hex(&app), "#9141AC");
}

#[test]
fn the_menu_opens_snap_and_the_ruler() {
    for (label, tool) in [(menu::OPEN_SNAP, "snap"), (menu::OPEN_RULER, "ruler")] {
        let (_fx, app) = mini_app();
        let mut ui = harness(&app, Scheme::Dark, WIDE);
        ui.click(mini::MENU_NAME).unwrap();
        ui.click(label).unwrap();
        ui.run().unwrap();
        assert!(
            sent(&app, "app.open", Some(json!({ "tool": tool }))),
            "{label}"
        );
    }
    let (_fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click(mini::MENU_NAME).unwrap();
    ui.click(menu::OPEN_SNAP).unwrap();
    ui.run().unwrap();
    assert_eq!(
        app.borrow().main_tool(),
        Some(Tool::Snap),
        "Snap takes the window"
    );
}

#[test]
fn show_opacity_hides_the_alpha_slider() {
    let (_fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    assert!(ui.has("Alpha"));
    ui.click(mini::MENU_NAME).unwrap();
    ui.click(menu::SHOW_OPACITY).unwrap();
    assert!(!ui.has("Alpha"));
}

#[test]
fn always_on_top_is_offered_only_where_the_desktop_honours_it() {
    let alone = Alone::new(0);
    let mut ui = alone.ui();
    assert!(!ui.has("Pin window"), "no pin in the header");
    ui.click(mini::MENU_NAME).unwrap();
    ui.click(menu::ALWAYS_ON_TOP).unwrap();
    assert!(alone.shared.borrow().2.on_top);

    let alone = Alone::new(0);
    alone.shared.borrow_mut().2.level_ignored = true;
    let mut ui = alone.ui();
    ui.click(mini::MENU_NAME).unwrap();
    assert!(ui.has(menu::SHOW_OPACITY), "the menu is open");
    assert!(!ui.has(menu::ALWAYS_ON_TOP), "Wayland ignores it");
}

#[test]
fn the_adjust_tab_edits_through_commands() {
    let (_fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.get(VALUE).unwrap().focus();
    ui.run().unwrap();
    clear(&mut ui, 12);
    ui.get(VALUE).unwrap().type_text("#9141AC");
    ui.run().unwrap();
    ui.press_key(Modifiers::NONE, egui::Key::Enter).unwrap();
    assert_eq!(pick_hex(&app), "#9141AC");

    ui.click(adjust::EYEDROPPER_NAME).unwrap();
    assert!(sent(&app, "pick.eyedropper", Some(json!({}))));

    ui.click("Was").unwrap();
    assert!(sent(&app, "pick.revert", Some(json!({}))));
    assert_eq!(pick_hex(&app), "#3584E4");

    // The strip: a click uses a color, + adds the current one to the active palette.
    ui.click(&swatch_label(&app, "Anchan Brand", 3)).unwrap();
    assert_eq!(pick_hex(&app), "#E01B24");
    let before = palette(&app, "Anchan Brand").len();
    ui.click(adjust::ADD_NAME).unwrap();
    assert_eq!(palette(&app, "Anchan Brand").len(), before + 1);
}

#[test]
fn the_strip_dropdown_sets_the_active_palette() {
    let (_fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click(adjust::PALETTE_NAME).unwrap();
    ui.click("Gruvbox").unwrap();
    assert!(sent(
        &app,
        "palette.activate",
        Some(json!({ "name": "Gruvbox" }))
    ));
    let list = run(&app, "palette.list", json!({}));
    let active = list["palettes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["active"] == json!(true))
        .unwrap();
    assert_eq!(active["name"], json!("Gruvbox"));
}

#[test]
fn the_swatch_menu_uses_moves_and_removes_colors() {
    let (_fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    // The active palette's first color in the strip, "#1E1E2E".
    let first = ui
        .get(&swatch_label(&app, "Anchan Brand", 0))
        .unwrap()
        .rect()
        .center();
    right_click(&mut ui, first);
    ui.click(menu::USE_COLOR).unwrap();
    assert_eq!(pick_hex(&app), "#1E1E2E");

    right_click(&mut ui, first);
    ui.click(menu::MOVE_TO).unwrap();
    ui.click("Gruvbox").unwrap();
    assert_eq!(palette(&app, "Anchan Brand").len(), 10);
    assert_eq!(palette(&app, "Gruvbox").last().unwrap(), "#1E1E2E");

    let first = ui
        .get(&swatch_label(&app, "Anchan Brand", 0))
        .unwrap()
        .rect()
        .center();
    right_click(&mut ui, first);
    ui.click(menu::REMOVE).unwrap();
    assert_eq!(palette(&app, "Anchan Brand").len(), 9);
    assert_eq!(palette(&app, "Anchan Brand")[0], "#3584E4");
}

#[test]
fn rename_edits_the_color_name_in_place() {
    let (_fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    // Collapse the active card and search it away first: Rename brings it back.
    ui.click("Palettes").unwrap();
    ui.click("Anchan Brand (active)").unwrap();
    ui.type_text(palettes::SEARCH_NAME, "gruv").unwrap();
    ui.click("Adjust").unwrap();
    let label = swatch_label(&app, "Anchan Brand", 2);
    let at = ui.get(&label).unwrap().rect().center();
    right_click(&mut ui, at);
    ui.click(menu::RENAME).unwrap();
    assert!(
        ui.has(palettes::RENAME_NAME),
        "the Palettes tab shows the entry"
    );
    ui.run().unwrap();
    clear(&mut ui, 40);
    ui.get(palettes::RENAME_NAME)
        .unwrap()
        .type_text("Brand Blue");
    ui.run().unwrap();
    ui.press_key(Modifiers::NONE, egui::Key::Enter).unwrap();
    let got = run(&app, "palette.get", json!({ "name": "Anchan Brand" }));
    assert_eq!(got["colors"][2]["name"], json!("Brand Blue"));
    assert!(!ui.has(palettes::RENAME_NAME));
}

#[test]
fn the_palettes_tab_searches_creates_and_expands() {
    let (_fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Palettes").unwrap();
    assert!(ui.has("Anchan Brand (active)"));
    assert!(ui.has("Gruvbox"));
    ui.type_text(palettes::SEARCH_NAME, "gruv").unwrap();
    assert!(ui.has("Gruvbox"));
    assert!(!ui.has("Website 2026"), "filtered out");

    ui.click(palettes::NEW_NAME).unwrap();
    assert!(sent(
        &app,
        "palette.create",
        Some(json!({ "name": "Palette 1" }))
    ));

    // A collapsed card expands into a grid with its own add cell.
    let (_fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Palettes").unwrap();
    assert!(!ui.has("Add color to Gruvbox"));
    ui.click("Gruvbox").unwrap();
    ui.click("Add color to Gruvbox").unwrap();
    assert_eq!(palette(&app, "Gruvbox").len(), 9);
}

#[test]
fn export_and_import_go_through_the_file_chooser() {
    let (fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Palettes").unwrap();
    let path = std::env::temp_dir().join(format!("anchan-M2.17-{}-export.gpl", std::process::id()));
    let _ = std::fs::remove_file(&path);
    fx.set_chosen_file(Some(path.clone()));
    ui.click(palettes::EXPORT).unwrap();
    settle(&mut ui);
    assert!(sent(&app, "palette.export", None));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("Anchan Brand"), "{text}");

    // Importing the same file adds a second copy under a free name.
    run(
        &app,
        "palette.delete",
        json!({ "name": "Anchan Brand", "confirm": true }),
    );
    ui.click(palettes::IMPORT).unwrap();
    settle(&mut ui);
    assert!(sent(&app, "palette.import", None));
    assert_eq!(palette(&app, "Anchan Brand").len(), 11);
    let _ = std::fs::remove_file(&path);
}

/// A swatch's accessible label: its color name, or its hex.
fn swatch_label(app: &App, palette: &str, index: usize) -> String {
    let got = run(app, "palette.get", json!({ "name": palette }));
    got["colors"][index]["name"]
        .as_str()
        .unwrap_or_else(|| got["colors"][index]["color"]["hex"].as_str().unwrap())
        .to_string()
}

/// The mini picker alone, filling a window of its own size.
struct Alone {
    shared: Rc<RefCell<(Session, Dispatcher, MiniState)>>,
}

impl Alone {
    fn new(tab: usize) -> Alone {
        let fx = Fixture::new();
        let mut session = Session::new()
            .unwrap()
            .with_platform(Platform::fixture(&fx));
        session.set_has_window(true);
        add_palettes(&mut session);
        pick_recent(&fx, &mut session);
        exec(&mut session, "pick.alpha.set", json!({ "value": 0.9 }));
        let state = MiniState {
            tab,
            ..MiniState::default()
        };
        Alone {
            shared: Rc::new(RefCell::new((session, Dispatcher::new(), state))),
        }
    }

    fn ui(&self) -> TestUi<'static> {
        let shared = Rc::clone(&self.shared);
        let tokens = Tokens::adwaita(Scheme::Dark, ADWAITA_BLUE);
        TestUi::new(tokens, mini::SIZE, move |ui| {
            let mut guard = shared.borrow_mut();
            let (session, dispatch, state) = &mut *guard;
            let mut cx = Cx::new(session, dispatch, tokens);
            let rect = ui.ctx().content_rect();
            let _ = mini::show(ui, rect, &mut cx, state, &ButtonLayout::gnome_default());
        })
        .unwrap()
    }
}

#[test]
fn adjust_tab_snapshot() {
    let alone = Alone::new(0);
    let mut ui = alone.ui();
    assert_snapshot!("mini-adjust", &ui.render().unwrap());
}

#[test]
fn palettes_tab_snapshot() {
    let alone = Alone::new(1);
    let mut ui = alone.ui();
    assert_snapshot!("mini-palettes", &ui.render().unwrap());
}

#[test]
fn a_pinned_window_reopens_on_top() {
    let (_fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click(mini::MENU_NAME).unwrap();
    ui.click(menu::ALWAYS_ON_TOP).unwrap();
    run(&app, "app.mode", json!({ "tool": "pick", "mode": "full" }));
    ui.run().unwrap();
    run(&app, "app.mode", json!({ "tool": "pick", "mode": "mini" }));
    let mut commands = Vec::new();
    for _ in 0..3 {
        ui.step();
        for out in ui.harness().output().viewport_output.values() {
            commands.extend(out.commands.iter().cloned());
        }
    }
    let on_top = ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop);
    assert!(commands.contains(&on_top), "{commands:?}");
}

#[test]
fn right_click_on_the_header_opens_the_context_menu() {
    let alone = Alone::new(0);
    let mut ui = alone.ui();
    right_click(&mut ui, pos2(215.0, 40.0));
    assert!(ui.has(menu::SHOW_OPACITY));
}

#[test]
fn context_menu_snapshot() {
    let alone = Alone::new(0);
    let mut ui = alone.ui();
    // Right-click on the swatch, which is part of the window background.
    right_click(&mut ui, pos2(60.0, 90.0));
    assert!(ui.has(menu::SHOW_OPACITY), "the context menu is open");
    assert_snapshot!("mini-context-menu", &ui.render().unwrap());
}

#[test]
fn show_magnifier_switches_the_eyedropper_to_the_desktop_picker() {
    let (fx, app) = mini_app();
    fx.set_screen(Some(
        anchan_core::RgbaImage::new(1, 1, vec![0x91, 0x41, 0xAC, 255]).unwrap(),
    ));
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click(mini::MENU_NAME).unwrap();
    ui.click(anchan_ui::pick::SHOW_MAGNIFIER).unwrap();
    settle(&mut ui);
    assert!(sent(
        &app,
        "settings.set",
        Some(json!({ "key": "pick.magnifier", "value": false }))
    ));
    ui.click(adjust::EYEDROPPER_NAME).unwrap();
    settle(&mut ui);
    assert!(sent(&app, "pick.eyedropper", Some(json!({}))));
    assert!(app.borrow().session().loupe().is_none(), "no screenshot");
    assert_eq!(pick_hex(&app), "#9141AC", "picked by the desktop's picker");
}

/// The palette names in library order.
fn library(alone: &Alone) -> Vec<String> {
    let mut guard = alone.shared.borrow_mut();
    exec(&mut guard.0, "palette.list", json!({}))["palettes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_owned())
        .collect()
}

/// A palette's color names, in order.
fn color_names(alone: &Alone, palette: &str) -> Vec<String> {
    let mut guard = alone.shared.borrow_mut();
    exec(&mut guard.0, "palette.get", json!({ "name": palette }))["colors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap().to_owned())
        .collect()
}

/// A double-click at `at`: press and release twice, a frame each, 50 ms apart (the harness's
/// own clock steps past egui's double-click window).
fn double_click(ui: &mut TestUi<'_>, at: Pos2) {
    let mut time = 100.0;
    let mut frame = |ui: &mut TestUi<'_>, event: Event| {
        let input = ui.harness().input_mut();
        input.time = Some(time);
        input.events.push(event);
        ui.step();
        time += 0.05;
    };
    frame(ui, Event::PointerMoved(at));
    for pressed in [true, false, true, false] {
        frame(
            ui,
            Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        );
    }
    ui.run().unwrap();
}

#[test]
fn a_double_click_on_a_palette_name_renames_it() {
    let alone = Alone::new(1);
    let mut ui = alone.ui();
    let at = ui.get("GNOME").unwrap().rect().center();
    double_click(&mut ui, at);
    assert!(ui.has(palettes::PALETTE_NAME_ENTRY));
}

#[test]
fn recent_colors_comes_first_newest_first_and_only_removes() {
    let alone = Alone::new(1);
    let mut ui = alone.ui();
    assert_eq!(library(&alone)[0], "Recent colors");
    assert!(ui.has("Recent colors"));
    assert!(!ui.has("Add color to Recent colors"), "no add cell");
    let names = color_names(&alone, "Recent colors");
    assert_eq!(names.len(), RECENT.len());
    // Its swatch menu only uses, copies out or removes.
    let newest = ui.get(&names[0]).unwrap().rect().center();
    right_click(&mut ui, newest);
    assert!(ui.has(menu::ADD_TO));
    assert!(ui.has(menu::REMOVE));
    assert!(!ui.has(menu::RENAME));
    ui.click(menu::REMOVE).unwrap();
    assert_eq!(color_names(&alone, "Recent colors"), names[1..].to_vec());
}

#[test]
fn delete_removes_the_selected_color() {
    let alone = Alone::new(1);
    let mut ui = alone.ui();
    let names = color_names(&alone, "Recent colors");
    ui.click(&names[1]).unwrap();
    ui.press_key(Modifiers::NONE, egui::Key::Delete).unwrap();
    ui.run().unwrap();
    let left = color_names(&alone, "Recent colors");
    assert_eq!(left, [names[0].clone(), names[2].clone(), names[3].clone()]);
    // Nothing is selected now: Delete again removes nothing.
    ui.press_key(Modifiers::NONE, egui::Key::Delete).unwrap();
    ui.run().unwrap();
    assert_eq!(color_names(&alone, "Recent colors"), left);
}

#[test]
fn a_palette_renames_in_its_header() {
    // Rename… on the header's menu.
    let alone = Alone::new(1);
    let mut ui = alone.ui();
    let at = ui.get("GNOME").unwrap().rect().center();
    right_click(&mut ui, at);
    ui.click(palettes::RENAME_PALETTE).unwrap();
    assert!(ui.has(palettes::PALETTE_NAME_ENTRY));
    ui.get(palettes::PALETTE_NAME_ENTRY)
        .unwrap()
        .type_text(" 2");
    ui.run().unwrap();
    ui.press_key(Modifiers::NONE, egui::Key::Enter).unwrap();
    ui.run().unwrap();
    assert!(library(&alone).contains(&"GNOME 2".to_string()));

    // Esc drops the edit.
    let alone = Alone::new(1);
    let mut ui = alone.ui();
    let at = ui.get("GNOME").unwrap().rect().center();
    right_click(&mut ui, at);
    ui.click(palettes::RENAME_PALETTE).unwrap();
    ui.get(palettes::PALETTE_NAME_ENTRY).unwrap().type_text("x");
    ui.run().unwrap();
    ui.press_key(Modifiers::NONE, egui::Key::Escape).unwrap();
    ui.run().unwrap();
    assert!(!ui.has(palettes::PALETTE_NAME_ENTRY));
    assert!(library(&alone).contains(&"GNOME".to_string()));
}

#[test]
fn delete_palette_offers_undo() {
    let alone = Alone::new(1);
    let mut ui = alone.ui();
    let at = ui.get("GNOME").unwrap().rect().center();
    right_click(&mut ui, at);
    ui.click(palettes::DELETE_PALETTE).unwrap();
    assert!(!library(&alone).contains(&"GNOME".to_string()));
    let toast = alone
        .shared
        .borrow()
        .1
        .toasts()
        .current()
        .map(|t| t.title.clone());
    assert_eq!(toast.as_deref(), Some("Deleted GNOME"));
}

#[test]
fn dragging_a_header_moves_the_palette_but_never_above_recent_colors() {
    let alone = Alone::new(1);
    let mut ui = alone.ui();
    assert_eq!(
        library(&alone),
        [
            "Recent colors",
            "Anchan Brand",
            "GNOME",
            "Gruvbox",
            "Website 2026"
        ]
    );
    // GNOME onto the top of Anchan Brand's card.
    let from = ui.get("GNOME").unwrap().rect().center();
    let to = ui.get("Anchan Brand (active)").unwrap().rect().min + egui::vec2(20.0, 4.0);
    crate::support::drag_by(&mut ui, from, to - from);
    ui.run().unwrap();
    assert_eq!(
        library(&alone),
        [
            "Recent colors",
            "GNOME",
            "Anchan Brand",
            "Gruvbox",
            "Website 2026"
        ]
    );
    // Dropped at the very top, it stays below Recent colors.
    let from = ui.get("Anchan Brand (active)").unwrap().rect().center();
    let top = ui.get("Recent colors").unwrap().rect().min + egui::vec2(20.0, 2.0);
    crate::support::drag_by(&mut ui, from, top - from);
    ui.run().unwrap();
    assert_eq!(library(&alone)[..2], ["Recent colors", "Anchan Brand"]);
}

/// Drags the color named `from` onto the point `to`.
fn drag_color(ui: &mut TestUi<'_>, from: &str, to: Pos2) {
    let at = ui.get(from).unwrap().rect().center();
    crate::support::drag_by(ui, at, to - at);
    ui.run().unwrap();
}

#[test]
fn a_color_drags_to_a_new_place_in_its_palette() {
    let alone = Alone::new(1);
    let mut ui = alone.ui();
    let names = color_names(&alone, "Anchan Brand");
    // The first color onto the fourth: it lands before it, at index 2.
    let to = ui.get(&names[3]).unwrap().rect().center();
    drag_color(&mut ui, &names[0], to);
    let after = color_names(&alone, "Anchan Brand");
    assert_eq!(
        after[..3],
        [names[1].clone(), names[2].clone(), names[0].clone()]
    );
    assert_eq!(after.len(), names.len());
}

#[test]
fn a_color_drags_into_another_palette() {
    let alone = Alone::new(1);
    let mut ui = alone.ui();
    let brand = color_names(&alone, "Anchan Brand");
    let gnome = color_names(&alone, "GNOME").len();
    // Onto GNOME's collapsed card: the end of GNOME.
    let to = ui.get("GNOME").unwrap().rect().center();
    drag_color(&mut ui, &brand[1], to);
    assert_eq!(color_names(&alone, "Anchan Brand").len(), brand.len() - 1);
    let into = color_names(&alone, "GNOME");
    assert_eq!(into.len(), gnome + 1);
    assert_eq!(into.last(), Some(&brand[1]));
}

#[test]
fn a_recent_color_is_copied_out_and_nothing_drops_into_recent_colors() {
    let alone = Alone::new(1);
    let mut ui = alone.ui();
    let recent = color_names(&alone, "Recent colors");
    let brand = color_names(&alone, "Anchan Brand");
    let to = ui.get(&brand[1]).unwrap().rect().center();
    drag_color(&mut ui, &recent[0], to);
    assert_eq!(
        color_names(&alone, "Recent colors"),
        recent,
        "kept in the history"
    );
    let after = color_names(&alone, "Anchan Brand");
    assert_eq!(after.len(), brand.len() + 1);
    assert_eq!(
        after[1], recent[0],
        "copied before the color it was dropped on"
    );

    let to = ui.get(&recent[2]).unwrap().rect().center();
    drag_color(&mut ui, &after[0], to);
    assert_eq!(color_names(&alone, "Recent colors"), recent);
    assert_eq!(color_names(&alone, "Anchan Brand"), after);
}

/// Opens the Adjust tab's palette dropdown and chooses `name`.
fn choose_strip(ui: &mut TestUi<'_>, name: &str) {
    ui.click(adjust::PALETTE_NAME).unwrap();
    ui.click(name).unwrap();
    ui.run().unwrap();
}

#[test]
fn the_strip_shows_recent_colors_without_making_it_active() {
    let alone = Alone::new(0);
    let mut ui = alone.ui();
    let recent = color_names(&alone, "Recent colors");
    assert!(!ui.has(&recent[0]), "the active palette shows first");
    choose_strip(&mut ui, "Recent colors");
    assert!(ui.has(&recent[0]) && ui.has(&recent[3]));
    assert!(!ui.has(adjust::ADD_NAME), "Recent colors takes no colors");
    let active = {
        let mut guard = alone.shared.borrow_mut();
        exec(&mut guard.0, "palette.list", json!({}))["palettes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["active"] == true)
            .map(|p| p["name"].as_str().unwrap().to_owned())
    };
    assert_eq!(
        active.as_deref(),
        Some("Anchan Brand"),
        "still the active palette"
    );
    // Read only here: Delete leaves it alone.
    ui.click(&recent[1]).unwrap();
    ui.press_key(Modifiers::NONE, egui::Key::Delete).unwrap();
    ui.run().unwrap();
    assert_eq!(color_names(&alone, "Recent colors"), recent);
    // Back to a palette, which becomes active.
    choose_strip(&mut ui, "GNOME");
    assert!(ui.has(adjust::ADD_NAME));
}

#[test]
fn the_strip_reorders_and_deletes_like_the_palettes_tab() {
    let alone = Alone::new(0);
    let mut ui = alone.ui();
    let names = color_names(&alone, "Anchan Brand");
    let to = ui.get(&names[3]).unwrap().rect().center();
    drag_color(&mut ui, &names[0], to);
    let moved = color_names(&alone, "Anchan Brand");
    assert_eq!(
        moved[..3],
        [names[1].clone(), names[2].clone(), names[0].clone()]
    );

    ui.click(&moved[1]).unwrap();
    ui.press_key(Modifiers::NONE, egui::Key::Delete).unwrap();
    ui.run().unwrap();
    let left = color_names(&alone, "Anchan Brand");
    assert_eq!(left.len(), names.len() - 1);
    assert!(!left.contains(&moved[1]));
}

#[test]
fn the_swatch_copy_button_copies_in_the_entrys_format() {
    let (fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    run(&app, "pick.set", json!({ "value": "#33D17A" }));
    ui.run().unwrap();
    ui.click(adjust::FORMAT_NAME).unwrap();
    ui.click("rgb(51, 209, 122)").unwrap();
    ui.click(adjust::COPY_NAME).unwrap();
    settle(&mut ui);
    assert!(sent(&app, "pick.copy", Some(json!({ "format": "rgb" }))));
    assert_eq!(
        fx.clipboard(),
        Some(anchan_engine::ClipboardData::Text(
            "rgb(51, 209, 122)".into()
        ))
    );
    assert!(!ui.has("Copy as"), "no Copy as menu any more");
}
