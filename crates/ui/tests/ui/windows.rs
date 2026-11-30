//! Which window the root viewport hosts (issue #182). On Wayland a window cannot be hidden, so
//! the root is always a real Shade window: the one the process starts with, the main window
//! whenever it is open, and another open window when the one it hosts closes.

use std::cell::RefCell;
use std::rc::Rc;

use egui::Vec2;
use serde_json::json;
use shade_core::RgbaImage;
use shade_engine::{Fixture, Platform, Session, Tool};
use shade_ui::app::next_root;
use shade_ui::{Run, ShadeApp, Window, mini};
use shade_ui_kit::Scheme;

use crate::support::{App, WIDE, app, harness};

/// The root viewport's title, size and flags after the last frame.
fn root(app: &App) -> (Window, Option<String>, Option<Vec2>, Option<bool>) {
    let app = app.borrow();
    let builder = app.root_viewport().unwrap();
    (
        app.root_window(),
        builder.title.clone(),
        builder.inner_size,
        builder.fullscreen,
    )
}

fn open(app: &App, tool: &str) {
    let opened = app.borrow_mut().run("app.open", json!({ "tool": tool }));
    assert!(matches!(opened, Run::Done(_)), "{opened:?}");
}

#[test]
fn next_root_prefers_the_main_window_then_keeps_the_current_one() {
    let only = |open: &'static [Window]| move |w: Window| open.contains(&w);
    // The current window stays while it is open, unless the main window is.
    assert_eq!(
        next_root(Window::Mini, only(&[Window::Mini, Window::Ruler])),
        Some(Window::Mini)
    );
    assert_eq!(
        next_root(Window::Ruler, only(&[Window::Mini, Window::Ruler])),
        Some(Window::Ruler)
    );
    assert_eq!(
        next_root(Window::Mini, only(&[Window::Main, Window::Mini])),
        Some(Window::Main)
    );
    // When it closed, the first open window takes over, in Main, Mini, Ruler, Loupe order.
    assert_eq!(
        next_root(Window::Main, only(&[Window::Ruler, Window::Loupe])),
        Some(Window::Ruler)
    );
    assert_eq!(
        next_root(Window::Ruler, only(&[Window::Loupe])),
        Some(Window::Loupe)
    );
    // Nothing open: the app quits.
    assert_eq!(next_root(Window::Main, only(&[])), None);
}

#[test]
fn the_root_hosts_the_window_the_process_starts_with() {
    for (tool, window, title) in [
        (Tool::Pick, Window::Main, "Shade"),
        (Tool::Snap, Window::Main, "Shade"),
        (Tool::PickMini, Window::Mini, "Pick"),
        (Tool::Ruler, Window::Ruler, "Ruler"),
    ] {
        let mut app = ShadeApp::new(Session::new().unwrap(), tool).unwrap();
        assert_eq!(app.root_window(), window, "{tool:?}");
        let options = app.native_options();
        assert_eq!(options.viewport.title.as_deref(), Some(title), "{tool:?}");
        assert_ne!(options.viewport.visible, Some(false), "never a hidden root");
        assert_eq!(options.viewport.fullscreen, Some(false), "{tool:?}");
        // The renderer's transparency is set once from the first window, for all of them.
        assert_eq!(options.viewport.transparent, Some(true), "{tool:?}");
    }
}

