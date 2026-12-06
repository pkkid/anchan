//! Snap's area selector on a Fixture screen: drawing, moving, resizing and nudging a
//! selection, committing it with Enter or a double-click, cancelling with Esc, the screen mode
//! taking the current monitor only, and a snapshot.

use std::cell::RefCell;
use std::rc::Rc;

use anchan_core::{PixelRect, RgbaImage};
use anchan_engine::{Fixture, Monitor, Platform, Session, Tool};
use anchan_ui::monitor::{self, Found, Probe};
use anchan_ui::select::{self, LABEL};
use anchan_ui::{AnchanApp, Cx, Dispatcher, Run, Window};
use anchan_ui_kit::testing::TestUi;
use anchan_ui_kit::tokens::ADWAITA_BLUE;
use anchan_ui_kit::{Scheme, Tokens, assert_snapshot};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Vec2, pos2};
use serde_json::{Value, json};

use crate::support::{App, WIDE, harness};

/// The snapshot window: a small monitor at scale 1.
const SCREEN: Vec2 = Vec2::new(960.0, 600.0);

/// A desktop-like frozen screen: a gradient wallpaper with a light window and a banner.
fn screen() -> RgbaImage {
    let (w, h) = (SCREEN.x as u32, SCREEN.y as u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            let mut c = [
                (40.0 + 160.0 * (fx + fy) / 2.0) as u8,
                (60.0 + 30.0 * fy) as u8,
                (150.0 - 80.0 * fx) as u8,
            ];
            if (160..800).contains(&x) && (90..470).contains(&y) {
                c = [245, 244, 242];
            }
            if (160..800).contains(&x) && (90..130).contains(&y) {
                c = [53, 132, 228];
            }
            px.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    RgbaImage::new(w, h, px).unwrap()
}

fn rect(x: i32, y: i32, width: u32, height: u32) -> PixelRect {
    PixelRect {
        x,
        y,
        width,
        height,
    }
}

/// The selector alone, filling a window, on a session with an open selection.
struct Alone {
    shared: Rc<RefCell<(Session, Dispatcher)>>,
}

impl Alone {
    fn new(fx: &Fixture, mode: &str) -> Alone {
        let mut session = Session::new().unwrap().with_platform(Platform::fixture(fx));
        session.set_has_window(true);
        session
            .execute("snap.capture", json!({ "mode": mode }))
            .unwrap();
        Alone {
            shared: Rc::new(RefCell::new((session, Dispatcher::new()))),
        }
    }

    /// The harness drawing the selector in a `size` window on monitor `on` (`None` while it is
    /// not known yet).
    fn ui(&self, size: Vec2, on: Option<Found>) -> TestUi<'static> {
        let shared = Rc::clone(&self.shared);
        let tokens = Tokens::adwaita(Scheme::Dark, ADWAITA_BLUE);
        TestUi::new(tokens, size, move |ui| {
            let mut guard = shared.borrow_mut();
            let (session, dispatch) = &mut *guard;
            // Run what the selector queued, as the app's dispatcher does each frame.
            dispatch.pump(session);
            let mut cx = Cx::new(session, dispatch, tokens);
            let rect = ui.ctx().content_rect();
            let area = cx.session().selection().and_then(|s| {
                let image = s.image();
                monitor::area(s.monitors(), image.width(), image.height(), on)
            });
            select::show(ui, rect, &mut cx, area);
        })
        .unwrap()
    }

    /// The rects of every `snap.select.commit` sent.
    fn committed(&self) -> Vec<Value> {
        self.shared
            .borrow()
            .1
            .sent()
            .filter(|(id, _)| *id == "snap.select.commit")
            .map(|(_, p)| p["rect"].clone())
            .collect()
    }

    /// The Snap document's image, once a commit made one.
    fn document(&self) -> Option<RgbaImage> {
        let guard = self.shared.borrow();
        guard
            .0
            .snap()
            .document()
            .map(|d| d.source().image().clone())
    }
}

/// The selector in `area` mode on one [`SCREEN`]-sized monitor.
fn area_selector() -> (Fixture, Alone, TestUi<'static>) {
    let fx = Fixture::with_screen(screen());
    let alone = Alone::new(&fx, "area");
    let ui = alone.ui(SCREEN, None);
    (fx, alone, ui)
}

