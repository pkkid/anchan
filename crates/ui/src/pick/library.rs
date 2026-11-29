//! The palettes library (docs/ux-guidelines.md §7 Pick): the palette list, then the selected
//! palette as a grid of named color cards. It takes the stage while the rail's Palettes button
//! is active, and keys resolve in the `palettes` context then.
//!
//! Stub: [`show`] gets the stage's inner area. Palettes are read with
//! `cx.query("palette.list", ..)` and `palette.get`, and changed with the `palette.*` commands.

use egui::Ui;

use crate::dispatch::Cx;
use crate::screen::placeholder;

/// Draws the palettes library in the stage.
pub fn show(ui: &mut Ui, cx: &mut Cx) {
    placeholder(ui, cx, "Palettes library");
}
