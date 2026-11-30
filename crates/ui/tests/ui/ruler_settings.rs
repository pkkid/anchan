//! The ruler's settings dialog: a snapshot against the mockup (dark), a preset updating every
//! row, an opacity drag saving once, each row sending its command, and the dialog opening and
//! closing with the ruler. Most tests draw the dialog alone, as its own window gets its own input
//! in the app; the rest run the app with the dialog's window embedded in the harness. Nothing
//! reaches a compositor.

use std::cell::RefCell;
use std::rc::Rc;

use egui::{Color32, Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::kittest::NodeT;
use serde_json::{Value, json};
use shade_engine::{Session, Tool};
use shade_ui::ruler::{BODY_LABEL, settings};
use shade_ui::{Cx, Dispatcher, Run, Window};
use shade_ui_kit::testing::TestUi;
use shade_ui_kit::tokens::ADWAITA_BLUE;
use shade_ui_kit::{Scheme, Tokens, assert_snapshot};

use crate::support::{App, app, harness};

/// A harness tall enough for the whole dialog, so no row is scrolled out of reach.
const TALL: egui::Vec2 = egui::Vec2::new(1100.0, 1000.0);

/// The desktop behind the snapshot, so the dialog's shadow and corners show.
const DESKTOP: Color32 = Color32::from_rgb(0x5b, 0x4a, 0x9e);

fn button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// Steps one frame per event.
fn frames(ui: &mut TestUi<'_>, events: Vec<Event>) {
    for event in events {
        ui.harness().input_mut().events.push(event);
        ui.step();
    }
}

/// A ruler-only app in the harness with the dialog opened by a double-click on the ruler.
fn open_dialog() -> (App, TestUi<'static>) {
    let app = app(Scheme::Light, Tool::Ruler);
    let mut ui = harness(&app, Scheme::Light, TALL);
    let at = ui.get(BODY_LABEL).unwrap().rect().center();
    frames(&mut ui, vec![Event::PointerMoved(at)]);
    // Both clicks in one frame: each harness frame advances the clock past the double-click
    // delay.
    let events = &mut ui.harness().input_mut().events;
    for pressed in [true, false, true, false] {
        events.push(button(at, PointerButton::Primary, pressed));
    }
    ui.step();
    ui.run().unwrap();
    assert!(ui.has(settings::PRESETS), "the dialog is open");
    (app, ui)
}

fn value(ui: &TestUi<'_>, label: &str) -> Option<String> {
    ui.get(label).ok().and_then(|n| n.value())
}

fn run(app: &App, id: &str, params: Value) {
    let done = app.borrow_mut().run(id, params);
    assert!(matches!(done, Run::Done(_)), "{id}: {done:?}");
}

/// The session and dispatcher a dialog-only harness draws.
type State = Rc<RefCell<(Session, Dispatcher)>>;

/// The dialog alone in a window tall enough for all of it, on a fresh session.
fn dialog() -> (State, TestUi<'static>) {
    dialog_on(Session::new().unwrap())
}

/// [`dialog`] on `session`.
fn dialog_on(session: Session) -> (State, TestUi<'static>) {
    let tokens = Tokens::adwaita(Scheme::Light, ADWAITA_BLUE);
    let state: State = Rc::new(RefCell::new((session, Dispatcher::new())));
    let shared = Rc::clone(&state);
    let size = egui::Vec2::new(settings::window_size(&tokens).x, 1100.0);
    let mut open = true;
    let ui = TestUi::new(tokens, size, move |ui| {
        if !open {
            return;
        }
        let mut guard = shared.borrow_mut();
        let (session, dispatch) = &mut *guard;
        let mut cx = Cx::new(session, dispatch, tokens);
        open = settings::body(ui, &mut cx);
        // Queued commands run as the app runs them each frame.
        while dispatch.pump(session) {}
    })
    .unwrap();
    (state, ui)
}

fn get(state: &State, key: &str) -> Value {
    state.borrow().0.settings().get(key).unwrap()
}

fn did(state: &State, id: &str, params: Value) -> bool {
    state
        .borrow()
        .1
        .sent()
        .any(|(i, p)| i == id && *p == params)
}

fn exec(state: &State, id: &str, params: Value) {
    let mut guard = state.borrow_mut();
    let (session, dispatch) = &mut *guard;
    let done = dispatch.run(session, id, params);
    assert!(matches!(done, Run::Done(_)), "{id}: {done:?}");
}

/// How many times the dialog sent `ruler.style.set` with an `opacity`.
fn opacity_saves(state: &State) -> usize {
    state
        .borrow()
        .1
        .sent()
        .filter(|(id, p)| *id == "ruler.style.set" && p.get("opacity").is_some())
        .count()
}

#[test]
fn ruler_settings_snapshot_matches_the_mockup() {
    let tokens = Tokens::adwaita(Scheme::Dark, ADWAITA_BLUE);
    let state = Rc::new(RefCell::new((Session::new().unwrap(), Dispatcher::new())));
    let shared = Rc::clone(&state);
    let size = settings::window_size(&tokens);
    let mut ui = TestUi::new(tokens, size, move |ui| {
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, DESKTOP);
        let mut guard = shared.borrow_mut();
        let (session, dispatch) = &mut *guard;
        let mut cx = Cx::new(session, dispatch, tokens);
        settings::body(ui, &mut cx);
    })
    .unwrap();
    for label in [
        settings::PRESETS,
        "Paper",
        "Ink",
        "Highlighter",
        "Glass",
        settings::BACKGROUND,
        settings::TICKS,
        settings::OPACITY,
        settings::THICKNESS,
        settings::FONT_SIZE,
        settings::ORIENTATION,
        settings::LENGTH,
    ] {
        assert!(ui.has(label), "{label} is in the dialog");
    }
    let image = ui.render().unwrap();
    assert_snapshot!("ruler-settings", &image);
}

