//! The ruler's right-click menu (docs/ux-guidelines.md §7 Ruler).
//!
//! Stub until M4.6 fills it: orientation radios, the Background / Opacity / Length submenus,
//! Lock Position, Show Cursor Readout and Settings… come then. It already has Keep on Top…
//! (`ruler.keep_on_top`) and Close (`ruler.hide`).

use egui::Response;
use serde_json::json;

use crate::dispatch::Cx;

/// The "Keep on Top…" item's label.
pub const KEEP_ON_TOP: &str = "Keep on Top…";
/// The "Close" item's label.
pub const CLOSE: &str = "Close";

/// Opens the menu on a secondary click on `response` and draws it while open.
pub fn show(response: &Response, cx: &mut Cx) {
    response.context_menu(|ui| {
        if ui.button(KEEP_ON_TOP).clicked() {
            let _ = cx.run("ruler.keep_on_top", json!({}));
            ui.close();
        }
        ui.separator();
        if ui.button(CLOSE).clicked() {
            let _ = cx.run("ruler.hide", json!({}));
            ui.close();
        }
    });
}
