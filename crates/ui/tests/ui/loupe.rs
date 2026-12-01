//! The eyedropper loupe on a Fixture screen: the full flow through the app (open, nudge,
//! commit, cancel, multi-pick), the 1:1 map onto one monitor of several, and snapshots at the
//! center, at a corner (cut off, still on the pointer) and during a multi-pick.

use std::cell::RefCell;
use std::rc::Rc;

use egui::{Event, Key, Modifiers, Pos2, Vec2, pos2};
use serde_json::{Value, json};
use shade_core::{Color, RgbaImage};
use shade_engine::{ClipboardData, Fixture, Monitor, Platform, Session, Tool};
use shade_ui::loupe::{self, LABEL};
use shade_ui::monitor::{self, Found, Probe};
use shade_ui::{Cx, Dispatcher, Run, ShadeApp, Window};
use shade_ui_kit::testing::TestUi;
use shade_ui_kit::tokens::ADWAITA_BLUE;
use shade_ui_kit::{Scheme, Tokens, assert_snapshot};

use crate::support::{App, WIDE, harness, pick_hex};

/// The snapshot window: a small "screen" at scale 1.
const SCREEN: Vec2 = Vec2::new(960.0, 600.0);

/// A desktop-like frozen screen, every pixel distinct enough to tell picks apart: a diagonal
/// gradient wallpaper, a light window with a purple banner, and three colored squares.
fn screen() -> RgbaImage {
    let (w, h) = (SCREEN.x as u32, SCREEN.y as u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            let lerp = |a: f32, b: f32, t: f32| (a + (b - a) * t).round() as u8;
            let mut c = [
                lerp(40.0, 200.0, (fx + fy) / 2.0),
                lerp(60.0, 90.0, fy),
                lerp(150.0, 70.0, fx),
            ];
            let in_rect = |x0, y0, x1, y1| x >= x0 && x < x1 && y >= y0 && y < y1;
            if in_rect(110, 60, 850, 490) {
                c = [245, 244, 242];
            }
            if in_rect(140, 100, 820, 250) {
                c = [
                    lerp(192.0, 60.0, fx),
                    lerp(97.0, 130.0, fx),
                    lerp(203.0, 230.0, fx),
                ];
                // A dark diagonal stroke, like a letter, so the grid shows an edge.
                let d = x as i32 - (y as i32 + 150);
                if (0..6).contains(&d) {
                    c = [30, 30, 34];
                }
            }
            for (i, color) in [[192, 97, 203], [51, 209, 122], [255, 120, 0]]
                .into_iter()
                .enumerate()
            {
                let x0 = 150 + 240 * i as u32;
                if in_rect(x0, 290, x0 + 40, 330) {
                    c = color;
                }
            }
            px.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    RgbaImage::new(w, h, px).unwrap()
}

fn hex_at(x: u32, y: u32) -> String {
    let [r, g, b, _] = screen().pixel(x, y).unwrap().to_rgba8();
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn clip(fx: &Fixture) -> Option<String> {
    match fx.clipboard() {
        Some(ClipboardData::Text(t)) => Some(t),
        _ => None,
    }
}

/// An app on a Fixture with [`screen`], Pick open.
fn fixture_app() -> (Fixture, App) {
    let fx = Fixture::with_screen(screen());
    let session = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    let app = ShadeApp::new(session, Tool::Pick).unwrap();
    (fx, Rc::new(RefCell::new(app)))
}

fn run(app: &App, id: &str, params: Value) -> Value {
    match app.borrow_mut().run(id, params) {
        Run::Done(v) => v,
        other => panic!("{id}: {other:?}"),
    }
}

fn hexes(colors: &Value) -> Vec<String> {
    colors
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["color"]["hex"].as_str().unwrap().to_owned())
        .collect()
}

fn palette(app: &App, name: &str) -> Vec<String> {
    hexes(&run(app, "palette.get", json!({ "name": name }))["colors"])
}

/// Opens the loupe the way the UI does: the command is queued and runs a frame later.
fn open(app: &App, ui: &mut TestUi) {
    let started = app.borrow_mut().run("pick.loupe.open", json!({}));
    assert!(matches!(started, Run::Started(_)), "{started:?}");
    ui.run().unwrap();
    assert!(app.borrow().is_open(Window::Loupe));
    assert!(ui.has(LABEL), "the loupe window is up");
}

fn press(ui: &mut TestUi, modifiers: Modifiers, key: Key, times: usize) {
    for _ in 0..times {
        ui.press_key(modifiers, key).unwrap();
    }
}

#[test]
fn arrows_then_enter_pick_the_nudged_pixel_copy_it_and_record_it() {
    let (fx, app) = fixture_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    open(&app, &mut ui);

    // The target starts at the screen's center; 3 right, 10 + 1 down, 10 left.
    let (cx, cy) = (480, 300);
    press(&mut ui, Modifiers::NONE, Key::ArrowRight, 3);
    press(&mut ui, Modifiers::SHIFT, Key::ArrowDown, 1);
    press(&mut ui, Modifiers::NONE, Key::ArrowDown, 1);
    press(&mut ui, Modifiers::SHIFT, Key::ArrowLeft, 1);
    let (x, y) = (cx + 3 - 10, cy + 11);
    let pill = format!("{}  x {x}  y {y}", hex_at(x, y));
    assert!(ui.has(&pill), "the value pill reads {pill:?}");

    press(&mut ui, Modifiers::NONE, Key::Enter, 1);
    assert!(
        app.borrow()
            .dispatcher()
            .sent()
            .any(|(id, p)| id == "pick.loupe.commit" && *p == json!({ "x": x, "y": y }))
    );
    assert!(!app.borrow().is_open(Window::Loupe), "a pick closes it");
    let want = hex_at(x, y);
    assert_eq!(pick_hex(&app), want);
    assert_eq!(clip(&fx).as_deref(), Some(want.as_str()), "copied as hex");
    assert_eq!(palette(&app, "Picked today"), [want]);
}

/// On the loupe alone in a small window: each check renders, and the magnifier is all that
/// changes.
#[test]
fn zoom_keys_and_the_wheel_change_the_magnifier_not_the_pick() {
    let alone = Alone::new();
    let mut ui = alone.ui_sized(Vec2::new(240.0, 240.0));
    ui.harness().hover_at(pos2(120.0, 120.0));
    ui.run().unwrap();
    let before = ui.render().unwrap();
    press(&mut ui, Modifiers::NONE, Key::Plus, 1);
    let zoomed = ui.render().unwrap();
    assert_ne!(before.data(), zoomed.data(), "+ zooms in");
    press(&mut ui, Modifiers::NONE, Key::Minus, 1);
    assert_eq!(before.data(), ui.render().unwrap().data(), "- zooms back");
    ui.harness().event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, 1.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    ui.run().unwrap();
    assert_ne!(
        before.data(),
        ui.render().unwrap().data(),
        "the wheel zooms"
    );
    assert!(
        alone.session.borrow().0.loupe().is_some(),
        "zooming never picks"
    );
}

#[test]
fn escape_cancels_and_restores_the_previous_color() {
    let (fx, app) = fixture_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    let was = pick_hex(&app);
    open(&app, &mut ui);
    press(&mut ui, Modifiers::NONE, Key::ArrowUp, 4);
    ui.get(LABEL).unwrap().hover();
    ui.run().unwrap();
    press(&mut ui, Modifiers::NONE, Key::Escape, 1);
    ui.run().unwrap();
    assert!(!app.borrow().is_open(Window::Loupe), "Esc closes the loupe");
    assert_eq!(pick_hex(&app), was, "the color is as before");
    assert_eq!(clip(&fx), None, "nothing copied");
    let today = app
        .borrow_mut()
        .run("palette.get", json!({ "name": "Picked today" }));
    assert!(
        !matches!(today, Run::Done(ref v) if !v["colors"].as_array().unwrap().is_empty()),
        "nothing recorded: {today:?}"
    );
}

#[test]
fn ctrl_click_twice_then_enter_adds_two_colors_to_the_active_palette() {
    let (_fx, app) = fixture_app();
    run(&app, "palette.create", json!({ "name": "Brand" }));
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    open(&app, &mut ui);

    ui.get(LABEL).unwrap().click_modifiers(Modifiers::COMMAND);
    ui.run().unwrap();
    // The pointer stays put; nudge up onto the wallpaper, then add again.
    press(&mut ui, Modifiers::SHIFT, Key::ArrowUp, 40);
    // Ctrl only on the click events, already up by the end of the frame: still an add.
    let at = ui.get(LABEL).unwrap().rect().center();
    for pressed in [true, false] {
        ui.harness().event(Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::COMMAND,
        });
    }
    ui.run().unwrap();

    let picks: Vec<Color> = app.borrow().session().loupe().unwrap().picks().to_vec();
    assert_eq!(picks.len(), 2, "both colors collected, loupe still open");
    assert_ne!(picks[0], picks[1]);
    assert!(
        ui.has("Adding to Brand, 2 colors, Enter to save"),
        "the multi-pick bar"
    );

    // With the surface focused egui also reports Enter as a click; it must only finish.
    ui.get(LABEL).unwrap().focus();
    ui.run().unwrap();
    press(&mut ui, Modifiers::NONE, Key::Enter, 1);
    assert!(
        app.borrow()
            .dispatcher()
            .sent()
            .any(|(id, _)| id == "pick.loupe.finish")
    );
    let commits = app
        .borrow()
        .dispatcher()
        .sent()
        .filter(|(id, _)| *id == "pick.loupe.commit")
        .count();
    assert_eq!(commits, 2, "Enter adds no third color");
    assert!(!app.borrow().is_open(Window::Loupe));
    let want: Vec<String> = picks
        .iter()
        .map(|c| {
            let [r, g, b, _] = c.to_rgba8();
            format!("#{r:02X}{g:02X}{b:02X}")
        })
        .collect();
    assert_eq!(palette(&app, "Brand"), want);
}

