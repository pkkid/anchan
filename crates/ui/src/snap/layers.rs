//! The Layers tab: the annotations in order, with kind and visibility; drag to reorder,
//! select, delete.
//!
//! Stub: [`show`] gets the inspector's scroll area (top-down) while a document is open.

use egui::Ui;

use crate::dispatch::Cx;
use crate::screen::placeholder;

/// Draws the Layers tab.
pub fn show(ui: &mut Ui, cx: &mut Cx) {
    placeholder(ui, cx, "Layers tab");
}