#[test]
fn the_dialog_in_the_app_reads_the_settings() {
    let (_app, ui) = open_dialog();
    assert_eq!(value(&ui, settings::BACKGROUND).as_deref(), Some("#FFFFFF"));
    assert_eq!(value(&ui, settings::OPACITY).as_deref(), Some("85%"));
}

#[test]
fn rows_show_the_settings() {
    let (_state, ui) = dialog();
    assert_eq!(value(&ui, settings::BACKGROUND).as_deref(), Some("#FFFFFF"));
    assert_eq!(value(&ui, settings::TICKS).as_deref(), Some("#000000"));
    assert_eq!(value(&ui, settings::OPACITY).as_deref(), Some("85%"));
    assert_eq!(value(&ui, settings::THICKNESS).as_deref(), Some("40 px"));
    assert_eq!(value(&ui, settings::FONT_SIZE).as_deref(), Some("11 pt"));
    assert_eq!(
        value(&ui, settings::ORIENTATION).as_deref(),
        Some("Horizontal")
    );
    assert_eq!(value(&ui, settings::LENGTH).as_deref(), Some("600 px"));
    let paper = ui.get("Paper").unwrap().accesskit_node().toggled();
    assert_eq!(
        paper,
        Some(egui::accesskit::Toggled::True),
        "Paper is the default"
    );
}

#[test]
fn picking_a_preset_updates_every_row() {
    let (state, mut ui) = dialog();
    exec(
        &state,
        "ruler.style.set",
        json!({ "background": "#FF0000", "foreground": "#00FF00", "opacity": 50,
                "thickness": 60, "font_size": 14 }),
    );
    ui.run().unwrap();
    assert_eq!(value(&ui, settings::BACKGROUND).as_deref(), Some("#FF0000"));
    assert_eq!(value(&ui, settings::THICKNESS).as_deref(), Some("60 px"));

    ui.click("Ink").unwrap();
    assert!(did(&state, "ruler.preset.apply", json!({ "name": "ink" })));
    assert_eq!(value(&ui, settings::BACKGROUND).as_deref(), Some("#1E1E1E"));
    assert_eq!(value(&ui, settings::TICKS).as_deref(), Some("#FFFFFF"));
    assert_eq!(value(&ui, settings::OPACITY).as_deref(), Some("85%"));
    assert_eq!(value(&ui, settings::THICKNESS).as_deref(), Some("40 px"));
    assert_eq!(value(&ui, settings::FONT_SIZE).as_deref(), Some("11 pt"));
    let ink = ui.get("Ink").unwrap().accesskit_node().toggled();
    assert_eq!(ink, Some(egui::accesskit::Toggled::True), "Ink is ringed");

    ui.click("Glass").unwrap();
    assert_eq!(value(&ui, settings::BACKGROUND).as_deref(), Some("#FFFFFF"));
    assert_eq!(value(&ui, settings::OPACITY).as_deref(), Some("25%"));
    assert_eq!(get(&state, "ruler.preset"), json!("glass"));
}

