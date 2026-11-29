//! The Snap screen: a placeholder in the shared shell until M3 replaces it with the editor
//! (start screen, canvas, Style, Frame and Layers tabs).

use egui::Ui;
use shade_engine::{Context, Tool};

use crate::dispatch::Cx;
use crate::screen::{Screen, placeholder};

/// The inspector tabs Snap will have.
pub const TABS: &[&str] = &["Style", "Frame", "Layers"];

/// The Snap screen placeholder.
#[derive(Debug, Clone, Default)]
pub struct SnapScreen;

impl Screen for SnapScreen {
    fn tool(&self) -> Tool {
        Tool::Snap
    }

    fn context(&self) -> Context {
        Context::Snap
    }

    fn title(&self, _cx: &mut Cx) -> String {
        "Snap".into()
    }

    fn stage(&mut self, ui: &mut Ui, cx: &mut Cx) {
        placeholder(ui, cx, "Snap stage");
    }

    fn tabs(&self) -> &'static [&'static str] {
        TABS
    }

    fn inspector(&mut self, ui: &mut Ui, cx: &mut Cx, _tab: usize) {
        placeholder(ui, cx, "Snap inspector");
    }
}
