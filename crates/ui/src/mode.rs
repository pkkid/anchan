//! The main window's two sizes (docs/ux-guidelines.md §3): the full editor and a mini window,
//! per tool (`snap.mode`, `pick.mode`). One header button swaps them in place by running
//! `app.mode`; the app reads the mode back each frame and sizes the window to it.

use anchan_engine::{Mode, Tool};
use anchan_ui_kit::widgets::{Button, Icon};
use egui::{Id, Rect, Response, Sense, Ui, Vec2};
use serde_json::json;

use crate::dispatch::Cx;

/// The accessible name of the swap button in the full window.
pub const TO_MINI: &str = "Mini window";
/// The accessible name of the swap button in a mini window.
pub const TO_FULL: &str = "Full window";

/// The mini window's size in points for `tool`: the mini picker for Pick, the preview with
/// its buttons for Snap (wide enough for the close dialog).
pub fn mini_size(tool: Tool) -> Vec2 {
    match tool {
        Tool::Snap => crate::snap::mini::SIZE,
        _ => crate::mini::SIZE,
    }
}

/// The header button that swaps `tool` to its other size with `app.mode`: collapse in the
/// full window, expand in the mini one.
pub fn button(ui: &mut Ui, cx: &mut Cx, tool: Tool) -> Response {
    let t = cx.tokens;
    let (icon, name) = match cx.session().mode(tool) {
        Mode::Full => (Icon::Collapse, TO_MINI),
        Mode::Mini => (Icon::Expand, TO_FULL),
    };
    let response = ui.add(Button::icon(&t, icon, name).flat());
    if response.clicked() {
        let _ = cx.run("app.mode", json!({ "tool": tool }));
    }
    response
}

/// The header background of a mini window, under the widgets drawn after it. A drag that
/// starts on it moves the window (the app hands it to [`crate::grab`]).
pub fn header_grab(ui: &mut Ui, header: Rect, id: &str) -> Response {
    ui.interact(header, Id::unique(id), Sense::click_and_drag())
}
