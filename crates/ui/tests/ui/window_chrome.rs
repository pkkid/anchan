//! The window chrome (issue #183): the main window resizes from every edge and corner through
//! `BeginResize`, never while maximized or full screen, and the mini picker never; both have
//! rounded corners over a transparent window, square when maximized. Viewport commands are
//! read from the harness output, so nothing reaches a real compositor.

use std::cell::RefCell;
use std::rc::Rc;

use anchan_engine::{Session, Tool};
use anchan_ui::mini::{self, MiniState};
use anchan_ui::{Cx, Dispatcher};
use anchan_ui_kit::testing::TestUi;
use anchan_ui_kit::tokens::ADWAITA_BLUE;
use anchan_ui_kit::widgets::ButtonLayout;
use anchan_ui_kit::{Scheme, Tokens, assert_snapshot};
use egui::{
    Color32, Event, Modifiers, PointerButton, Pos2, ResizeDirection, Vec2, ViewportCommand,
    ViewportId, pos2,
};
use tiny_skia::Pixmap;

use crate::support::{NARROW, WIDE, app, harness};

/// A primary press and release at `at`, one frame each, and every viewport command they sent.
fn press(ui: &mut TestUi<'_>, at: Pos2) -> Vec<ViewportCommand> {
    press_with(ui, at, PointerButton::Primary)
}

/// [`press`] with any pointer button.
fn press_with(ui: &mut TestUi<'_>, at: Pos2, which: PointerButton) -> Vec<ViewportCommand> {
    let mut commands = Vec::new();
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: which,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for event in [Event::PointerMoved(at), button(true), button(false)] {
        ui.harness().input_mut().events.push(event);
        ui.step();
        for out in ui.harness().output().viewport_output.values() {
            commands.extend(out.commands.iter().cloned());
        }
    }
    ui.harness().input_mut().events.push(Event::PointerGone);
    ui.step();
    commands
}

fn resizes(commands: &[ViewportCommand]) -> Vec<ResizeDirection> {
    commands
        .iter()
        .filter_map(|c| match c {
            ViewportCommand::BeginResize(dir) => Some(*dir),
            _ => None,
        })
        .collect()
}

/// Every edge and corner of a `size` window, a point inside its resize band, and the
/// direction a press there resizes in.
fn edges(size: Vec2) -> [(Pos2, ResizeDirection); 8] {
    let (w, h) = (size.x, size.y);
    [
        (pos2(w / 2.0, 2.0), ResizeDirection::North),
        (pos2(w / 2.0, h - 2.0), ResizeDirection::South),
        (pos2(2.0, h / 2.0), ResizeDirection::West),
        (pos2(w - 2.0, h / 2.0), ResizeDirection::East),
        (pos2(2.0, 2.0), ResizeDirection::NorthWest),
        (pos2(w - 2.0, 2.0), ResizeDirection::NorthEast),
        (pos2(2.0, h - 2.0), ResizeDirection::SouthWest),
        (pos2(w - 2.0, h - 2.0), ResizeDirection::SouthEast),
    ]
}

/// Marks the harness's window maximized (or not), as the compositor would.
fn set_maximized(ui: &mut TestUi<'_>, on: bool) {
    if let Some(info) = ui
        .harness()
        .input_mut()
        .viewports
        .get_mut(&ViewportId::ROOT)
    {
        info.maximized = Some(on);
    }
    ui.run().unwrap();
}

fn alpha(image: &Pixmap, x: u32, y: u32) -> u8 {
    image.pixel(x, y).map_or(0, |p| p.alpha())
}

#[test]
fn a_press_on_each_edge_or_corner_resizes_the_main_window() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    for (at, dir) in edges(WIDE) {
        let commands = press(&mut ui, at);
        assert_eq!(resizes(&commands), vec![dir], "{at:?}: {commands:?}");
        assert!(
            !commands.contains(&ViewportCommand::StartDrag),
            "{at:?}: {commands:?}"
        );
    }
    // Inside the band, the header still moves the window and the content keeps its clicks.
    let commands = press(&mut ui, pos2(WIDE.x / 2.0, 20.0));
    assert!(resizes(&commands).is_empty(), "{commands:?}");
    let commands = press(&mut ui, pos2(WIDE.x / 2.0, WIDE.y / 2.0));
    assert!(resizes(&commands).is_empty(), "{commands:?}");
}

#[test]
fn only_a_primary_press_resizes() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    for which in [PointerButton::Secondary, PointerButton::Middle] {
        let commands = press_with(&mut ui, pos2(2.0, WIDE.y / 2.0), which);
        assert!(resizes(&commands).is_empty(), "{which:?}: {commands:?}");
    }
}

#[test]
fn the_narrow_overlay_inspector_keeps_the_edges_and_the_corner() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, NARROW);
    ui.click("Inspector").unwrap();
    assert!(ui.has("Color value"), "the overlay inspector is open");
    for (at, dir) in edges(NARROW) {
        let commands = press(&mut ui, at);
        assert_eq!(resizes(&commands), vec![dir], "{at:?}: {commands:?}");
    }
    assert!(ui.has("Color value"), "the presses left the inspector open");
    let image = ui.render_over(Color32::TRANSPARENT).unwrap();
    let (w, h) = (image.width() - 1, image.height() - 1);
    assert_eq!(
        alpha(&image, w, h),
        0,
        "the bottom-right corner stays clear"
    );
}

