//! The ruler's drawing and direct interactions: snapshots of the Paper (horizontal),
//! Highlighter (vertical) and Glass presets with the cursor readout, R and middle-click
//! rotate, L locking out moves and resizes, and a resize drag saved as one length change.
//! Nothing reaches a compositor: viewport commands are read from the frame output, and the
//! resize test stands in for the compositor by changing the ruler's size itself.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use egui::{Color32, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2, ViewportCommand};
use serde_json::{Value, json};
use shade_engine::{Session, Tool};
use shade_ui::ruler::{self, BODY_LABEL, END_LABEL, START_LABEL, draw};
use shade_ui::{Cx, Dispatcher, Run};
use shade_ui_kit::testing::TestUi;
use shade_ui_kit::tokens::ADWAITA_BLUE;
use shade_ui_kit::{Scheme, Tokens, assert_snapshot};

use crate::support::{App, WIDE, app, harness, sent};

/// The desktop color behind the snapshots, so a translucent ruler shows what is under it.
const DESKTOP: Color32 = Color32::from_rgb(0x5b, 0x4a, 0x9e);
/// Space around the ruler in a snapshot.
const MARGIN: f32 = 12.0;

fn tokens() -> Tokens {
    Tokens::adwaita(Scheme::Light, ADWAITA_BLUE)
}

/// Renders the ruler alone for a session with `preset` applied and `horizontal` or not, with
/// the pointer `at` along it, and checks it against the `name` snapshot.
fn snapshot_ruler(name: &str, preset: &str, horizontal: bool, at: f32) {
    let mut session = Session::new().unwrap();
    let mut dispatch = Dispatcher::new();
    let run = |s: &mut Session, d: &mut Dispatcher, id: &str, p: Value| {
        let r = d.run(s, id, p);
        assert!(matches!(r, Run::Done(_)), "{id}: {r:?}");
    };
    run(
        &mut session,
        &mut dispatch,
        "ruler.preset.apply",
        json!({ "name": preset }),
    );
    let value = if horizontal { "horizontal" } else { "vertical" };
    run(
        &mut session,
        &mut dispatch,
        "ruler.orientation.set",
        json!({ "value": value }),
    );
    let tokens = tokens();
    let style = draw::Style::read(&session, &tokens);
    let ruler_size = if horizontal {
        Vec2::new(600.0, 40.0)
    } else {
        Vec2::new(40.0, 600.0)
    };
    let size = ruler_size + Vec2::splat(2.0 * MARGIN);
    let mut ui = TestUi::new(tokens, size, move |ui| {
        let full = ui.max_rect();
        ui.painter().rect_filled(full.expand(MARGIN), 0.0, DESKTOP);
        let rect = Rect::from_min_size(Pos2::new(MARGIN, MARGIN), ruler_size);
        let pointer = if style.horizontal {
            Pos2::new(rect.min.x + at + 0.5, rect.center().y)
        } else {
            Pos2::new(rect.center().x, rect.min.y + at + 0.5)
        };
        draw::paint(ui.painter(), rect, &style, Some(pointer), &tokens);
    })
    .unwrap();
    let image = ui.render().unwrap();
    assert_snapshot!(name, &image);
}

#[test]
fn ruler_snapshots_match_the_mockup_with_the_readout() {
    snapshot_ruler("ruler-horizontal", "paper", true, 412.0);
    snapshot_ruler("ruler-vertical", "highlighter", false, 222.0);
    snapshot_ruler("ruler-glass", "glass", true, 300.0);
}

#[test]
fn the_readout_follows_the_setting() {
    let session = Session::new().unwrap();
    let style = draw::Style::read(&session, &tokens());
    assert!(style.readout);
    let mut session = session;
    let mut dispatch = Dispatcher::new();
    let off = dispatch.run(&mut session, "ruler.readout.set", json!({ "on": false }));
    assert!(matches!(off, Run::Done(_)), "{off:?}");
    assert!(!draw::Style::read(&session, &tokens()).readout);
}

// --- Interactions, through the whole app in the harness ---

fn ruler_app() -> (App, TestUi<'static>) {
    let app = app(Scheme::Light, Tool::Ruler);
    let ui = harness(&app, Scheme::Light, WIDE);
    (app, ui)
}

fn center(ui: &TestUi<'_>, label: &str) -> Pos2 {
    ui.get(label).unwrap().rect().center()
}

