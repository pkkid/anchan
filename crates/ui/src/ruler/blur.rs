//! The ruler's background blur (`ruler.blur`, docs/product.md §4).
//!
//! The app asks for it each frame from the root window ([`crate::AnchanApp::sync_blur`]):
//! eframe hands out the root's native handle, and the root hosts the ruler whenever the ruler
//! is Anchan's first or last open window. The engine sends the platform a request only when the
//! region changes ([`anchan_engine::Session::sync_ruler_blur`]). A ruler beside another Anchan
//! window has its own child viewport, which eframe gives no handle for, so it is not blurred;
//! the switch says so ([`note`]), as it does when the desktop cannot blur. No error is ever
//! shown as a toast.

use anchan_engine::Session;
use anchan_engine::ruler::RulerShape;
use egui::{Context, Rect};

use super::draw::RADIUS;

/// The note on the blur switch when the desktop cannot blur.
pub const UNAVAILABLE: &str = "Not available on this desktop";
/// The note on the blur switch while the ruler shares Anchan with another window.
pub const ALONE: &str = "Shows when the ruler is Anchan's only window";

/// The ruler's shape in logical pixels for a ruler drawn over `rect` in `ctx`.
pub fn shape(ctx: &Context, rect: Rect) -> RulerShape {
    // Surface coordinates are logical pixels: points at the app's zoom.
    let zoom = ctx.zoom_factor();
    let logical = (rect.size() * zoom).round();
    RulerShape {
        width: logical.x.max(1.0) as u32,
        height: logical.y.max(1.0) as u32,
        radius: (f32::from(RADIUS) * zoom).round() as u32,
    }
}

/// The note to show with the blur switch: the desktop cannot blur, or the blur is on but the
/// ruler is not in a window that can show it. `None` when the switch needs no note.
pub fn note(session: &Session) -> Option<&'static str> {
    let blur = session.ruler_blur();
    if blur.unavailable() {
        return Some(UNAVAILABLE);
    }
    let on = session
        .settings()
        .get("ruler.blur")
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    (on && !blur.hosted()).then_some(ALONE)
}
