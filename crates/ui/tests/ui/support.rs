//! Shared helpers: an `AnchanApp` on a Fixture session, driven frame by frame in the headless
//! harness. Nothing here opens a window or touches the desktop.

use std::cell::RefCell;
use std::rc::Rc;

use anchan_engine::{Session, Tool};
use anchan_ui::{AnchanApp, Run};
use anchan_ui_kit::testing::TestUi;
use anchan_ui_kit::tokens::ADWAITA_BLUE;
use anchan_ui_kit::{Scheme, Tokens};
use egui::{Event, Modifiers, PointerButton, Pos2, Vec2, ViewportCommand};
use serde_json::{Value, json};

/// The app, shared between the harness closure and the test.
pub type App = Rc<RefCell<AnchanApp>>;

/// A wide window, above the narrow breakpoint.
pub const WIDE: Vec2 = Vec2::new(1100.0, 720.0);
/// A narrow window, under the 900 px breakpoint.
pub const NARROW: Vec2 = Vec2::new(760.0, 600.0);

/// An app on a Fixture session (no screen), styled `scheme` through the `general.style`
/// setting, with `tool` open.
pub fn app(scheme: Scheme, tool: Tool) -> App {
    styled(Session::new().unwrap(), scheme, tool)
}

/// As [`app`], with `tool` in its mini window (`app.mode`).
pub fn mini_app(scheme: Scheme, tool: Tool) -> App {
    let mut session = Session::new().unwrap();
    session
        .execute("app.mode", json!({ "tool": tool, "mode": "mini" }))
        .unwrap();
    styled(session, scheme, tool)
}

/// An app over `session` with `tool` open, styled `scheme`.
fn styled(session: Session, scheme: Scheme, tool: Tool) -> App {
    let mut app = AnchanApp::new(session, tool).unwrap();
    let set = app.run(
        "settings.set",
        json!({ "key": "general.style", "value": scheme.name() }),
    );
    assert!(matches!(set, Run::Done(_)), "{set:?}");
    Rc::new(RefCell::new(app))
}

/// The harness running `app` in a `size` window, settled.
pub fn harness(app: &App, scheme: Scheme, size: Vec2) -> TestUi<'static> {
    let shared = Rc::clone(app);
    TestUi::new(Tokens::adwaita(scheme, ADWAITA_BLUE), size, move |ui| {
        shared.borrow_mut().frame(ui);
    })
    .unwrap()
}

/// Whether the app sent `id` (with `params`, when given) through the dispatcher.
pub fn sent(app: &App, id: &str, params: Option<Value>) -> bool {
    app.borrow()
        .dispatcher()
        .sent()
        .any(|(i, p)| i == id && params.as_ref().is_none_or(|want| want == p))
}

/// The Pick color's hex.
pub fn pick_hex(app: &App) -> String {
    let get = app.borrow_mut().run("pick.get", json!({}));
    match get {
        Run::Done(v) => v["hex"].as_str().unwrap_or_default().to_string(),
        other => panic!("pick.get: {other:?}"),
    }
}

/// Runs `id` the way the UI does and returns its result; the test fails if it did not succeed.
pub fn run(app: &App, id: &str, params: Value) -> Value {
    match app.borrow_mut().run(id, params) {
        Run::Done(v) => v,
        other => panic!("{id}: {other:?}"),
    }
}

/// Steps a few frames, then until the UI settles.
pub fn settle(ui: &mut TestUi<'_>) {
    for _ in 0..4 {
        ui.step();
    }
    ui.run().unwrap();
}

/// A ruler-only app (the main window closed) in the harness.
pub fn ruler_app() -> (App, TestUi<'static>) {
    let app = app(Scheme::Light, Tool::Ruler);
    let ui = harness(&app, Scheme::Light, WIDE);
    (app, ui)
}

/// The center of the widget labelled `label`.
pub fn center(ui: &TestUi<'_>, label: &str) -> Pos2 {
    ui.get(label).unwrap().rect().center()
}

/// A press or release of `button` at `pos`, with no modifiers.
pub fn button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// Steps one frame per event and returns every viewport command the frames sent.
pub fn frames(ui: &mut TestUi<'_>, events: Vec<Event>) -> Vec<ViewportCommand> {
    let mut commands = Vec::new();
    for event in events {
        ui.harness().input_mut().events.push(event);
        ui.step();
        for out in ui.harness().output().viewport_output.values() {
            commands.extend(out.commands.iter().cloned());
        }
    }
    commands
}

/// A primary drag from `from` by `by`, one frame per event; returns the viewport commands sent.
pub fn drag_by(ui: &mut TestUi<'_>, from: Pos2, by: Vec2) -> Vec<ViewportCommand> {
    let to = from + by;
    frames(
        ui,
        vec![
            Event::PointerMoved(from),
            button(from, PointerButton::Primary, true),
            Event::PointerMoved(from + by * 0.5),
            Event::PointerMoved(to),
            button(to, PointerButton::Primary, false),
        ],
    )
}

/// The title of the toast on screen, if any.
pub fn toast_title(app: &App) -> Option<String> {
    app.borrow()
        .dispatcher()
        .toasts()
        .current()
        .map(|t| t.title.clone())
}