#[test]
fn the_mini_root_hands_over_to_the_editor_and_takes_back_when_it_closes() {
    let app = app(Scheme::Dark, Tool::PickMini);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    assert_eq!(
        root(&app),
        (
            Window::Mini,
            Some("Pick".into()),
            Some(mini::SIZE),
            Some(false)
        )
    );

    // Opening the editor makes it the root: it is the window that covers the others.
    open(&app, "pick");
    ui.run().unwrap();
    assert_eq!(
        root(&app),
        (
            Window::Main,
            Some("Shade".into()),
            Some(shade_ui::app::MAIN_SIZE.into()),
            Some(false)
        )
    );
    assert!(app.borrow().is_open(Window::Mini), "the mini picker stays");
    assert!(ui.has(mini::PIN_NAME), "and is still drawn");

    // Closing the editor gives the root back to the mini picker; nothing quits.
    app.borrow_mut().close(Window::Main);
    ui.run().unwrap();
    assert_eq!(
        root(&app),
        (
            Window::Mini,
            Some("Pick".into()),
            Some(mini::SIZE),
            Some(false)
        )
    );
    let builder = app.borrow().root_viewport().cloned().unwrap();
    assert_eq!(builder.resizable, Some(false));
    assert!(!app.borrow().session().quit_requested());
}

#[test]
fn closing_the_mini_root_under_the_editor_keeps_the_editor_as_root() {
    let app = app(Scheme::Dark, Tool::PickMini);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    open(&app, "pick");
    ui.run().unwrap();
    app.borrow_mut().close(Window::Mini);
    ui.run().unwrap();
    assert_eq!(root(&app).0, Window::Main);
    assert!(!app.borrow().is_open(Window::Mini));
    assert!(!app.borrow().session().quit_requested());
}

#[test]
fn the_ruler_takes_the_root_when_the_editor_closes_and_quits_after() {
    let app = app(Scheme::Light, Tool::Pick);
    let mut ui = harness(&app, Scheme::Light, WIDE);
    open(&app, "ruler");
    ui.run().unwrap();
    assert_eq!(root(&app).0, Window::Main, "the editor keeps the root");

    app.borrow_mut().close(Window::Main);
    ui.run().unwrap();
    let (window, title, _, fullscreen) = root(&app);
    assert_eq!((window, title.as_deref()), (Window::Ruler, Some("Ruler")));
    assert_eq!(fullscreen, Some(false));
    let builder = app.borrow().root_viewport().cloned().unwrap();
    assert_eq!(builder.transparent, Some(true), "the ruler is translucent");
    assert!(!app.borrow().session().quit_requested());

    // The ruler was the last window: closing it quits.
    let _ = app.borrow_mut().run("ruler.hide", json!({}));
    ui.run().unwrap();
    assert!(app.borrow().session().quit_requested());
}

#[test]
fn a_ruler_root_hands_over_to_the_editor_and_takes_back_when_it_closes() {
    let app = app(Scheme::Light, Tool::Ruler);
    let mut ui = harness(&app, Scheme::Light, WIDE);
    assert_eq!(root(&app).0, Window::Ruler);
    open(&app, "snap");
    ui.run().unwrap();
    assert_eq!(root(&app).0, Window::Main);
    let builder = app.borrow().root_viewport().cloned().unwrap();
    assert_eq!(
        builder.transparent,
        Some(true),
        "the editor is transparent, for its rounded corners"
    );
    app.borrow_mut().close(Window::Main);
    ui.run().unwrap();
    assert_eq!(root(&app).0, Window::Ruler);
    assert!(app.borrow().is_open(Window::Ruler));
}

#[test]
fn the_loupe_alone_is_a_full_screen_root() {
    let screen = RgbaImage::new(4, 4, vec![200; 64]).unwrap();
    let fx = Fixture::with_screen(screen);
    let session = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    let app: App = Rc::new(RefCell::new(ShadeApp::new(session, Tool::Pick).unwrap()));
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let started = app.borrow_mut().run("pick.loupe.open", json!({}));
    assert!(matches!(started, Run::Started(_)), "{started:?}");
    app.borrow_mut().close(Window::Main);
    ui.run().unwrap();
    assert!(app.borrow().is_open(Window::Loupe));
    let (window, title, _, fullscreen) = root(&app);
    assert_eq!(
        (window, title.as_deref(), fullscreen),
        (Window::Loupe, Some("Pick color"), Some(true))
    );
}