fn button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// Steps one frame per event and returns every viewport command the frames sent.
fn frames(ui: &mut TestUi<'_>, events: Vec<Event>) -> Vec<ViewportCommand> {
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

fn drag(ui: &mut TestUi<'_>, from: Pos2, by: Vec2) -> Vec<ViewportCommand> {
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

fn orientation(app: &App) -> Option<String> {
    let value = app.borrow().session().settings().get("ruler.orientation");
    value.ok().and_then(|v| v.as_str().map(str::to_owned))
}

fn is_grab(c: &ViewportCommand) -> bool {
    matches!(
        c,
        ViewportCommand::StartDrag | ViewportCommand::BeginResize(_)
    )
}

#[test]
fn r_rotates_the_ruler() {
    let (app, mut ui) = ruler_app();
    assert_eq!(orientation(&app).as_deref(), Some("horizontal"));
    ui.press_key(Modifiers::NONE, Key::R).unwrap();
    assert!(sent(&app, "ruler.rotate", Some(json!({}))));
    assert_eq!(orientation(&app).as_deref(), Some("vertical"));
}

#[test]
fn a_middle_click_rotates_the_ruler() {
    let (app, mut ui) = ruler_app();
    let at = center(&ui, BODY_LABEL);
    let commands = frames(
        &mut ui,
        vec![
            Event::PointerMoved(at),
            button(at, PointerButton::Middle, true),
            button(at, PointerButton::Middle, false),
        ],
    );
    assert!(sent(&app, "ruler.rotate", Some(json!({}))));
    assert_eq!(orientation(&app).as_deref(), Some("vertical"));
    assert!(!commands.iter().any(is_grab), "{commands:?}");
}

#[test]
fn l_locks_the_ruler_against_moves_and_resizes() {
    let (app, mut ui) = ruler_app();
    ui.press_key(Modifiers::NONE, Key::L).unwrap();
    assert!(sent(&app, "ruler.lock.set", Some(json!({}))));
    for label in [BODY_LABEL, START_LABEL, END_LABEL] {
        let at = center(&ui, label);
        let commands = drag(&mut ui, at, Vec2::new(30.0, 0.0));
        assert!(!commands.iter().any(is_grab), "{label}: {commands:?}");
    }
    // L again unlocks.
    ui.press_key(Modifiers::NONE, Key::L).unwrap();
    let at = center(&ui, END_LABEL);
    let commands = drag(&mut ui, at, Vec2::new(30.0, 0.0));
    assert!(commands.iter().any(is_grab), "{commands:?}");
}

/// The ruler alone in a compositor-managed `rect` whose size the test sets.
struct Managed {
    state: Rc<RefCell<(Session, Dispatcher)>>,
    size: Rc<Cell<Vec2>>,
    ui: TestUi<'static>,
}

fn managed() -> Managed {
    let state = Rc::new(RefCell::new((Session::new().unwrap(), Dispatcher::new())));
    let size = Rc::new(Cell::new(ruler::SIZE));
    let tokens = tokens();
    let (s, z) = (Rc::clone(&state), Rc::clone(&size));
    let ui = TestUi::new(tokens, Vec2::new(900.0, 120.0), move |ui| {
        let mut guard = s.borrow_mut();
        let (session, dispatch) = &mut *guard;
        let mut cx = Cx::new(session, dispatch, tokens);
        let rect = Rect::from_min_size(ui.max_rect().min, z.get());
        ruler::show_in(ui, rect, &mut cx, true);
    })
    .unwrap();
    Managed { state, size, ui }
}

impl Managed {
    fn length_sets(&self) -> Vec<Value> {
        let state = self.state.borrow();
        state
            .1
            .sent()
            .filter(|(id, _)| *id == "ruler.length.set")
            .map(|(_, p)| p.clone())
            .collect()
    }

    fn length(&self) -> Option<i64> {
        let state = self.state.borrow();
        state.0.settings().get("ruler.length").ok()?.as_i64()
    }

    /// One drag on the far end, while the "compositor" grows the ruler through `lengths`.
    fn resize_drag(&mut self, lengths: &[f32]) -> Vec<ViewportCommand> {
        let at = self.ui.get(END_LABEL).unwrap().rect().center();
        let mut commands = frames(
            &mut self.ui,
            vec![
                Event::PointerMoved(at),
                button(at, PointerButton::Primary, true),
                Event::PointerMoved(at + Vec2::new(10.0, 0.0)),
            ],
        );
        for &length in lengths {
            self.size.set(Vec2::new(length, 40.0));
            commands.extend(frames(&mut self.ui, vec![Event::PointerMoved(at)]));
        }
        commands.extend(frames(
            &mut self.ui,
            vec![button(at, PointerButton::Primary, false)],
        ));
        commands
    }
}

#[test]
fn a_resize_drag_is_one_length_change_saved() {
    let mut m = managed();
    assert!(m.length_sets().is_empty(), "opening saves nothing");

    let commands = m.resize_drag(&[640.0, 700.0, 720.0]);
    let east = ViewportCommand::BeginResize(egui::ResizeDirection::East);
    assert!(commands.contains(&east), "{commands:?}");
    let sets = m.length_sets();
    assert_eq!(sets.len(), 3, "each step is saved: {sets:?}");
    let key = sets[0]["coalesce"].clone();
    assert!(key.is_string(), "{sets:?}");
    assert!(
        sets.iter().all(|p| p["coalesce"] == key),
        "one key: {sets:?}"
    );
    assert_eq!(sets[2]["px"], json!(720));
    assert_eq!(m.length(), Some(720));

    // The engine sees one change: the drag's `previous` is the length from before it.
    let again = {
        let mut guard = m.state.borrow_mut();
        let (session, dispatch) = &mut *guard;
        dispatch.run(
            session,
            "ruler.length.set",
            json!({ "px": 720, "coalesce": key }),
        )
    };
    match again {
        Run::Done(v) => assert_eq!(v["previous"]["length"], json!(600), "{v}"),
        other => panic!("{other:?}"),
    }

    // The next drag is a change of its own.
    m.resize_drag(&[760.0]);
    let sets = m.length_sets();
    let last = sets.last().unwrap();
    assert_ne!(last["coalesce"], key, "a new key per drag: {sets:?}");
    assert_eq!(m.length(), Some(760));
}
