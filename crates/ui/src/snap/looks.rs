//! Looks in the Frame tab: list, apply, save as, delete (confirmed), and the default Look,
//! through the `snap.look.*` commands.
//!
//! Stub: [`show`] runs under [`super::frame::show`] in the Frame tab's scroll area. The start
//! screen picks the default Look itself (`settings.set snap.default_look`).

use egui::Ui;

use crate::dispatch::Cx;

/// Draws the Looks section.
pub fn show(_ui: &mut Ui, _cx: &mut Cx) {}
