//! Closing Snap with unsaved work: per `snap.close_behaviour`, Ask shows "Keep this
//! screenshot?" (Copy and close, Discard, Save as) with the safe default; Copy and close; or
//! Close.
//!
//! Stub: [`show`] runs every frame at the end of the stage, start screen included, so the
//! dialog can draw over the window. Something sets [`CloseState::asking`] to open it.

use egui::Ui;

use crate::dispatch::Cx;

/// The close dialog's view state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CloseState {
    /// The "Keep this screenshot?" dialog is open.
    pub asking: bool,
}

/// Draws the close dialog while it is open.
pub fn show(_ui: &mut Ui, _cx: &mut Cx, _state: &mut CloseState) {}
