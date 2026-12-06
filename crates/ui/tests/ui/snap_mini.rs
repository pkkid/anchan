//! Snap's mini window: the preview and its buttons, the empty state, the close dialog and the
//! way back to the full editor, on a Fixture session.

use anchan_engine::{ClipboardData, Fixture, Mode, Platform, Session, Tool};
use anchan_ui::AnchanApp;
use anchan_ui::snap::close::HEADING;
use anchan_ui::snap::mini::{EMPTY, NEW, NEW_SHORT, PREVIEW_LABEL, SIZE};
use anchan_ui_kit::testing::TestUi;
use anchan_ui_kit::{Scheme, assert_snapshot};
use egui::{Event, PointerButton};
use serde_json::json;

use crate::snap_support::{TempPng, run};
use crate::support::{App, button, frames, harness, sent, toast_title};

/// A Snap app in its mini window on a Fixture, with `shot.png` open when `open`, in a
/// harness the mini window's size.
fn mini(open: bool) -> (Fixture, App, TestUi<'static>, TempPng) {
    let png = TempPng::gradient("shot.png", 320, 200);
    let fx = Fixture::new();
    let mut session = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    session
        .execute("app.mode", json!({ "tool": "snap", "mode": "mini" }))
        .unwrap();
    let app: App = std::rc::Rc::new(std::cell::RefCell::new(
        AnchanApp::new(session, Tool::Snap).unwrap(),
    ));
    run(
        &app,
        "settings.set",
        json!({ "key": "general.style", "value": "dark" }),
    );
    if open {
        run(&app, "snap.open", json!({ "path": png.path() }));
        run(
            &app,
            "snap.annot.add",
            json!({ "kind": "rect", "geometry": { "rect": { "x": 20, "y": 20, "width": 120, "height": 80 } } }),
        );
    }
    let mut ui = harness(&app, Scheme::Dark, SIZE);
    ui.run().unwrap();
    (fx, app, ui, png)
}

#[test]
fn the_mini_window_shows_the_screenshot_as_it_exports() {
    let (_fx, _app, mut ui, _png) = mini(true);
    assert!(ui.has(PREVIEW_LABEL));
    for label in ["Copy", "Save", NEW_SHORT] {
        assert!(ui.has(label), "{label}");
    }
    assert!(!ui.has("Ruler"), "no tool switcher");
    assert_snapshot!("snap-mini", &ui.render().unwrap());
}

#[test]
fn copy_and_save_run_their_commands() {
    for (label, id, toast) in [
        ("Copy", "snap.copy", "Copied"),
        ("Save", "snap.save", "Saved shot.png"),
    ] {
        let (fx, app, mut ui, _png) = mini(true);
        ui.click(label).unwrap();
        ui.run().unwrap();
        assert!(sent(&app, id, Some(json!({}))), "{label}");
        assert_eq!(toast_title(&app).as_deref(), Some(toast), "{label}");
        if label == "Copy" {
            assert!(matches!(fx.clipboard(), Some(ClipboardData::Image(_))));
        }
    }
}

#[test]
fn closing_unsaved_work_asks_first() {
    let (_fx, app, mut ui, _png) = mini(true);
    ui.click("Close").unwrap();
    ui.run().unwrap();
    assert!(ui.has(HEADING), "the close dialog fits the mini window");
    assert!(app.borrow().main_tool().is_some(), "still open");
}

#[test]
fn a_double_click_on_the_preview_opens_the_full_editor() {
    let (_fx, app, mut ui, _png) = mini(true);
    let at = ui.get(PREVIEW_LABEL).unwrap().rect().center();
    frames(&mut ui, vec![Event::PointerMoved(at)]);
    // Both clicks in one frame: each harness frame advances the clock past the double-click
    // delay.
    let events = &mut ui.harness().input_mut().events;
    for pressed in [true, false, true, false] {
        events.push(button(at, PointerButton::Primary, pressed));
    }
    ui.step();
    ui.run().unwrap();
    assert!(sent(
        &app,
        "app.mode",
        Some(json!({ "tool": "snap", "mode": "full" }))
    ));
    assert_eq!(app.borrow().main_mode(), Some(Mode::Full));
}

#[test]
fn with_no_screenshot_it_offers_a_capture_and_open() {
    let (_fx, app, mut ui, _png) = mini(false);
    assert!(ui.has(EMPTY));
    assert!(!ui.has("Copy"));
    ui.click("Open").unwrap();
    ui.run().unwrap();
    assert!(sent(&app, "app.choose_file", None));
    ui.click(NEW).unwrap();
    for _ in 0..4 {
        ui.step();
    }
    assert!(sent(&app, "snap.capture", None), "an area capture");
}
