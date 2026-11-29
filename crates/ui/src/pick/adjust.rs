//! The Adjust inspector tab: the "Was" chip, the value entry, the model tabs and the sliders.
//!
//! Stub: [`show`] draws inside the inspector's scroll area, under the tab row. Slider drags
//! send `pick.adjust` with a `coalesce` key, so a drag is one undo step.

use egui::Ui;

use crate::dispatch::Cx;
use crate::screen::placeholder;

/// Draws the Adjust tab.
pub fn show(ui: &mut Ui, cx: &mut Cx) {
    placeholder(ui, cx, "Adjust tab");
}
