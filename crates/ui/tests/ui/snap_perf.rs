//! How long a Snap drag takes per frame through the real UI path, headless: the canvas, the
//! commands, the stage's preview render and texture upload, and the overlay, on a 2560 x 1440
//! capture in a 1920 x 1080 window. Prints the numbers (`cargo test -p anchan-ui --release
//! --test ui snap_perf -- --nocapture`); a release build also checks the 16 ms budget.

use std::time::{Duration, Instant};

use anchan_core::RgbaImage;
use anchan_engine::Tool;
use anchan_ui::snap::stage::IMAGE_LABEL;
use anchan_ui_kit::Scheme;
use anchan_ui_kit::testing::TestUi;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Vec2};
use serde_json::json;

use crate::snap_support::{TempPng, annotations, run};
use crate::support::{App, app, harness};

const W: u32 = 2560;
const H: u32 = 1440;

/// A PNG of a textured 2560 x 1440 screen.
fn big_png() -> TempPng {
    let mut px = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        for x in 0..W {
            px.extend_from_slice(&[(x % 251) as u8, (y % 241) as u8, ((x ^ y) % 256) as u8, 255]);
        }
    }
    TempPng::new("perf.png", &RgbaImage::new(W, H, px).unwrap())
}

/// The app with the big capture open, framed and annotated, in a 1920 x 1080 window.
fn editor(png: &TempPng) -> (App, TestUi<'static>) {
    let app = app(Scheme::Dark, Tool::Snap);
    let path = png.path();
    for (id, params) in [
        ("snap.open", json!({ "path": path })),
        (
            "snap.frame.background.set",
            json!({ "kind": "solid", "color": {"r": 0.2, "g": 0.5, "b": 0.9, "a": 1.0} }),
        ),
        ("snap.frame.padding.set", json!({ "percent": 6 })),
        ("snap.frame.shadow.set", json!({ "size": 30 })),
        (
            "snap.annot.add",
            json!({"kind": "arrow", "geometry": {"start": {"x": 1200, "y": 300}, "end": {"x": 1800, "y": 700}}}),
        ),
        (
            "snap.annot.add",
            json!({"kind": "oval", "geometry": {"rect": {"x": 1500, "y": 900, "width": 400, "height": 250}}}),
        ),
        (
            "snap.annot.add",
            json!({"kind": "text", "geometry": {"origin": {"x": 400, "y": 600}}, "text": "Look here"}),
        ),
        (
            "snap.annot.add",
            json!({"kind": "hide", "geometry": {"rect": {"x": 2000, "y": 1000, "width": 300, "height": 200}}, "style": {"mode": "blur"}}),
        ),
    ] {
        run(&app, id, params);
    }
    let ui = harness(&app, Scheme::Dark, Vec2::new(1920.0, 1080.0));
    (app, ui)
}

/// The screen point over document pixel `(x, y)`, through the preview's transform (the
/// frame's padding moves the screenshot) and its size on screen.
fn at(ui: &TestUi<'_>, app: &App, x: f32, y: f32) -> Pos2 {
    let rect = ui.get(IMAGE_LABEL).unwrap().rect();
    let app = app.borrow();
    let shown = app.session().snap_preview().unwrap();
    let [a, _, _, d, e, f] = shown.transform();
    let k = rect.width() / shown.width() as f32;
    rect.min + Vec2::new((a as f32 * x + e as f32) * k, (d as f32 * y + f as f32) * k)
}

/// Times each frame of a drag of `moves` steps from document pixel `from`, one pointer event
/// per frame, as a mouse gives them.
fn drag_frames(ui: &mut TestUi<'_>, app: &App, from: (f32, f32), moves: usize) -> Vec<Duration> {
    let a = at(ui, app, from.0, from.1);
    let button = |pos: Pos2, pressed: bool| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    ui.harness().input_mut().events.push(Event::PointerMoved(a));
    ui.step();
    ui.harness().input_mut().events.push(button(a, true));
    ui.step();
    let mut times = Vec::with_capacity(moves);
    let mut pos = a;
    for i in 0..moves {
        pos = a + Vec2::new(i as f32 * 2.0 + 2.0, i as f32 + 1.0);
        ui.harness()
            .input_mut()
            .events
            .push(Event::PointerMoved(pos));
        let t = Instant::now();
        ui.step();
        times.push(t.elapsed());
    }
    ui.harness().input_mut().events.push(button(pos, false));
    ui.step();
    ui.run().unwrap();
    times
}

fn median(mut times: Vec<Duration>) -> Duration {
    times.sort();
    times[times.len() / 2]
}

#[test]
fn snap_perf_drag_frames_through_the_ui() {
    let png = big_png();
    let (app, mut ui) = editor(&png);
    let n = if cfg!(debug_assertions) { 10 } else { 40 };
    let profile = if cfg!(debug_assertions) {
        "dev"
    } else {
        "release"
    };

    // Drawing a rectangle: the shape being drawn.
    ui.press_key(Modifiers::NONE, Key::R).unwrap();
    let draw = median(drag_frames(&mut ui, &app, (200.0, 200.0), n));
    println!("snap drag frame, 2560x1440 in 1920x1080, drawing a rect ({profile}): {draw:?}");

    // Moving it with the select tool: an edit per frame.
    ui.press_key(Modifiers::NONE, Key::V).unwrap();
    let r = annotations(&app).last().unwrap()["shape"]["rect"].clone();
    let (x, y) = (
        r["x"].as_f64().unwrap() as f32 + 2.0,
        r["y"].as_f64().unwrap() as f32 + 2.0,
    );
    let moving = median(drag_frames(&mut ui, &app, (x, y), n));
    println!("snap drag frame, 2560x1440 in 1920x1080, moving a rect ({profile}): {moving:?}");

    if !cfg!(debug_assertions) {
        for (what, t) in [("drawing", draw), ("moving", moving)] {
            assert!(
                t < Duration::from_millis(16),
                "{what}: {t:?} is over a 60 Hz frame"
            );
        }
    }
}
