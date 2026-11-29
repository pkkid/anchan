//! The Pick stage (docs/ux-guidelines.md §7 Pick): the hero swatch, tints and shades, and the
//! harmonies.
//!
//! Stub: [`show`] gets the stage's inner area (margins applied, top-down layout). Read the
//! color with `cx.session().pick()` or `cx.query("pick.get", ..)`, and change it with
//! `cx.run`.

use egui::Ui;

use crate::dispatch::Cx;
use crate::screen::placeholder;

/// Draws the Pick editor stage.
pub fn show(ui: &mut Ui, cx: &mut Cx) {
    placeholder(ui, cx, "Pick stage");
}
