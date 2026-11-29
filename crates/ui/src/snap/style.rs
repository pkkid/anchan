//! The Style tab: the style of the active tool, or of the selection ("Arrow - 1 selected"),
//! every option of docs/product.md §2 per kind, and "Remember as default".
//!
//! Stub: [`show`] gets the inspector's scroll area (top-down) while a document is open.

use egui::Ui;

use crate::dispatch::Cx;
use crate::screen::placeholder;

/// Draws the Style tab.
pub fn show(ui: &mut Ui, cx: &mut Cx) {
    placeholder(ui, cx, "Style tab");
}
