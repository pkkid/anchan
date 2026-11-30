//! The ruler's right-click menu: a snapshot against the mockup (dark, Background open), each
//! item sending its command through the app, Keep on Top… pushing the `ShowWindowMenu` window
//! request, and the menu closing after an item or Esc. The menu's own window is embedded in
//! the harness, so nothing reaches a compositor.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use egui::{Color32, Event, Key, Modifiers, PointerButton, Pos2};
use serde_json::{Value, json};
use shade_engine::{Session, Tool, WindowRequest};
use shade_ui::ruler::{self, BODY_LABEL, menu, settings};
use shade_ui::{Cx, Dispatcher, Window};
use shade_ui_kit::testing::TestUi;
use shade_ui_kit::tokens::ADWAITA_BLUE;
use shade_ui_kit::{Scheme, Tokens, assert_snapshot};

use crate::support::{App, WIDE, app, harness, sent};

/// The desktop behind the snapshot, so the menu's shadow and corners show.
const DESKTOP: Color32 = Color32::from_rgb(0x5b, 0x4a, 0x9e);

fn button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// A ruler-only app in the harness with its menu opened by a right-click on the body.
fn open_menu() -> (App, TestUi<'static>) {
    let app = app(Scheme::Light, Tool::Ruler);
    let mut ui = harness(&app, Scheme::Light, WIDE);
    right_click(&mut ui);
    (app, ui)
}

fn right_click(ui: &mut TestUi<'_>) {
    let at = ui.get(BODY_LABEL).unwrap().rect().center();
    for event in [
        Event::PointerMoved(at),
        button(at, PointerButton::Secondary, true),
        button(at, PointerButton::Secondary, false),
    ] {
        ui.harness().input_mut().events.push(event);
        ui.step();
    }
    ui.run().unwrap();
    assert!(ui.has(menu::KEEP_ON_TOP), "the menu is open");
}

/// Hovers the submenu item `label` until its submenu shows `want`.
fn open_submenu(ui: &mut TestUi<'_>, label: &str, want: &str) {
    let at = ui.get(label).unwrap().rect().center();
    ui.harness()
        .input_mut()
        .events
        .push(Event::PointerMoved(at));
    ui.run().unwrap();
    if !ui.has(want) {
        ui.click(label).unwrap();
    }
    assert!(ui.has(want), "{label} opens its submenu");
}

fn setting(app: &App, key: &str) -> Value {
    app.borrow().session().settings().get(key).unwrap()
}

fn toast_title(app: &App) -> Option<String> {
    app.borrow()
        .dispatcher()
        .toasts()
        .current()
        .map(|t| t.title.clone())
}

#[test]
fn ruler_menu_snapshot_matches_the_mockup() {
    let tokens = Tokens::adwaita(Scheme::Dark, ADWAITA_BLUE);
    let state = Rc::new(RefCell::new((Session::new().unwrap(), Dispatcher::new())));
    let fresh = Rc::new(Cell::new(true));
    let shared = Rc::clone(&state);
    let first = Rc::clone(&fresh);
    let size = menu::window_size(&tokens);
    let mut ui = TestUi::new(tokens, size, move |ui| {
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, DESKTOP);
        let mut guard = shared.borrow_mut();
        let (session, dispatch) = &mut *guard;
        let mut cx = Cx::new(session, dispatch, tokens);
        menu::body(ui, &mut cx, first.replace(false));
    })
    .unwrap();
    for label in [
        menu::HORIZONTAL,
        menu::VERTICAL,
        menu::BACKGROUND,
        menu::OPACITY,
        menu::LENGTH,
        menu::BLUR,
        menu::KEEP_ON_TOP,
        menu::LOCK,
        menu::READOUT,
        menu::SETTINGS,
        menu::CLOSE,
    ] {
        assert!(ui.has(label), "{label} is in the menu");
    }
    open_submenu(&mut ui, menu::BACKGROUND, menu::CUSTOM);
    let image = ui.render().unwrap();
    assert_snapshot!("ruler-menu", &image);
}