#[test]
fn an_opacity_drag_previews_live_and_saves_once() {
    let (state, mut ui) = dialog();
    let rect = ui.get(settings::OPACITY).unwrap().rect();
    // The track is the slider's left part; the value text sits at its right end.
    let y = rect.center().y;
    let from = Pos2::new(rect.left() + 100.0, y);
    let mut events = vec![
        Event::PointerMoved(from),
        button(from, PointerButton::Primary, true),
    ];
    for dx in [-20.0, -40.0, -60.0, -80.0] {
        events.push(Event::PointerMoved(Pos2::new(from.x + dx, y)));
    }
    frames(&mut ui, events);
    assert_eq!(opacity_saves(&state), 0, "nothing is saved mid-drag");
    assert_eq!(get(&state, "ruler.opacity"), json!(85));
    let shown = value(&ui, settings::OPACITY).unwrap();
    assert_ne!(shown, "85%", "the slider follows the drag");
    let ctx = ui.harness().ctx.clone();
    let style = shade_ui::ruler::draw::Style {
        horizontal: true,
        background: Color32::WHITE,
        foreground: Color32::BLACK,
        opacity: 0.85,
        font_size: 11.0,
        readout: true,
    };
    let previewed = settings::preview(&ctx, style).opacity;
    let want = shown.trim_end_matches('%').parse::<f32>().unwrap() / 100.0;
    assert!(
        (previewed - want).abs() < 1e-4,
        "the ruler previews it: {previewed}"
    );

    let end = Pos2::new(from.x - 80.0, y);
    frames(&mut ui, vec![button(end, PointerButton::Primary, false)]);
    ui.run().unwrap();
    assert_eq!(opacity_saves(&state), 1, "one save per drag");
    assert_eq!(format!("{}%", get(&state, "ruler.opacity")), shown);
    assert_eq!(
        settings::preview(&ctx, style).opacity,
        0.85,
        "no preview after the drag"
    );
}

#[test]
fn a_click_or_key_on_the_opacity_slider_saves_at_once() {
    let (state, mut ui) = dialog();
    let rect = ui.get(settings::OPACITY).unwrap().rect();
    let at = Pos2::new(rect.left() + 10.0, rect.center().y);
    frames(
        &mut ui,
        vec![
            Event::PointerMoved(at),
            button(at, PointerButton::Primary, true),
            button(at, PointerButton::Primary, false),
        ],
    );
    ui.run().unwrap();
    assert_eq!(opacity_saves(&state), 1);
    let clicked = get(&state, "ruler.opacity").as_i64().unwrap();
    assert!(clicked < 85, "{clicked}");

    // The click focused the slider; End jumps to 100%.
    ui.press_key(Modifiers::NONE, Key::End).unwrap();
    assert_eq!(get(&state, "ruler.opacity"), json!(100));
    assert_eq!(opacity_saves(&state), 2);
}

/// Replaces the text of the spin entry `label` with `text` and presses Enter.
fn enter(ui: &mut TestUi<'_>, label: &str, text: &str) {
    ui.get(label).unwrap().focus();
    ui.run().unwrap();
    ui.harness().key_press_modifiers(Modifiers::COMMAND, Key::A);
    ui.type_text(label, text).unwrap();
    ui.press_key(Modifiers::NONE, Key::Enter).unwrap();
}

#[test]
fn rows_send_their_commands() {
    let (state, mut ui) = dialog();
    enter(&mut ui, settings::THICKNESS, "64");
    assert!(did(&state, "ruler.style.set", json!({ "thickness": 64 })));
    assert_eq!(get(&state, "ruler.thickness"), json!(64));

    enter(&mut ui, settings::FONT_SIZE, "14");
    assert_eq!(get(&state, "ruler.font_size"), json!(14));

    enter(&mut ui, settings::LENGTH, "900");
    assert!(did(&state, "ruler.length.set", json!({ "px": 900 })));
    assert_eq!(get(&state, "ruler.length"), json!(900));

    ui.click(settings::LOCK).unwrap();
    assert!(did(&state, "ruler.lock.set", json!({ "on": true })));
    ui.click(settings::READOUT).unwrap();
    assert!(did(&state, "ruler.readout.set", json!({ "on": false })));
    ui.click(settings::BLUR).unwrap();
    assert!(did(&state, "ruler.blur.set", json!({ "on": true })));
    assert_eq!(get(&state, "ruler.blur"), json!(true));

    ui.click(settings::ORIENTATION).unwrap();
    ui.click("Vertical").unwrap();
    assert!(did(
        &state,
        "ruler.orientation.set",
        json!({ "value": "vertical" })
    ));
    assert_eq!(get(&state, "ruler.orientation"), json!("vertical"));
}

#[test]
fn color_rows_offer_preset_and_palette_colors() {
    let (state, mut ui) = dialog();
    exec(
        &state,
        "palette.create",
        json!({ "name": "Brand", "colors": ["#3584E4"] }),
    );
    ui.run().unwrap();
    ui.click(settings::BACKGROUND).unwrap();
    assert!(
        ui.has("Highlighter background"),
        "preset colors are offered"
    );
    let brand = palette_color_name(&state);
    ui.click(&brand).unwrap();
    assert!(did(
        &state,
        "ruler.style.set",
        json!({ "background": "#3584E4" })
    ));
    assert_eq!(value(&ui, settings::BACKGROUND).as_deref(), Some("#3584E4"));
}