/// The right one of [`two_monitors`].
fn right() -> Option<Found> {
    Some(Found {
        index: 1,
        force: None,
    })
}

/// Presses `key` `times` times.
fn press(ui: &mut TestUi, modifiers: Modifiers, key: Key, times: usize) {
    for _ in 0..times {
        ui.press_key(modifiers, key).unwrap();
    }
}

/// Presses or releases the primary button at `pos`, then lets the UI settle.
fn button(ui: &mut TestUi, pos: Pos2, pressed: bool) {
    ui.harness().event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    ui.run().unwrap();
}

/// Presses at `from`, moves in two steps to `to` and lets go.
fn drag(ui: &mut TestUi, from: Pos2, to: Pos2) {
    ui.harness().event(Event::PointerMoved(from));
    ui.run().unwrap();
    button(ui, from, true);
    ui.harness()
        .event(Event::PointerMoved(from + (to - from) / 2.0));
    ui.run().unwrap();
    ui.harness().event(Event::PointerMoved(to));
    ui.run().unwrap();
    button(ui, to, false);
}

#[test]
fn a_drag_selects_and_enter_captures_exactly_those_pixels() {
    let (_fx, alone, mut ui) = area_selector();
    assert!(ui.has(LABEL));
    drag(&mut ui, pos2(100.0, 80.0), pos2(300.0, 200.0));
    assert!(ui.has("200 \u{d7} 120"), "the size readout");
    press(&mut ui, Modifiers::NONE, Key::Enter, 1);
    ui.run().unwrap();
    assert_eq!(alone.committed(), [json!(rect(100, 80, 200, 120))]);
    assert_eq!(
        alone.document(),
        screen().crop(rect(100, 80, 200, 120)),
        "the document is the frozen pixels"
    );
    assert!(alone.shared.borrow().0.selection().is_none(), "closed");
}

#[test]
fn arrows_move_the_selection_and_it_stays_on_the_monitor() {
    let (_fx, alone, mut ui) = area_selector();
    drag(&mut ui, pos2(300.0, 200.0), pos2(100.0, 80.0));
    press(&mut ui, Modifiers::NONE, Key::ArrowRight, 3);
    press(&mut ui, Modifiers::SHIFT, Key::ArrowDown, 2);
    press(&mut ui, Modifiers::SHIFT, Key::ArrowLeft, 50);
    press(&mut ui, Modifiers::NONE, Key::Enter, 1);
    assert_eq!(alone.committed(), [json!(rect(0, 100, 200, 120))]);
}

#[test]
fn handles_resize_and_the_inside_moves() {
    let (_fx, alone, mut ui) = area_selector();
    drag(&mut ui, pos2(100.0, 100.0), pos2(300.0, 200.0));
    // The bottom-right handle out by 40 x 20, then the whole thing left by 50.
    drag(&mut ui, pos2(300.0, 200.0), pos2(340.0, 220.0));
    assert!(ui.has("240 \u{d7} 120"));
    drag(&mut ui, pos2(200.0, 150.0), pos2(150.0, 150.0));
    press(&mut ui, Modifiers::NONE, Key::Enter, 1);
    assert_eq!(alone.committed(), [json!(rect(50, 100, 240, 120))]);
}

