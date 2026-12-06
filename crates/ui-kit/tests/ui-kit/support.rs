//! Helpers shared by the ui-kit tests: the tokens they style with, and pointer, key and clock
//! input for a [`TestUi`].

use anchan_ui_kit::testing::{TestError, TestUi};
use anchan_ui_kit::tokens::ADWAITA_BLUE;
use anchan_ui_kit::{Scheme, Tokens};
use egui::{Event, Key, Modifiers, PointerButton, Pos2};

/// Both schemes, for snapshots taken in each.
pub const SCHEMES: [Scheme; 2] = [Scheme::Dark, Scheme::Light];

/// The Adwaita tokens for `scheme` with the default blue accent.
pub fn tokens(scheme: Scheme) -> Tokens {
    Tokens::adwaita(scheme, ADWAITA_BLUE)
}

/// Queues a primary button press or release at `pos`.
pub fn press(ui: &mut TestUi<'_>, pos: Pos2, pressed: bool) {
    ui.harness().event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
}

/// Drags with the primary button from `from` to `to` in six moves, a frame each, then runs.
pub fn drag(ui: &mut TestUi<'_>, from: Pos2, to: Pos2) -> Result<(), TestError> {
    ui.harness().hover_at(from);
    press(ui, from, true);
    ui.step();
    for k in 1..=6 {
        ui.harness().hover_at(from + (to - from) * (k as f32 / 6.0));
        ui.step();
    }
    press(ui, to, false);
    ui.step();
    ui.run()
}

/// Focuses the widget labelled `label` and runs.
pub fn focus(ui: &mut TestUi<'_>, label: &str) -> Result<(), TestError> {
    ui.get(label)?.focus();
    ui.run()
}

/// Presses `key` with no modifiers and runs.
pub fn key(ui: &mut TestUi<'_>, key: Key) -> Result<(), TestError> {
    ui.press_key(Modifiers::NONE, key)
}

/// Moves the clock `seconds` ahead, runs one frame and then until the UI settles.
pub fn advance(ui: &mut TestUi<'_>, seconds: f64) -> Result<(), TestError> {
    let now = ui.harness().input().time.unwrap_or(0.0);
    ui.harness().input_mut().time = Some(now + seconds);
    ui.step();
    ui.run()
}
