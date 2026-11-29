//! The eyedropper loupe (docs/ux-guidelines.md §7 Pick): a full-screen window over the frozen
//! screenshot, with the magnifier, the value pill and the hint bar.
//!
//! Stub: the app shows it as its own viewport while `cx.session().loupe()` is `Some` (after
//! `pick.loupe.open`), calls [`show`] with the window's whole area, and resolves keys in the
//! `loupe` context (Escape runs `pick.loupe.cancel`). Closing the window cancels the pick. The
//! loupe story draws the frozen screen and sends `pick.loupe.commit` on click.

use egui::{Rect, Ui};

use crate::dispatch::Cx;
use crate::screen::placeholder;

/// Draws the loupe over `rect`.
pub fn show(ui: &mut Ui, rect: Rect, cx: &mut Cx) {
    ui.painter()
        .rect_filled(rect, 0.0, cx.tokens.colors.view_bg);
    placeholder(ui, cx, "Loupe");
}