#[test]
fn keep_on_top_pushes_the_window_menu_request() {
    let (state, mut ui) = menu_only();
    ui.click(menu::KEEP_ON_TOP).unwrap();
    // A command that needs the display is queued; pump it as the app does each frame.
    let mut guard = state.borrow_mut();
    let (session, dispatch) = &mut *guard;
    while dispatch.pump(session) {}
    assert!(dispatch.sent().any(|(id, _)| id == "ruler.keep_on_top"));
    let requests = session.take_window_requests();
    drop(guard);
    assert_eq!(
        requests,
        vec![WindowRequest::ShowWindowMenu { tool: Tool::Ruler }]
    );
    assert!(!ui.has(menu::KEEP_ON_TOP), "the menu closed");
}

#[test]
fn keep_on_top_explains_the_window_menu_in_the_app() {
    let (app, mut ui) = open_menu();
    ui.click(menu::KEEP_ON_TOP).unwrap();
    assert!(sent(&app, "ruler.keep_on_top", Some(json!({}))));
    assert_eq!(
        toast_title(&app).as_deref(),
        Some(ruler::WINDOW_MENU_HINT),
        "never fails silently"
    );
    assert!(!ui.has(menu::KEEP_ON_TOP), "the menu closed");
    assert!(app.borrow().is_open(Window::Ruler));
}

#[test]
fn orientation_radios_send_orientation_set() {
    let (app, mut ui) = open_menu();
    ui.click(menu::VERTICAL).unwrap();
    assert!(sent(
        &app,
        "ruler.orientation.set",
        Some(json!({ "value": "vertical" }))
    ));
    assert_eq!(setting(&app, "ruler.orientation"), json!("vertical"));
    assert!(!ui.has(menu::VERTICAL), "the menu closed");

    right_click(&mut ui);
    ui.click(menu::HORIZONTAL).unwrap();
    assert!(sent(
        &app,
        "ruler.orientation.set",
        Some(json!({ "value": "horizontal" }))
    ));
    assert_eq!(setting(&app, "ruler.orientation"), json!("horizontal"));
}

#[test]
fn background_swatches_apply_presets_and_plus_opens_settings() {
    let (app, mut ui) = open_menu();
    open_submenu(&mut ui, menu::BACKGROUND, "Ink");
    ui.click("Ink").unwrap();
    assert!(sent(
        &app,
        "ruler.preset.apply",
        Some(json!({ "name": "ink" }))
    ));
    assert_eq!(setting(&app, "ruler.background"), json!("#1E1E1E"));
    assert!(!ui.has(menu::KEEP_ON_TOP), "the menu closed");

    right_click(&mut ui);
    open_submenu(&mut ui, menu::BACKGROUND, menu::CUSTOM);
    ui.click(menu::CUSTOM).unwrap();
    ui.run().unwrap();
    assert!(ui.has(settings::PRESETS), "+ opens the settings dialog");
}

#[test]
fn opacity_and_length_items_send_their_commands() {
    let (app, mut ui) = open_menu();
    open_submenu(&mut ui, menu::OPACITY, "50%");
    ui.click("50%").unwrap();
    assert!(sent(
        &app,
        "ruler.style.set",
        Some(json!({ "opacity": 50 }))
    ));
    assert_eq!(setting(&app, "ruler.opacity"), json!(50));

    right_click(&mut ui);
    open_submenu(&mut ui, menu::LENGTH, "800 px");
    ui.click("800 px").unwrap();
    assert!(sent(&app, "ruler.length.set", Some(json!({ "px": 800 }))));
    assert_eq!(setting(&app, "ruler.length"), json!(800));
}

#[test]
fn lock_and_readout_checks_flip_their_settings() {
    let (app, mut ui) = open_menu();
    ui.click(menu::LOCK).unwrap();
    assert!(sent(&app, "ruler.lock.set", Some(json!({ "on": true }))));
    assert_eq!(setting(&app, "ruler.lock"), json!(true));

    right_click(&mut ui);
    ui.click(menu::READOUT).unwrap();
    assert!(sent(
        &app,
        "ruler.readout.set",
        Some(json!({ "on": false }))
    ));
    assert_eq!(setting(&app, "ruler.readout"), json!(false));
}

