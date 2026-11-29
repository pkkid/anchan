//! The ruler's settings dialog (docs/ux-guidelines.md §7 Ruler), opened by a double-click on
//! the ruler or Settings… in its menu.
//!
//! Stub until M4.7 replaces it with the dialog (orientation, length, the appearance fields and
//! presets, and the GNOME note on Keep on Top). Until then it says so in a toast rather than
//! doing nothing.

use egui::Ui;

use crate::dispatch::Cx;

/// The toast the stub shows.
pub const NOT_YET: &str = "Ruler settings are not available yet";

/// Opens the settings dialog for the ruler window `ui` is in.
pub fn show(_ui: &mut Ui, cx: &mut Cx) {
    cx.toast(NOT_YET);
}
