//! The mini picker: its two tabs, the context menu and the swatch menu, driven through the
//! harness on a Fixture session. Snapshots draw the window alone at its own size.

use std::cell::RefCell;
use std::rc::Rc;

use egui::{Event, Modifiers, PointerButton, Pos2, ViewportCommand, pos2};
use egui_kittest::kittest::NodeT;
use serde_json::{Value, json};
use shade_engine::{ClipboardData, Fixture, Platform, Session, Tool};
use shade_ui::mini::{self, MiniState, adjust, menu, palettes};
use shade_ui::pick::adjust::ENTRY_NAME as VALUE;
use shade_ui::{Cx, Dispatcher, Run, ShadeApp, Window};
use shade_ui_kit::testing::TestUi;
use shade_ui_kit::tokens::ADWAITA_BLUE;
use shade_ui_kit::widgets::ButtonLayout;
use shade_ui_kit::{Scheme, Tokens, assert_snapshot};

use crate::support::{App, WIDE, harness, pick_hex, sent};

/// The palettes of the mockups.
const PALETTES: &[(&str, &[&str])] = &[
    (
        "Shade Brand",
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

/// A mini-picker-only app on a Fixture, with the mockup palettes.
fn mini_app() -> (Fixture, App) {
    let fx = Fixture::new();
    let mut session = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    add_palettes(&mut session);
    let mut app = ShadeApp::new(session, Tool::PickMini).unwrap();
    let style = app.run(
        "settings.set",
        json!({ "key": "general.style", "value": "dark" }),
    );
    assert!(matches!(style, Run::Done(_)), "{style:?}");
    (fx, Rc::new(RefCell::new(app)))
}

fn run(app: &App, id: &str, params: Value) -> Value {
    match app.borrow_mut().run(id, params) {
        Run::Done(v) => v,
        other => panic!("{id}: {other:?}"),
    }
}

/// Runs frames until queued commands (they wait a frame) have run.
fn settle(ui: &mut TestUi<'_>) {
    for _ in 0..4 {
        ui.step();
    }
    ui.run().unwrap();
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
fn paste_color_sets_the_color_from_the_clipboard() {
    let (fx, app) = mini_app();
    fx.set_clipboard(Some(ClipboardData::Text(
        "brand red is #E01B24, really".into(),
    )));
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click(mini::MENU_NAME).unwrap();
    ui.click(menu::PASTE).unwrap();
    settle(&mut ui);
    assert!(sent(&app, "pick.paste", Some(json!({}))));
    assert_eq!(pick_hex(&app), "#E01B24");
    assert_eq!(value_of(&ui, VALUE), "#E01B24");
}

#[test]
fn open_full_window_opens_the_pick_window() {
    let (_fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    assert!(!app.borrow().is_open(Window::Main));
    ui.click(mini::MENU_NAME).unwrap();
    ui.click(menu::OPEN_FULL).unwrap();
    assert!(sent(&app, "app.open", Some(json!({ "tool": "pick" }))));
    assert!(app.borrow().is_open(Window::Main));
    assert_eq!(app.borrow().main_tool(), Some(Tool::Pick));
    assert!(app.borrow().is_open(Window::Mini), "the mini picker stays");
}

#[test]
fn the_color_format_submenu_shows_live_values_and_sets_the_entry() {
    let (_fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    run(&app, "pick.set", json!({ "value": "#33D17A" }));
    ui.run().unwrap();
    ui.click(mini::MENU_NAME).unwrap();
    ui.click(menu::COLOR_FORMAT).unwrap();
    let list = run(&app, "pick.format.list", json!({}));
    let formats = list["formats"].as_array().unwrap();
    assert_eq!(formats.len(), 8);
    for f in formats {
        let text = f["example"].as_str().unwrap();
        assert!(ui.has(text), "the submenu shows {text}");
    }
    assert!(
        ui.has("rgb(51, 209, 122)"),
        "values are the current color's"
    );

    ui.click("rgb(51, 209, 122)").unwrap();
    assert!(!ui.has(menu::COLOR_FORMAT), "the menu closed");
    assert_eq!(value_of(&ui, VALUE), "rgb(51, 209, 122)");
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
fn the_pin_toggles_always_on_top() {
    let (_fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let toggled = |ui: &TestUi<'_>| {
        ui.get(mini::PIN_NAME).unwrap().accesskit_node().toggled()
            == Some(egui::accesskit::Toggled::True)
    };
    assert!(!toggled(&ui));
    ui.click(mini::PIN_NAME).unwrap();
    assert!(toggled(&ui));
    ui.click(mini::MENU_NAME).unwrap();
    let item = ui
        .get(menu::ALWAYS_ON_TOP)
        .unwrap()
        .accesskit_node()
        .toggled();
    assert_eq!(
        item,
        Some(egui::accesskit::Toggled::True),
        "the menu agrees"
    );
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
    assert!(sent(&app, "pick.loupe.open", Some(json!({}))));

    ui.click("Was").unwrap();
    assert!(sent(&app, "pick.revert", Some(json!({}))));
    assert_eq!(pick_hex(&app), "#3584E4");

    // The strip: a click uses a color, + adds the current one to the active palette.
    ui.click(&swatch_label(&app, "Shade Brand", 3)).unwrap();
    assert_eq!(pick_hex(&app), "#E01B24");
    let before = palette(&app, "Shade Brand").len();
    ui.click(adjust::ADD_NAME).unwrap();
    assert_eq!(palette(&app, "Shade Brand").len(), before + 1);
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
        .get(&swatch_label(&app, "Shade Brand", 0))
        .unwrap()
        .rect()
        .center();
    right_click(&mut ui, first);
    ui.click(menu::USE_COLOR).unwrap();
    assert_eq!(pick_hex(&app), "#1E1E2E");

    right_click(&mut ui, first);
    ui.click(menu::MOVE_TO).unwrap();
    ui.click("Gruvbox").unwrap();
    assert_eq!(palette(&app, "Shade Brand").len(), 10);
    assert_eq!(palette(&app, "Gruvbox").last().unwrap(), "#1E1E2E");

    let first = ui
        .get(&swatch_label(&app, "Shade Brand", 0))
        .unwrap()
        .rect()
        .center();
    right_click(&mut ui, first);
    ui.click(menu::REMOVE).unwrap();
    assert_eq!(palette(&app, "Shade Brand").len(), 9);
    assert_eq!(palette(&app, "Shade Brand")[0], "#3584E4");
}

#[test]
fn rename_edits_the_color_name_in_place() {
    let (_fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    // Collapse the active card and search it away first: Rename brings it back.
    ui.click("Palettes").unwrap();
    ui.click("Shade Brand (active)").unwrap();
    ui.type_text(palettes::SEARCH_NAME, "gruv").unwrap();
    ui.click("Adjust").unwrap();
    let label = swatch_label(&app, "Shade Brand", 2);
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
    let got = run(&app, "palette.get", json!({ "name": "Shade Brand" }));
    assert_eq!(got["colors"][2]["name"], json!("Brand Blue"));
    assert!(!ui.has(palettes::RENAME_NAME));
}

#[test]
fn the_palettes_tab_searches_creates_and_expands() {
    let (_fx, app) = mini_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    ui.click("Palettes").unwrap();
    assert!(ui.has("Shade Brand (active)"));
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
    let path = std::env::temp_dir().join(format!("shade-M2.17-{}-export.gpl", std::process::id()));
    let _ = std::fs::remove_file(&path);
    fx.set_chosen_file(Some(path.clone()));
    ui.click(palettes::EXPORT).unwrap();
    settle(&mut ui);
    assert!(sent(&app, "palette.export", None));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("Shade Brand"), "{text}");

    // Importing the same file adds a second copy under a free name.
    run(
        &app,
        "palette.delete",
        json!({ "name": "Shade Brand", "confirm": true }),
    );
    ui.click(palettes::IMPORT).unwrap();
    settle(&mut ui);
    assert!(sent(&app, "palette.import", None));
    assert_eq!(palette(&app, "Shade Brand").len(), 11);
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
    ui.click(mini::PIN_NAME).unwrap();
    run(&app, "app.open", json!({ "tool": "pick" }));
    ui.run().unwrap();
    app.borrow_mut().close(Window::Mini);
    ui.run().unwrap();
    run(&app, "app.open", json!({ "tool": "pick-mini" }));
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
    assert!(ui.has(menu::PASTE));
}

#[test]
fn context_menu_snapshot() {
    let alone = Alone::new(0);
    let mut ui = alone.ui();
    // Right-click on the swatch, which is part of the window background.
    right_click(&mut ui, pos2(60.0, 90.0));
    assert!(ui.has(menu::PASTE), "the context menu is open");
    assert_snapshot!("mini-context-menu", &ui.render().unwrap());
}
