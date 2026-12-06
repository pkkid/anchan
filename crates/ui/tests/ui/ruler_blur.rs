//! The ruler's background blur through the app (issue #184): the root window asks for it
//! over the ruler's shape while it hosts the ruler, drops it when the root moves to the main
//! window, asks again when the root comes back, holds it off while the ruler moves, and the
//! switch notes when the blur cannot show. The fixture platform records each request; nothing reaches a compositor.

use std::cell::RefCell;
use std::rc::Rc;

use anchan_engine::raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use anchan_engine::{Fixture, Platform, Session, Tool};
use anchan_ui::ruler::blur;
use anchan_ui::{AnchanApp, Run, Window};
use anchan_ui_kit::Scheme;
use anchan_ui_kit::testing::TestUi;
use serde_json::json;

use crate::support::{App, harness};

/// The root window. The fixture never reads its handles.
struct Root;

impl HasWindowHandle for Root {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

impl HasDisplayHandle for Root {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

/// An app on `fx` that starts with the ruler, with `ruler.blur` on, in the harness.
fn ruler_app(fx: &Fixture) -> (App, TestUi<'static>) {
    let session = Session::new().unwrap().with_platform(Platform::fixture(fx));
    let mut app = AnchanApp::new(session, Tool::Ruler).unwrap();
    let on = app.run("ruler.blur.set", json!({ "on": true }));
    assert!(matches!(on, Run::Done(_)), "{on:?}");
    let app = Rc::new(RefCell::new(app));
    let ui = harness(&app, Scheme::Light, egui::Vec2::new(600.0, 40.0));
    (app, ui)
}

/// One frame of the harness, then the blur sync eframe's `ui` runs after it.
fn frame(app: &App, ui: &mut TestUi<'_>) {
    ui.run().unwrap();
    let ctx = ui.harness().ctx.clone();
    app.borrow_mut().sync_blur(&ctx, &Root);
}

fn note(app: &App) -> Option<&'static str> {
    blur::note(app.borrow().session())
}

#[test]
fn the_root_blurs_the_ruler_and_drops_it_for_the_main_window() {
    let fx = Fixture::new();
    fx.set_blur_supported(true);
    let (app, mut ui) = ruler_app(&fx);
    frame(&app, &mut ui);
    let requests = fx.blur_requests();
    assert_eq!(requests.len(), 1);
    let region = requests[0].clone().unwrap();
    assert!(
        region.iter().any(|r| r.x == 0 && r.width == 600),
        "{region:?}"
    );
    assert!(region.iter().all(|r| r.y >= 0 && r.y + r.height <= 40));
    assert_eq!(note(&app), None);
    frame(&app, &mut ui);
    assert_eq!(fx.blur_requests().len(), 1, "no repeat");

    // The editor opens: the root hosts it, the ruler moves to a child viewport.
    let opened = app.borrow_mut().run("app.open", json!({ "tool": "pick" }));
    assert!(matches!(opened, Run::Done(_)));
    frame(&app, &mut ui);
    assert_eq!(app.borrow().root_window(), Window::Main);
    assert_eq!(fx.blur_requests().last().cloned(), Some(None), "dropped");
    assert_eq!(note(&app), Some(blur::ALONE));

    // The editor closes: the root takes the ruler back, and blurs it again.
    app.borrow_mut().close(Window::Main);
    frame(&app, &mut ui);
    frame(&app, &mut ui);
    assert_eq!(app.borrow().root_window(), Window::Ruler);
    assert!(fx.blur_requests().last().cloned().unwrap().is_some());
    assert_eq!(note(&app), None);
    assert!(app.borrow().dispatcher().toasts().current().is_none());
}

#[test]
fn turning_the_setting_off_drops_the_blur() {
    let fx = Fixture::new();
    fx.set_blur_supported(true);
    let (app, mut ui) = ruler_app(&fx);
    frame(&app, &mut ui);
    let off = app
        .borrow_mut()
        .run("ruler.blur.set", json!({ "on": false }));
    assert!(matches!(off, Run::Done(_)));
    frame(&app, &mut ui);
    assert_eq!(fx.blur_requests().last().cloned(), Some(None));
    assert_eq!(note(&app), None);
}

#[test]
fn a_desktop_without_blur_is_asked_once_and_says_so() {
    let fx = Fixture::new();
    let (app, mut ui) = ruler_app(&fx);
    for _ in 0..3 {
        frame(&app, &mut ui);
    }
    assert_eq!(fx.blur_requests().len(), 1, "asked once");
    assert_eq!(note(&app), Some(blur::UNAVAILABLE));
    assert!(
        app.borrow().dispatcher().toasts().current().is_none(),
        "no toast"
    );
}

#[test]
fn an_app_without_the_ruler_asks_nothing() {
    let fx = Fixture::new();
    fx.set_blur_supported(true);
    let session = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    let app = Rc::new(RefCell::new(AnchanApp::new(session, Tool::Pick).unwrap()));
    let mut ui = harness(&app, Scheme::Light, crate::support::WIDE);
    frame(&app, &mut ui);
    assert!(fx.blur_requests().is_empty());
}

#[test]
fn the_blur_is_held_off_while_the_ruler_moves() {
    let fx = Fixture::new();
    fx.set_blur_supported(true);
    let (app, mut ui) = ruler_app(&fx);
    frame(&app, &mut ui);
    assert!(fx.blur_requests().last().cloned().unwrap().is_some());

    // A drag on the body hands the window to the compositor to move.
    let at = ui
        .get(anchan_ui::ruler::BODY_LABEL)
        .unwrap()
        .rect()
        .center();
    let press = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    for event in [
        egui::Event::PointerMoved(at),
        press(true),
        egui::Event::PointerMoved(at + egui::Vec2::new(20.0, 0.0)),
    ] {
        ui.harness().input_mut().events.push(event);
        ui.step();
    }
    let ctx = ui.harness().ctx.clone();
    assert!(anchan_ui::ruler::moving(&ctx));
    app.borrow_mut().sync_blur(&ctx, &Root);
    assert_eq!(fx.blur_requests().last().cloned(), Some(None), "held off");
    assert_eq!(note(&app), None, "no note: the ruler still shows here");

    // The compositor lets go: the blur comes back where the ruler landed.
    ui.harness().input_mut().events.push(press(false));
    ui.step();
    ui.step();
    assert!(!anchan_ui::ruler::moving(&ctx));
    app.borrow_mut().sync_blur(&ctx, &Root);
    assert!(fx.blur_requests().last().cloned().unwrap().is_some());
}
