//! The Formats inspector tab: the color in every format, with copy buttons and the starred
//! formats.
//!
//! Stub: [`show`] draws inside the inspector's scroll area, under the tab row. Text comes from
//! `pick.format` / `pick.format.list`; copying runs `pick.copy`.

use egui::Ui;

use crate::dispatch::Cx;
use crate::screen::placeholder;

/// Draws the Formats tab.
pub fn show(ui: &mut Ui, cx: &mut Cx) {
    placeholder(ui, cx, "Formats tab");
}
