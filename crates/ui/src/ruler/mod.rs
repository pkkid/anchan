//! The ruler window (docs/ux-guidelines.md §3, §7 Ruler): undecorated, its only chrome is its
//! right-click menu and the settings dialog.
//!
//! Placeholder until M4 replaces it: the app opens it as its own undecorated viewport for
//! `app.open { tool: "ruler" }` and calls [`show`] with the window's whole area. Its keys
//! resolve in the `ruler` context.

use egui::{Rect, Ui, Vec2};

use crate::dispatch::Cx;
use crate::screen::placeholder;

/// The window's starting size in points.
pub const SIZE: Vec2 = Vec2::new(640.0, 64.0);

/// Draws the ruler over `rect`.
pub fn show(ui: &mut Ui, rect: Rect, cx: &mut Cx) {
    ui.painter()
        .rect_filled(rect, 0.0, cx.tokens.colors.window_bg);
    placeholder(ui, cx, "Ruler");
}
