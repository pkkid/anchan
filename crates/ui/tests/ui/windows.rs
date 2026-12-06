//! Which window the root viewport hosts (issue #182). On Wayland a window cannot be hidden, so
//! the root is always a real Anchan window: the one the process starts with, the main window
//! whenever it is open, and another open window when the one it hosts closes.

use std::cell::RefCell;
use std::rc::Rc;

use anchan_core::RgbaImage;
use anchan_engine::{Fixture, Mode, Platform, Session, Tool};
use anchan_ui::app::next_root;
use anchan_ui::snap::mini as snap_mini;
use anchan_ui::{AnchanApp, Run, Window, mini, mode};
use anchan_ui_kit::Scheme;
use egui::Vec2;
use serde_json::json;

use crate::support::{App, WIDE, app, harness, mini_app, sent};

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
fn next_root_prefers_the_window_on_top_then_keeps_the_current_one() {
    let only = |open: &'static [Window]| move |w: Window| open.contains(&w);
    // A full-screen capture window covers everything, so it hosts the root while open: a
    // covered root gets no frames on Wayland and freezes every window.
    assert_eq!(
        next_root(Window::Main, only(&[Window::Main, Window::Loupe])),
        Some(Window::Loupe)
    );
    assert_eq!(
        next_root(
            Window::Main,
            only(&[Window::Main, Window::Ruler, Window::Select])
        ),
        Some(Window::Select)
    );
    // Then the main window, which covers the ruler.
    assert_eq!(
        next_root(Window::Ruler, only(&[Window::Main, Window::Ruler])),
        Some(Window::Main)
    );
    // Otherwise the current window stays while it is open.
    assert_eq!(
        next_root(Window::Ruler, only(&[Window::Ruler])),
        Some(Window::Ruler)
    );
    // When it closed, the first open window takes over.
    assert_eq!(
        next_root(Window::Ruler, only(&[Window::Main])),
        Some(Window::Main)
    );
    // Nothing open: the app quits.
    assert_eq!(next_root(Window::Main, only(&[])), None);
}

#[test]
fn the_root_hosts_the_window_the_process_starts_with() {
    for (tool, mini, window, title) in [
        (Tool::Pick, false, Window::Main, "Anchan"),
        (Tool::Snap, false, Window::Main, "Anchan"),
        (Tool::Pick, true, Window::Main, "Pick"),
        (Tool::Snap, true, Window::Main, "Snap"),
        (Tool::Ruler, false, Window::Ruler, "Ruler"),
    ] {
        let mut session = Session::new().unwrap();
        if mini {
            session
                .execute("app.mode", json!({ "tool": tool, "mode": "mini" }))
                .unwrap();
        }
        let mut app = AnchanApp::new(session, tool).unwrap();
        assert_eq!(app.root_window(), window, "{tool:?}");
        let options = app.native_options();
        assert_eq!(options.viewport.title.as_deref(), Some(title), "{tool:?}");
        assert_ne!(options.viewport.visible, Some(false), "never a hidden root");
        assert_eq!(options.viewport.fullscreen, Some(false), "{tool:?}");
        // The renderer's transparency is set once from the first window, for all of them.
        assert_eq!(options.viewport.transparent, Some(true), "{tool:?}");
    }
}

/// The root viewport's min and max sizes after the last frame.
fn min_max(app: &App) -> (Option<Vec2>, Option<Vec2>) {
    let app = app.borrow();
    let builder = app.root_viewport().unwrap();
    (builder.min_inner_size, builder.max_inner_size)
}

#[test]
fn the_first_frame_draws_with_egui_s_default_style() {
    // A real run starts from egui's style, not Anchan's: the root `Ui` of the first frame was
    // made before the app applied its tokens, and Snap's mini window resolves a named text
    // style that only Anchan's style has.
    let app = mini_app(Scheme::Light, Tool::Snap);
    let shared = Rc::clone(&app);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(WIDE)
        .build_ui(move |ui| shared.borrow_mut().frame(ui));
    harness.run();
    assert_eq!(app.borrow().main_mode(), Some(Mode::Mini));
}

#[test]
fn a_mode_swap_reshapes_the_main_window_in_place() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let full = (
        Window::Main,
        Some("Anchan".into()),
        Some(anchan_ui::app::MAIN_SIZE.into()),
        Some(false),
    );
    assert_eq!(root(&app), full);

    // The header button runs `app.mode`, and the same window becomes the mini picker.
    ui.click(mode::TO_MINI).unwrap();
    ui.run().unwrap();
    assert!(sent(&app, "app.mode", Some(json!({ "tool": "pick" }))));
    assert_eq!(app.borrow().main_mode(), Some(Mode::Mini));
    assert_eq!(
        root(&app),
        (
            Window::Main,
            Some("Pick".into()),
            Some(mini::SIZE),
            Some(false)
        )
    );
    let builder = app.borrow().root_viewport().cloned().unwrap();
    assert_eq!(builder.resizable, Some(false), "a mini window has one size");
    assert!(ui.has(mini::MENU_NAME), "the mini picker is drawn");
    assert!(!ui.has("Snap"), "with no tool switcher");

    // Each tool keeps its own size: Snap opens full in the same window.
    open(&app, "snap");
    ui.run().unwrap();
    assert_eq!(root(&app), full);
    ui.click(mode::TO_MINI).unwrap();
    ui.run().unwrap();
    assert_eq!(
        root(&app),
        (
            Window::Main,
            Some("Snap".into()),
            Some(snap_mini::SIZE),
            Some(false)
        )
    );
    assert!(
        ui.has(snap_mini::EMPTY),
        "Snap's mini window, with no screenshot"
    );
    assert_eq!(
        min_max(&app),
        (Some(snap_mini::SIZE), Some(snap_mini::SIZE)),
        "one size"
    );

    // Back to full, from the expand button. The max is set again, above the min: winit on
    // Wayland would otherwise keep the mini size as the max, below the full window's min,
    // and the compositor closes a window asking for that.
    ui.click(mode::TO_FULL).unwrap();
    ui.run().unwrap();
    assert_eq!(root(&app), full);
    let (min, max) = min_max(&app);
    let (min, max) = (min.unwrap(), max.unwrap());
    assert_eq!(max, Vec2::from(anchan_ui::app::MAIN_MAX_SIZE));
    assert!(min.x <= max.x && min.y <= max.y, "{min:?} {max:?}");
    assert!(
        min.y > snap_mini::SIZE.y,
        "the case that broke: the full min is taller than Snap's mini window"
    );
    assert_eq!(app.borrow().session().mode(Tool::Pick), Mode::Mini);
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
    let app: App = Rc::new(RefCell::new(AnchanApp::new(session, Tool::Pick).unwrap()));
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
