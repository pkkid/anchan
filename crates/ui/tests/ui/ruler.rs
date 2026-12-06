//! The ruler window: `ruler.show` opens an undecorated, transparent viewport sized from the
//! settings; drags move and resize it through compositor viewport commands; Esc, the menu and
//! a double-click run their commands. Viewport commands are read from the harness output of
//! each frame, so nothing reaches a real compositor.

use anchan_engine::{Session, Tool};
use anchan_ui::ruler::{self, BODY_LABEL, END_LABEL, START_LABEL, menu, settings};
use anchan_ui::{Run, Window};
use anchan_ui_kit::Scheme;
use egui::{Event, Key, Modifiers, PointerButton, ResizeDirection, Vec2, ViewportCommand};
use serde_json::json;

use crate::support::{
    WIDE, app, button, center, drag_by, frames, harness, ruler_app, sent, toast_title,
};

fn has(commands: &[ViewportCommand], want: &ViewportCommand) -> bool {
    commands.iter().any(|c| c == want)
}

#[test]
fn ruler_show_opens_an_undecorated_transparent_viewport_sized_from_settings() {
    let app = app(Scheme::Light, Tool::Pick);
    let mut ui = harness(&app, Scheme::Light, WIDE);
    assert!(!app.borrow().is_open(Window::Ruler));
    let show = app.borrow_mut().run("ruler.show", json!({ "length": 720 }));
    assert!(matches!(show, Run::Done(_)), "{show:?}");
    ui.run().unwrap();
    assert!(app.borrow().is_open(Window::Ruler), "ruler.show opens it");
    assert!(
        ui.has(START_LABEL) && ui.has(END_LABEL),
        "the ruler is drawn"
    );

    let builder = ruler::viewport(app.borrow().session(), anchan_ui::app::APP_ID);
    assert_eq!(builder.decorations, Some(false), "no decorations");
    assert_eq!(builder.transparent, Some(true), "a transparent surface");
    assert_eq!(
        builder.inner_size,
        Some(Vec2::new(720.0, 40.0)),
        "sized from settings"
    );
    let clear = eframe::App::clear_color(&*app.borrow(), &egui::Visuals::light());
    assert_eq!(clear, [0.0; 4], "a transparent clear color");

    let rotate = app.borrow_mut().run("ruler.rotate", json!({}));
    assert!(matches!(rotate, Run::Done(_)), "{rotate:?}");
    let builder = ruler::viewport(app.borrow().session(), anchan_ui::app::APP_ID);
    assert_eq!(
        builder.inner_size,
        Some(Vec2::new(40.0, 720.0)),
        "vertical is tall"
    );
}

#[test]
fn a_fresh_session_opens_the_default_ruler_size() {
    let session = Session::new().unwrap();
    let builder = ruler::viewport(&session, "test");
    assert_eq!(builder.inner_size, Some(ruler::SIZE));
}

#[test]
fn a_primary_drag_on_the_body_moves_the_window() {
    let (_app, mut ui) = ruler_app();
    let at = center(&ui, BODY_LABEL);
    let commands = drag_by(&mut ui, at, Vec2::new(40.0, 10.0));
    assert!(has(&commands, &ViewportCommand::StartDrag), "{commands:?}");
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, ViewportCommand::BeginResize(_))),
        "the body moves, it does not resize: {commands:?}"
    );
}

#[test]
fn a_locked_ruler_does_not_move() {
    let (app, mut ui) = ruler_app();
    let lock = app
        .borrow_mut()
        .run("ruler.lock.set", json!({ "on": true }));
    assert!(matches!(lock, Run::Done(_)), "{lock:?}");
    ui.run().unwrap();
    let at = center(&ui, BODY_LABEL);
    let commands = drag_by(&mut ui, at, Vec2::new(40.0, 0.0));
    assert!(!has(&commands, &ViewportCommand::StartDrag), "{commands:?}");
}

#[test]
fn a_drag_on_an_end_resizes_the_window() {
    let (_app, mut ui) = ruler_app();
    let at = center(&ui, END_LABEL);
    let commands = drag_by(&mut ui, at, Vec2::new(30.0, 0.0));
    let east = ViewportCommand::BeginResize(ResizeDirection::East);
    assert!(has(&commands, &east), "{commands:?}");
    assert!(!has(&commands, &ViewportCommand::StartDrag), "{commands:?}");

    let at = center(&ui, START_LABEL);
    let commands = drag_by(&mut ui, at, Vec2::new(-30.0, 0.0));
    let west = ViewportCommand::BeginResize(ResizeDirection::West);
    assert!(has(&commands, &west), "{commands:?}");
}

