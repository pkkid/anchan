//! The canvas over the Snap image: selection outlines and handles, the crop dim and grid, and
//! the pointer and key input that becomes `canvas` gestures and commands.
//!
//! Stub: [`show`] runs right after [`super::stage::show`] in the same stage area, with the
//! [`StageView`] it filled (where the image sits, the zoom).

use egui::Ui;

use super::stage::StageView;
use crate::dispatch::Cx;

/// Draws the canvas overlays and routes their input.
pub fn show(_ui: &mut Ui, _cx: &mut Cx, _view: &StageView) {}