/// The name of the first color in the "Brand" palette.
fn palette_color_name(state: &State) -> String {
    let mut guard = state.borrow_mut();
    let (session, dispatch) = &mut *guard;
    let p = dispatch
        .query(session, "palette.get", json!({ "name": "Brand" }))
        .unwrap();
    p["colors"][0]["name"].as_str().unwrap().to_string()
}

#[test]
fn keep_on_top_is_explained_and_runs_keep_on_top() {
    let (state, mut ui) = dialog();
    assert!(ui.has(settings::GNOME_NOTE), "the GNOME note is inline");
    ui.click(settings::KEEP_ON_TOP_BUTTON).unwrap();
    assert!(did(&state, "ruler.keep_on_top", json!({})));
}

#[test]
fn esc_closes_the_dialog_and_runs_nothing() {
    // In the app the dialog's window has the focus, so Esc never reaches the ruler's keys.
    let (state, mut ui) = dialog();
    assert!(ui.has(settings::PRESETS));
    ui.press_key(Modifiers::NONE, Key::Escape).unwrap();
    assert!(!ui.has(settings::PRESETS), "Esc closes the dialog");
    assert_eq!(state.borrow().1.sent().count(), 0, "and runs nothing");
}

#[test]
fn the_close_button_closes_the_dialog_and_leaves_the_ruler() {
    let (app, mut ui) = open_dialog();
    ui.click("Close").unwrap();
    ui.run().unwrap();
    assert!(!ui.has(settings::PRESETS), "the dialog closed");
    assert!(app.borrow().is_open(Window::Ruler), "the ruler stays");
}

#[test]
fn hiding_the_ruler_closes_the_dialog() {
    let (app, mut ui) = open_dialog();
    run(&app, "ruler.hide", json!({}));
    ui.run().unwrap();
    assert!(!ui.has(settings::PRESETS));
    run(&app, "ruler.show", json!({}));
    ui.run().unwrap();
    assert!(app.borrow().is_open(Window::Ruler));
    assert!(
        !ui.has(settings::PRESETS),
        "it does not come back with the ruler"
    );
}

#[test]
fn the_blur_row_says_when_the_desktop_cannot_blur() {
    let (_, mut ui) = dialog();
    ui.run().unwrap();
    let note = |ui: &TestUi<'_>| {
        ui.get(settings::BLUR)
            .unwrap()
            .accesskit_node()
            .description()
    };
    assert_eq!(note(&ui), None);

    // A compositor without the protocol answered the ruler's first sync.
    let fx = shade_engine::Fixture::new();
    let mut session = Session::new()
        .unwrap()
        .with_platform(shade_engine::Platform::fixture(&fx));
    let shape = shade_engine::ruler::RulerShape {
        width: 600,
        height: 40,
        radius: 4,
    };
    session.sync_ruler_blur(&NoWindow, Some(shape));
    assert!(session.ruler_blur().unavailable());
    let (state, mut ui) = dialog_on(session);
    ui.run().unwrap();
    assert_eq!(
        note(&ui).as_deref(),
        Some(shade_ui::ruler::blur::UNAVAILABLE)
    );
    // The switch still saves the choice.
    ui.click(settings::BLUR).unwrap();
    assert_eq!(get(&state, "ruler.blur"), json!(true));
}

#[test]
fn the_blur_row_says_when_the_ruler_is_not_alone() {
    let fx = shade_engine::Fixture::new();
    fx.set_blur_supported(true);
    let mut session = Session::new()
        .unwrap()
        .with_platform(shade_engine::Platform::fixture(&fx));
    session
        .execute("ruler.blur.set", json!({ "on": true }))
        .unwrap();
    // The root window shows the editor, not the ruler.
    session.sync_ruler_blur(&NoWindow, None);
    let (_, mut ui) = dialog_on(session);
    ui.run().unwrap();
    let note = ui
        .get(settings::BLUR)
        .unwrap()
        .accesskit_node()
        .description();
    assert_eq!(note.as_deref(), Some(shade_ui::ruler::blur::ALONE));
}

/// A window with no native handles: the fixture platform never reads them.
struct NoWindow;

impl shade_engine::raw_window_handle::HasWindowHandle for NoWindow {
    fn window_handle(
        &self,
    ) -> Result<
        shade_engine::raw_window_handle::WindowHandle<'_>,
        shade_engine::raw_window_handle::HandleError,
    > {
        Err(shade_engine::raw_window_handle::HandleError::Unavailable)
    }
}

impl shade_engine::raw_window_handle::HasDisplayHandle for NoWindow {
    fn display_handle(
        &self,
    ) -> Result<
        shade_engine::raw_window_handle::DisplayHandle<'_>,
        shade_engine::raw_window_handle::HandleError,
    > {
        Err(shade_engine::raw_window_handle::HandleError::Unavailable)
    }
}
