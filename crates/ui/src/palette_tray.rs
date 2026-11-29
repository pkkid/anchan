//! The palette tray (docs/ux-guidelines.md §2): the 64 px strip under the stage, the same in
//! Snap and Pick. It holds the active palette dropdown, its swatches and the recent colors; in
//! the narrow layout (`compact`), the active palette only.
//!
//! Stub: the shell calls [`show`] inside the tray strip (a left-to-right row, already padded
//! and clipped). The palette tray story replaces the body, reading palettes with
//! `cx.query("palette.list", ..)` and changing them with `cx.run`.

use egui::Ui;

use crate::dispatch::Cx;
use crate::screen::placeholder;

/// Draws the tray content. `compact` is the narrow layout.
pub fn show(ui: &mut Ui, cx: &mut Cx, compact: bool) {
    let text = if compact {
        "Active palette"
    } else {
        "Palette tray"
    };
    placeholder(ui, cx, text);
}
