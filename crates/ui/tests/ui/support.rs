//! Shared helpers: a `ShadeApp` on a Fixture session, driven frame by frame in the headless
//! harness. Nothing here opens a window or touches the desktop.

use std::cell::RefCell;
use std::rc::Rc;

use egui::Vec2;
use serde_json::{Value, json};
use shade_engine::{Session, Tool};
use shade_ui::{Run, ShadeApp};
use shade_ui_kit::testing::TestUi;
use shade_ui_kit::tokens::ADWAITA_BLUE;
use shade_ui_kit::{Scheme, Tokens};

/// The app, shared between the harness closure and the test.
pub type App = Rc<RefCell<ShadeApp>>;

/// A wide window, above the narrow breakpoint.
pub const WIDE: Vec2 = Vec2::new(1100.0, 720.0);
/// A narrow window, under the 900 px breakpoint.
pub const NARROW: Vec2 = Vec2::new(760.0, 600.0);

/// An app on a Fixture session (no screen), styled `scheme` through the `general.style`
/// setting, with `tool` open.
pub fn app(scheme: Scheme, tool: Tool) -> App {
    let session = Session::new().unwrap();
    let mut app = ShadeApp::new(session, tool).unwrap();
    let style = scheme.name();
    let set = app.run(
        "settings.set",
        json!({ "key": "general.style", "value": style }),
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