#[test]
fn a_vertical_ruler_resizes_from_its_top_and_bottom() {
    let (app, mut ui) = ruler_app();
    let set = app
        .borrow_mut()
        .run("ruler.orientation.set", json!({ "value": "vertical" }));
    assert!(matches!(set, Run::Done(_)), "{set:?}");
    ui.run().unwrap();
    let at = center(&ui, END_LABEL);
    let commands = drag_by(&mut ui, at, Vec2::new(0.0, 30.0));
    let south = ViewportCommand::BeginResize(ResizeDirection::South);
    assert!(has(&commands, &south), "{commands:?}");
}

#[test]
fn escape_sends_ruler_hide_and_closes_the_ruler() {
    let (app, mut ui) = ruler_app();
    assert!(app.borrow().is_open(Window::Ruler));
    ui.press_key(Modifiers::NONE, Key::Escape).unwrap();
    assert!(
        sent(&app, "ruler.hide", Some(json!({}))),
        "Esc runs ruler.hide"
    );
    assert!(!app.borrow().is_open(Window::Ruler), "and the ruler closes");
}

#[test]
fn right_click_opens_the_menu_and_keep_on_top_explains_the_window_menu() {
    let (app, mut ui) = ruler_app();
    assert!(!ui.has(menu::KEEP_ON_TOP));
    let at = center(&ui, BODY_LABEL);
    frames(
        &mut ui,
        vec![
            Event::PointerMoved(at),
            button(at, PointerButton::Secondary, true),
            button(at, PointerButton::Secondary, false),
        ],
    );
    ui.run().unwrap();
    assert!(
        ui.has(menu::KEEP_ON_TOP) && ui.has(menu::CLOSE),
        "the menu is open"
    );

    ui.click(menu::KEEP_ON_TOP).unwrap();
    assert!(sent(&app, "ruler.keep_on_top", Some(json!({}))));
    assert_eq!(
        toast_title(&app).as_deref(),
        Some(ruler::WINDOW_MENU_HINT),
        "the window-menu request never fails silently"
    );
    assert!(app.borrow().is_open(Window::Ruler));
}

#[test]
fn the_menu_close_item_hides_the_ruler() {
    let (app, mut ui) = ruler_app();
    let at = center(&ui, BODY_LABEL);
    frames(
        &mut ui,
        vec![
            Event::PointerMoved(at),
            button(at, PointerButton::Secondary, true),
            button(at, PointerButton::Secondary, false),
        ],
    );
    ui.run().unwrap();
    ui.click(menu::CLOSE).unwrap();
    assert!(sent(&app, "ruler.hide", Some(json!({}))));
    assert!(!app.borrow().is_open(Window::Ruler));
}

#[test]
fn double_click_opens_the_settings_dialog() {
    let (app, mut ui) = ruler_app();
    let at = center(&ui, BODY_LABEL);
    frames(&mut ui, vec![Event::PointerMoved(at)]);
    // Both clicks in one frame: each harness frame advances the clock past the double-click
    // delay.
    let events = &mut ui.harness().input_mut().events;
    for pressed in [true, false, true, false] {
        events.push(button(at, PointerButton::Primary, pressed));
    }
    ui.step();
    ui.run().unwrap();
    assert!(ui.has(settings::PRESETS), "the dialog is open");
    assert_eq!(toast_title(&app), None, "and no toast");
}

#[test]
fn a_new_length_does_not_resize_the_window_through_its_builder() {
    // The ruler sizes its own window; a builder that followed `ruler.length` would be sent
    // again by eframe with every length a resize drag saves, fighting the drag.
    let (app, mut ui) = ruler_app();
    let opened = app.borrow().root_viewport().and_then(|b| b.inner_size);
    assert_eq!(opened, Some(ruler::SIZE));
    let set = app
        .borrow_mut()
        .run("ruler.length.set", json!({ "px": 800 }));
    assert!(matches!(set, Run::Done(_)), "{set:?}");
    ui.run().unwrap();
    let now = app.borrow().root_viewport().and_then(|b| b.inner_size);
    assert_eq!(
        now,
        Some(ruler::SIZE),
        "the builder keeps the size it opened at"
    );
}
