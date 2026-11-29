//! The Copy split button in the header: Copy runs `snap.copy`; the arrow opens the Export
//! popover (format, scale, Save, Save as, copy as file, Open with, Upload with command).
//!
//! Stub: [`header`] gets the header's end (laid out right to left, so add the arrow before
//! Copy) while a document is open. Keep the popover's state in [`ExportState`].

use egui::Ui;

use crate::dispatch::Cx;

/// The Export popover's view state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExportState {
    /// The popover is open.
    pub open: bool,
}

/// Draws the Copy split button.
pub fn header(_ui: &mut Ui, _cx: &mut Cx, _state: &mut ExportState) {}