#[test]
fn the_window_buttons_stay_out_of_the_resize_band() {
    let app = app(Scheme::Dark, Tool::Pick);
    let ui = harness(&app, Scheme::Dark, WIDE);
    let close = ui.get("Close").unwrap().rect();
    let band = anchan_ui_kit::widgets::window::RESIZE_BAND;
    assert!(
        close.max.x <= WIDE.x - band && close.min.y >= band,
        "{close:?}"
    );
}

#[test]
fn a_maximized_or_full_screen_main_window_has_no_resize_edges() {
    let app = app(Scheme::Dark, Tool::Snap);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    set_maximized(&mut ui, true);
    for (at, _) in edges(WIDE) {
        let commands = press(&mut ui, at);
        assert!(resizes(&commands).is_empty(), "{at:?}: {commands:?}");
    }
    set_maximized(&mut ui, false);
    if let Some(info) = ui
        .harness()
        .input_mut()
        .viewports
        .get_mut(&ViewportId::ROOT)
    {
        info.fullscreen = Some(true);
    }
    ui.run().unwrap();
    let commands = press(&mut ui, pos2(2.0, 2.0));
    assert!(resizes(&commands).is_empty(), "{commands:?}");
}

/// The mini picker alone at its own size, styled `scheme`.
fn mini_ui(scheme: Scheme) -> TestUi<'static> {
    let mut session = Session::new().unwrap();
    session.set_has_window(true);
    let shared = Rc::new(RefCell::new((
        session,
        Dispatcher::new(),
        MiniState::default(),
    )));
    let tokens = Tokens::adwaita(scheme, ADWAITA_BLUE);
    TestUi::new(tokens, mini::SIZE, move |ui| {
        let mut guard = shared.borrow_mut();
        let (session, dispatch, state) = &mut *guard;
        let mut cx = Cx::new(session, dispatch, tokens);
        let rect = ui.ctx().content_rect();
        let _ = mini::show(ui, rect, &mut cx, state, &ButtonLayout::gnome_default());
    })
    .unwrap()
}

#[test]
fn the_mini_picker_has_no_resize_edges() {
    let mut ui = mini_ui(Scheme::Dark);
    for (at, _) in edges(mini::SIZE) {
        let commands = press(&mut ui, at);
        assert!(resizes(&commands).is_empty(), "{at:?}: {commands:?}");
    }
}

#[test]
fn the_main_window_has_rounded_corners_in_dark_and_light() {
    for scheme in [Scheme::Dark, Scheme::Light] {
        let app = app(scheme, Tool::Pick);
        let mut ui = harness(&app, scheme, WIDE);
        let image = ui.render_over(Color32::TRANSPARENT).unwrap();
        let (w, h) = (image.width() - 1, image.height() - 1);
        for (x, y) in [(0, 0), (w, 0), (0, h), (w, h)] {
            assert_eq!(alpha(&image, x, y), 0, "corner {x},{y} is transparent");
        }
        assert_eq!(alpha(&image, w / 2, 0), 255, "the top edge is painted");
        assert_eq!(alpha(&image, 0, h / 2), 255, "the left edge is painted");
        assert_snapshot!(&format!("window-main-{}", scheme.name()), &image);
    }
}

#[test]
fn a_maximized_main_window_has_square_corners() {
    let app = app(Scheme::Dark, Tool::Pick);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    set_maximized(&mut ui, true);
    let image = ui.render_over(Color32::TRANSPARENT).unwrap();
    let (w, h) = (image.width() - 1, image.height() - 1);
    for (x, y) in [(0, 0), (w, 0), (0, h), (w, h)] {
        assert_eq!(alpha(&image, x, y), 255, "corner {x},{y} is painted");
    }
    assert_snapshot!("window-main-maximized", &image);
}

#[test]
fn the_mini_picker_has_rounded_corners_in_dark_and_light() {
    for scheme in [Scheme::Dark, Scheme::Light] {
        let mut ui = mini_ui(scheme);
        let image = ui.render_over(Color32::TRANSPARENT).unwrap();
        let (w, h) = (image.width() - 1, image.height() - 1);
        for (x, y) in [(0, 0), (w, 0), (0, h), (w, h)] {
            assert_eq!(alpha(&image, x, y), 0, "corner {x},{y} is transparent");
        }
        assert_eq!(alpha(&image, w / 2, h / 2), 255);
        assert_snapshot!(&format!("window-mini-{}", scheme.name()), &image);
    }
}

#[test]
fn snap_edges_resize_the_main_window() {
    let app = app(Scheme::Dark, Tool::Snap);
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    for (at, dir) in edges(WIDE) {
        let commands = press(&mut ui, at);
        assert_eq!(resizes(&commands), vec![dir], "start {at:?}: {commands:?}");
    }
    let png = crate::snap_support::TempPng::filled(
        "edges.png",
        64,
        48,
        anchan_core::Color::from_rgba8(200, 40, 40, 255),
    );
    crate::snap_support::run(&app, "snap.open", serde_json::json!({ "path": png.path() }));
    ui.run().unwrap();
    for (at, dir) in edges(WIDE) {
        let commands = press(&mut ui, at);
        assert_eq!(resizes(&commands), vec![dir], "editor {at:?}: {commands:?}");
    }
}