#[test]
fn a_plain_click_picks_the_pixel_under_the_pointer() {
    let (_fx, app) = fixture_app();
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    open(&app, &mut ui);
    ui.get(LABEL).unwrap().click();
    ui.run().unwrap();
    assert!(!app.borrow().is_open(Window::Loupe));
    let sent: Vec<Value> = app
        .borrow()
        .dispatcher()
        .sent()
        .filter(|(id, _)| *id == "pick.loupe.commit")
        .map(|(_, p)| p.clone())
        .collect();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].get("add").is_none());
    let (x, y) = (
        sent[0]["x"].as_u64().unwrap(),
        sent[0]["y"].as_u64().unwrap(),
    );
    assert_eq!(pick_hex(&app), hex_at(x as u32, y as u32));
}

/// The loupe alone, filling a [`SCREEN`]-sized window, on a session with an open loupe.
struct Alone {
    session: Rc<RefCell<(Session, Dispatcher)>>,
}

impl Alone {
    fn new() -> Alone {
        let fx = Fixture::with_screen(screen());
        let mut session = Session::new()
            .unwrap()
            .with_platform(Platform::fixture(&fx));
        session.set_has_window(true);
        session.execute("pick.loupe.open", json!({})).unwrap();
        Alone {
            session: Rc::new(RefCell::new((session, Dispatcher::new()))),
        }
    }