#[test]
fn blur_check_flips_its_setting() {
    let (app, mut ui) = open_menu();
    ui.click(menu::BLUR).unwrap();
    assert!(sent(&app, "ruler.blur.set", Some(json!({ "on": true }))));
    assert_eq!(setting(&app, "ruler.blur"), json!(true));
    assert_eq!(toast_title(&app), None);
}

#[test]
fn settings_opens_the_dialog_and_close_hides_the_ruler() {
    let (app, mut ui) = open_menu();
    ui.click(menu::SETTINGS).unwrap();
    ui.run().unwrap();
    assert!(ui.has(settings::PRESETS), "the dialog is open");
    assert!(!ui.has(menu::SETTINGS), "the menu closed");
    // The dialog's close button.
    ui.click("Close").unwrap();
    ui.run().unwrap();
    assert!(!ui.has(settings::PRESETS), "the dialog closed");

    right_click(&mut ui);
    ui.click(menu::CLOSE).unwrap();
    assert!(sent(&app, "ruler.hide", Some(json!({}))));
    assert!(!app.borrow().is_open(Window::Ruler));
}

/// The menu alone in the harness, opened on the first frame, on a fresh session.
fn menu_only() -> (Rc<RefCell<(Session, Dispatcher)>>, TestUi<'static>) {
    let tokens = Tokens::adwaita(Scheme::Light, ADWAITA_BLUE);
    let mut session = Session::new().unwrap();
    // As the app does: the window commands need a UI attached.
    session.set_has_window(true);
    let state = Rc::new(RefCell::new((session, Dispatcher::new())));
    let fresh = Rc::new(Cell::new(true));
    let shared = Rc::clone(&state);
    let ui = TestUi::new(tokens, menu::window_size(&tokens), move |ui| {
        let mut guard = shared.borrow_mut();
        let (session, dispatch) = &mut *guard;
        let mut cx = Cx::new(session, dispatch, tokens);
        menu::body(ui, &mut cx, fresh.replace(false));
    })
    .unwrap();
    (state, ui)
}

#[test]
fn escape_closes_the_menu_without_a_command() {
    // In the app the menu window has the focus, so Esc never reaches the ruler's keys.
    let (state, mut ui) = menu_only();
    assert!(ui.has(menu::KEEP_ON_TOP));
    ui.press_key(Modifiers::NONE, Key::Escape).unwrap();
    assert!(!ui.has(menu::KEEP_ON_TOP), "Esc closes the menu");
    assert_eq!(state.borrow().1.sent().count(), 0, "and runs nothing");
}

#[test]
fn a_click_runs_its_command_once() {
    let (app, mut ui) = open_menu();
    ui.click(menu::LOCK).unwrap();
    ui.run().unwrap();
    let count = app
        .borrow()
        .dispatcher()
        .sent()
        .filter(|(id, _)| *id == "ruler.lock.set")
        .count();
    assert_eq!(count, 1);
}

#[test]
fn a_click_on_the_ruler_dismisses_the_menu() {
    let (app, mut ui) = open_menu();
    let at = ui.get(BODY_LABEL).unwrap().rect().center();
    for event in [
        Event::PointerMoved(at),
        button(at, PointerButton::Primary, true),
        button(at, PointerButton::Primary, false),
    ] {
        ui.harness().input_mut().events.push(event);
        ui.step();
    }
    ui.run().unwrap();
    assert!(!ui.has(menu::KEEP_ON_TOP), "the menu closed");
    assert!(app.borrow().is_open(Window::Ruler), "the ruler stays");
}

#[test]
fn a_menu_open_when_the_ruler_hides_does_not_come_back_with_it() {
    let (app, mut ui) = open_menu();
    let hide = app.borrow_mut().run("ruler.hide", json!({}));
    assert!(matches!(hide, shade_ui::Run::Done(_)), "{hide:?}");
    ui.run().unwrap();
    assert!(!ui.has(menu::KEEP_ON_TOP));
    let show = app.borrow_mut().run("ruler.show", json!({}));
    assert!(matches!(show, shade_ui::Run::Done(_)), "{show:?}");
    ui.run().unwrap();
    assert!(app.borrow().is_open(Window::Ruler));
    assert!(!ui.has(menu::KEEP_ON_TOP), "the menu stays closed");
}
