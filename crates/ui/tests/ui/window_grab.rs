//! Moving a window by its header bar or the ruler's body on the first press (`shade_ui::grab`):
//! a press on a window without the focus waits for it while the button is held, a release
//! before it drops the move, and a press after the compositor took the pointer (and never gave
//! the window the release) starts a new move. Viewport commands and the focus are read from and
//! written to the harness, so nothing reaches a compositor.

use egui::{Event, Modifiers, PointerButton, Pos2, Vec2, ViewportCommand, ViewportId, pos2};
use shade_engine::Tool;
use shade_ui::ruler::BODY_LABEL;
use shade_ui_kit::Scheme;
use shade_ui_kit::testing::TestUi;

use crate::support::{WIDE, app, harness};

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

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// Sets whether the harness's window has the focus, as the compositor would.
fn set_focused(ui: &mut TestUi<'_>, on: bool) {
    let info = ui
        .harness()
        .input_mut()
        .viewports
        .entry(ViewportId::ROOT)
        .or_default();
    info.focused = Some(on);
}

fn moves(commands: &[ViewportCommand]) -> usize {
    commands
        .iter()
        .filter(|c| **c == ViewportCommand::StartDrag)
        .count()
}

/// A press at `at` and a move past the drag threshold, button still held.
fn press_and_drag(ui: &mut TestUi<'_>, at: Pos2) -> Vec<ViewportCommand> {
    frames(
        ui,
        vec![
            Event::PointerMoved(at),
            button(at, true),
            Event::PointerMoved(at + Vec2::new(20.0, 5.0)),
            Event::PointerMoved(at + Vec2::new(40.0, 10.0)),
        ],
    )
}

/// A point on the main window's header bar, away from its buttons.
fn header(ui: &TestUi<'_>) -> Pos2 {
    let title = ui.get("Main menu").unwrap().rect();
    pos2(WIDE.x / 2.0 - 120.0, title.center().y)
}

#[test]
fn a_header_drag_on_an_unfocused_window_moves_it_once_the_focus_arrives() {
    let app = app(Scheme::Light, Tool::Pick);
    let mut ui = harness(&app, Scheme::Light, WIDE);
    let at = header(&ui);
    set_focused(&mut ui, false);
    let commands = press_and_drag(&mut ui, at);
    assert_eq!(moves(&commands), 0, "held until the focus: {commands:?}");
    // The compositor gives the window the focus while the button is still down.
    set_focused(&mut ui, true);
    let commands = frames(
        &mut ui,
        vec![Event::PointerMoved(at + Vec2::new(45.0, 10.0))],
    );
    assert_eq!(moves(&commands), 1, "{commands:?}");
    let commands = frames(
        &mut ui,
        vec![Event::PointerMoved(at + Vec2::new(50.0, 10.0))],
    );
    assert_eq!(moves(&commands), 0, "sent once: {commands:?}");
}

#[test]
fn a_header_drag_released_before_the_focus_does_not_move_the_window() {
    let app = app(Scheme::Light, Tool::Pick);
    let mut ui = harness(&app, Scheme::Light, WIDE);
    let at = header(&ui);
    set_focused(&mut ui, false);
    let mut commands = press_and_drag(&mut ui, at);
    commands.extend(frames(
        &mut ui,
        vec![button(at + Vec2::new(40.0, 10.0), false)],
    ));
    set_focused(&mut ui, true);
    commands.extend(frames(&mut ui, vec![Event::PointerMoved(at)]));
    assert_eq!(moves(&commands), 0, "{commands:?}");
}

#[test]
fn a_header_drag_after_a_compositor_move_works_on_the_first_press() {
    let app = app(Scheme::Light, Tool::Pick);
    let mut ui = harness(&app, Scheme::Light, WIDE);
    let at = header(&ui);
    let commands = press_and_drag(&mut ui, at);
    assert_eq!(moves(&commands), 1, "{commands:?}");
    // Wayland: the compositor takes the pointer and the window never sees the release; the
    // pointer comes back once the move is over.
    let commands = frames(&mut ui, vec![Event::PointerGone, Event::PointerMoved(at)]);
    assert_eq!(moves(&commands), 0, "{commands:?}");
    let commands = press_and_drag(&mut ui, at);
    assert_eq!(
        moves(&commands),
        1,
        "the next press moves again: {commands:?}"
    );
}

#[test]
fn a_ruler_drag_on_an_unfocused_window_moves_it_once_the_focus_arrives() {
    let app = app(Scheme::Light, Tool::Ruler);
    let mut ui = harness(&app, Scheme::Light, WIDE);
    let at = ui.get(BODY_LABEL).unwrap().rect().center();
    set_focused(&mut ui, false);
    let commands = press_and_drag(&mut ui, at);
    assert_eq!(moves(&commands), 0, "held until the focus: {commands:?}");
    set_focused(&mut ui, true);
    let commands = frames(
        &mut ui,
        vec![Event::PointerMoved(at + Vec2::new(45.0, 10.0))],
    );
    assert_eq!(moves(&commands), 1, "{commands:?}");

    // And after the compositor's move, the first press moves it again.
    let commands = frames(&mut ui, vec![Event::PointerGone, Event::PointerMoved(at)]);
    assert_eq!(moves(&commands), 0, "{commands:?}");
    let at = ui.get(BODY_LABEL).unwrap().rect().center();
    let commands = press_and_drag(&mut ui, at);
    assert_eq!(moves(&commands), 1, "{commands:?}");
}