    fn ui(&self) -> TestUi<'static> {
        self.ui_sized(SCREEN)
    }

    /// The loupe in a window of `size`, smaller than the screen for checks that render often.
    fn ui_sized(&self, size: Vec2) -> TestUi<'static> {
        let shared = Rc::clone(&self.session);
        let tokens = Tokens::adwaita(Scheme::Dark, ADWAITA_BLUE);
        TestUi::new(tokens, size, move |ui| {
            let mut guard = shared.borrow_mut();
            let (session, dispatch) = &mut *guard;
            let mut cx = Cx::new(session, dispatch, tokens);
            // The whole window, as a real viewport's root `Ui` has (the harness adds margins).
            let rect = ui.ctx().content_rect();
            let area = cx.session().loupe().and_then(|l| {
                let image = l.image();
                monitor::area(l.monitors(), image.width(), image.height(), None)
            });
            loupe::show(ui, rect, &mut cx, area);
        })
        .unwrap()
    }
}

#[test]
fn snapshot_at_the_center() {
    let alone = Alone::new();
    let mut ui = alone.ui();
    // Move onto the dark stroke's edge so the grid shows two colors.
    press(&mut ui, Modifiers::SHIFT, Key::ArrowUp, 12);
    press(&mut ui, Modifiers::SHIFT, Key::ArrowLeft, 14);
    let image = ui.render().unwrap();
    assert_snapshot!("loupe-center", &image);
}

#[test]
fn snapshot_at_a_corner_keeps_the_magnifier_on_the_pointer() {
    let alone = Alone::new();
    let mut ui = alone.ui();
    ui.harness().hover_at(pos2(12.0, 14.0));
    ui.run().unwrap();
    assert!(ui.has(&format!("{}  x 12  y 14", hex_at(12, 14))));
    let image = ui.render().unwrap();
    assert_snapshot!("loupe-edge", &image);
}

#[test]
fn snapshot_during_a_multi_pick() {
    let alone = Alone::new();
    {
        let mut guard = alone.session.borrow_mut();
        let s = &mut guard.0;
        s.execute("palette.create", json!({ "name": "Shade Brand" }))
            .unwrap();
        for (x, y) in [(160, 300), (400, 300), (640, 300)] {
            s.execute("pick.loupe.commit", json!({ "x": x, "y": y, "add": true }))
                .unwrap();
        }
    }
    let mut ui = alone.ui();
    ui.harness().hover_at(Pos2::new(170.0, 310.0));
    ui.run().unwrap();
    assert!(ui.has("Adding to Shade Brand, 3 colors, Enter to save"));
    let image = ui.render().unwrap();
    assert_snapshot!("loupe-multi", &image);
}

