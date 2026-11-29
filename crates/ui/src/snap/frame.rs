//! The Frame tab: background kind, colors, gradient, padding, radius, shadow, border, aspect
//! and auto balance, through the `snap.frame.*` commands.
//!
//! Stub: [`show`] gets the inspector's scroll area (top-down) while a document is open;
//! [`super::looks::show`] follows it in the same area.

use egui::Ui;

use crate::dispatch::Cx;
use crate::screen::placeholder;

/// Draws the frame settings of the Frame tab.
pub fn show(ui: &mut Ui, cx: &mut Cx) {
    placeholder(ui, cx, "Frame tab");
}
