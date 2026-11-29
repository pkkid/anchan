//! The Snap stage with an image (docs/ux-guidelines.md §7 Snap): the `snap.render` preview fit
//! to the stage, Ctrl+wheel zoom, and the OSD pill (zoom, undo, redo, delete, crop Apply and
//! Reset).
//!
//! Stub: [`show`] gets the stage's inner area (margins applied, top-down layout) while a
//! document is open; the start screen covers the stage otherwise. Record where the image sits
//! and the zoom in [`StageView`], which [`super::overlay`] reads next.

use egui::{Rect, Ui};

use crate::dispatch::Cx;
use crate::screen::placeholder;

/// The stage's view state (not a command: docs/architecture.md §3).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StageView {
    /// Where the framed image was drawn this frame, in points.
    pub image_rect: Option<Rect>,
    /// Points per image pixel; `None` is Fit.
    pub zoom: Option<f32>,
}

/// Draws the image and the OSD.
pub fn show(ui: &mut Ui, cx: &mut Cx, view: &mut StageView) {
    view.image_rect = None;
    placeholder(ui, cx, "Snap stage");
}