#[test]
fn pointer_moves_the_target_and_shift_makes_it_precise() {
    let alone = Alone::new();
    let mut ui = alone.ui();
    ui.harness().hover_at(pos2(200.0, 150.0));
    ui.run().unwrap();
    assert!(ui.has(&format!("{}  x 200  y 150", hex_at(200, 150))));
    // With Shift held, 40 points of motion move the target 10 pixels.
    ui.harness()
        .event_modifiers(Event::PointerMoved(pos2(240.0, 150.0)), Modifiers::SHIFT);
    ui.run().unwrap();
    assert!(
        ui.has(&format!("{}  x 210  y 150", hex_at(210, 150))),
        "precision mode moves a quarter as far"
    );
}

/// A 1920 x 600 desktop of two monitors at 2x, 480 x 300 points each; pixel (x, y) is
/// `[x % 256, y % 256, x / 256 * 40, 255]`, so every pixel tells where it is.
fn desktop() -> RgbaImage {
    let (w, h) = (1920u32, 600u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            px.extend_from_slice(&[(x % 256) as u8, (y % 256) as u8, (x / 256 * 40) as u8, 255]);
        }
    }
    RgbaImage::new(w, h, px).unwrap()
}

fn monitors() -> Vec<Monitor> {
    ["DP-1", "DP-2"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| Monitor {
            name: name.into(),
            x: 480 * i as i32,
            y: 0,
            width: 480,
            height: 300,
            scale: 2.0,
        })
        .collect()
}

fn desktop_hex(x: u32, y: u32) -> String {
    let [r, g, b, _] = desktop().pixel(x, y).unwrap().to_rgba8();
    format!("#{r:02X}{g:02X}{b:02X}")
}

#[test]
fn on_the_right_monitor_points_map_one_to_one_onto_its_pixels() {
    let fx = Fixture::with_screen(desktop());
    fx.set_monitors(monitors());
    let mut session = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    session.set_has_window(true);
    session.execute("pick.loupe.open", json!({})).unwrap();
    let shared = Rc::new(RefCell::new((session, Dispatcher::new())));
    let inner = Rc::clone(&shared);
    let tokens = Tokens::adwaita(Scheme::Dark, ADWAITA_BLUE);
    let mut ui = TestUi::new(tokens, Vec2::new(480.0, 300.0), move |ui| {
        let mut guard = inner.borrow_mut();
        let (session, dispatch) = &mut *guard;
        let mut cx = Cx::new(session, dispatch, tokens);
        let rect = ui.ctx().content_rect();
        let right = Some(Found {
            index: 1,
            force: None,
        });
        let area = cx.session().loupe().and_then(|l| {
            let image = l.image();
            monitor::area(l.monitors(), image.width(), image.height(), right)
        });
        loupe::show(ui, rect, &mut cx, area);
    })
    .unwrap();
    // 10 x 5 points into the right monitor: 2 pixels per point, from its left edge at 960.
    ui.harness().hover_at(pos2(10.0, 5.0));
    ui.run().unwrap();
    assert!(
        ui.has(&format!("{}  x 980  y 10", desktop_hex(980, 10))),
        "the right monitor's pixel under the pointer"
    );
    // Nudges stop at the monitor's edge, not at the desktop's.
    press(&mut ui, Modifiers::SHIFT, Key::ArrowLeft, 5);
    assert!(ui.has(&format!("{}  x 960  y 10", desktop_hex(960, 10))));
    press(&mut ui, Modifiers::NONE, Key::Enter, 1);
    assert!(
        shared
            .borrow()
            .1
            .sent()
            .any(|(id, p)| id == "pick.loupe.commit" && *p == json!({ "x": 960, "y": 10 })),
        "a pixel of the frozen desktop"
    );
}

#[test]
fn the_app_shows_the_loupe_on_the_monitor_the_window_system_names() {
    let fx = Fixture::with_screen(desktop());
    fx.set_monitors(monitors());
    let session = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fx));
    let app: App = Rc::new(RefCell::new(ShadeApp::new(session, Tool::Pick).unwrap()));
    app.borrow_mut().set_monitor_probe(Probe {
        root: Some("DP-2".into()),
        order: vec!["DP-1".into(), "DP-2".into()],
    });
    let mut ui = harness(&app, Scheme::Dark, WIDE);
    open(&app, &mut ui);
    // No pointer over it yet: the target starts at the right monitor's center.
    press(&mut ui, Modifiers::NONE, Key::Enter, 1);
    assert!(
        app.borrow()
            .dispatcher()
            .sent()
            .any(|(id, p)| id == "pick.loupe.commit" && *p == json!({ "x": 1440, "y": 300 })),
        "the middle of DP-2"
    );
}