#[test]
fn a_double_click_inside_captures() {
    let (_fx, alone, mut ui) = area_selector();
    drag(&mut ui, pos2(100.0, 100.0), pos2(300.0, 200.0));
    let inside = pos2(200.0, 150.0);
    ui.harness().event(Event::PointerMoved(inside));
    ui.run().unwrap();
    // Both clicks in one frame: each harness frame advances the clock past the double-click
    // delay.
    let events = &mut ui.harness().input_mut().events;
    for pressed in [true, false, true, false] {
        events.push(Event::PointerButton {
            pos: inside,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    ui.step();
    ui.run().unwrap();
    assert_eq!(alone.committed(), [json!(rect(100, 100, 200, 100))]);
}

#[test]
fn a_click_outside_clears_and_enter_without_a_selection_does_nothing() {
    let (_fx, alone, mut ui) = area_selector();
    drag(&mut ui, pos2(100.0, 100.0), pos2(200.0, 200.0));
    button(&mut ui, pos2(700.0, 500.0), true);
    button(&mut ui, pos2(700.0, 500.0), false);
    assert!(!ui.has("100 \u{d7} 100"), "cleared");
    press(&mut ui, Modifiers::NONE, Key::Enter, 1);
    assert!(alone.committed().is_empty());
    assert!(alone.shared.borrow().0.selection().is_some(), "still open");
}

/// Makes [`screen`] two 480 × 600 monitors side by side at 1x, DP-1 and DP-2.
fn two_monitors(fx: &Fixture) {
    fx.set_monitors(
        ["DP-1", "DP-2"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| Monitor {
                name: name.into(),
                x: 480 * i as i32,
                y: 0,
                width: 480,
                height: 600,
                scale: 1.0,
            })
            .collect(),
    );
}

#[test]
fn on_the_second_monitor_the_selection_is_in_desktop_pixels() {
    let fx = Fixture::with_screen(screen());
    two_monitors(&fx);
    let alone = Alone::new(&fx, "area");
    let mut ui = alone.ui(Vec2::new(480.0, 600.0), right());
    drag(&mut ui, pos2(10.0, 20.0), pos2(110.0, 70.0));
    // Off the monitor's edge: kept on it.
    press(&mut ui, Modifiers::SHIFT, Key::ArrowRight, 100);
    press(&mut ui, Modifiers::NONE, Key::Enter, 1);
    assert_eq!(alone.committed(), [json!(rect(860, 20, 100, 50))]);
}

#[test]
fn screen_mode_captures_the_current_monitor_at_once() {
    let fx = Fixture::with_screen(screen());
    two_monitors(&fx);
    let alone = Alone::new(&fx, "screen");
    // Until the monitor is known nothing is chosen.
    let mut waiting = alone.ui(Vec2::new(480.0, 600.0), None);
    for _ in 0..3 {
        waiting.step();
    }
    assert!(alone.committed().is_empty());
    drop(waiting);
    let mut ui = alone.ui(Vec2::new(480.0, 600.0), right());
    ui.run().unwrap();
    assert_eq!(alone.committed(), [json!(rect(480, 0, 480, 600))]);
    assert_eq!(alone.document(), screen().crop(rect(480, 0, 480, 600)));
}

/// An app on a Fixture with [`screen`] as two monitors, the window system naming DP-2.
fn fixture_app() -> App {
    let fx = Fixture::with_screen(screen());
    two_monitors(&fx);
    let session = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    let mut app = AnchanApp::new(session, Tool::Snap).unwrap();
    app.set_monitor_probe(Probe {
        root: Some("DP-2".into()),
        order: vec!["DP-1".into(), "DP-2".into()],
    });
    Rc::new(RefCell::new(app))
}

#[test]
fn the_app_opens_the_selector_for_an_area_and_esc_cancels_it() {
    let app = fixture_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let started = app
        .borrow_mut()
        .run("snap.capture", json!({ "mode": "area" }));
    assert!(matches!(started, Run::Started(_)), "{started:?}");
    ui.run().unwrap();
    assert!(app.borrow().is_open(Window::Select));
    ui.press_key(Modifiers::NONE, Key::Escape).unwrap();
    ui.run().unwrap();
    assert!(!app.borrow().is_open(Window::Select), "Esc cancels");
    assert!(app.borrow().session().snap().document().is_none());
}

#[test]
fn the_app_takes_a_screen_capture_of_the_named_monitor_only() {
    let app = fixture_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let _ = app
        .borrow_mut()
        .run("snap.capture", json!({ "mode": "screen" }));
    for _ in 0..12 {
        ui.step();
    }
    assert!(!app.borrow().is_open(Window::Select));
    let app = app.borrow();
    let doc = app.session().snap().document().unwrap();
    assert_eq!(
        doc.source().image(),
        &screen().crop(rect(480, 0, 480, 600)).unwrap()
    );
}

#[test]
fn snapshot_with_a_selection() {
    let (_fx, _alone, mut ui) = area_selector();
    drag(&mut ui, pos2(140.0, 70.0), pos2(500.0, 300.0));
    ui.harness().event(Event::PointerMoved(pos2(500.0, 300.0)));
    ui.run().unwrap();
    let image = ui.render().unwrap();
    assert_snapshot!("select-area", &image);
}
