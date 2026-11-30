//! The Pick screen in the shared shell: "Pick color" (`pick.loupe.open`), Undo and Redo in
//! the header, a rail switching the stage between the editor and the palettes library, and the
//! Adjust and Formats inspector tabs (Mix stays hidden until product.md §7 question 3).
//!
//! Each slot calls one stub module, so the Pick stories fill their own file:
//! [`stage`] (the editor stage), [`library`] (the palettes library), [`adjust`] and
//! [`formats`] (the inspector tabs). Each exposes `pub fn show(ui: &mut Ui, cx: &mut Cx)`.

pub mod adjust;
pub mod formats;
pub mod library;
pub mod stage;

use egui::Ui;
use serde_json::json;
use shade_engine::{Context, Tool};
use shade_ui_kit::widgets::{Button, Icon};

use crate::dispatch::Cx;
use crate::screen::{RailItem, Screen};

/// What the Pick stage shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PickView {
    /// The color editor.
    #[default]
    Editor,
    /// The palettes library.
    Library,
}

/// The inspector tabs, in order. Mix joins when its story lands.
pub const TABS: &[&str] = &["Adjust", "Formats"];

/// The Pick screen.
#[derive(Debug, Clone, Default)]
pub struct PickScreen {
    /// What the stage shows (view state).
    pub view: PickView,
}

impl Screen for PickScreen {
    fn tool(&self) -> Tool {
        Tool::Pick
    }

    fn context(&self) -> Context {
        match self.view {
            PickView::Editor => Context::Pick,
            PickView::Library => Context::Palettes,
        }
    }

    /// The color's name, or its hex when it has none.
    fn title(&self, cx: &mut Cx) -> String {
        let state = cx.query("pick.get", json!({})).unwrap_or_default();
        let text = |k: &str| state.get(k).and_then(|v| v.as_str()).map(str::to_owned);
        text("name")
            .or_else(|| text("hex"))
            .unwrap_or_else(|| "Pick".into())
    }

    fn subtitle(&self, cx: &mut Cx) -> Option<String> {
        let state = cx.query("pick.get", json!({})).ok()?;
        state.get("hex").and_then(|v| v.as_str()).map(str::to_owned)
    }

    fn header_start(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let t = cx.tokens;
        if ui.add(Button::new(&t, "Pick color").accent()).clicked() {
            let _ = cx.run("pick.loupe.open", json!({}));
        }
        let undo = history_enabled(cx, "pick.undo");
        let redo = history_enabled(cx, "pick.redo");
        if ui
            .add_enabled(undo, Button::new(&t, "Undo").flat().shortcut("Ctrl+Z"))
            .clicked()
        {
            let _ = cx.run("pick.undo", json!({}));
        }
        if ui
            .add_enabled(
                redo,
                Button::new(&t, "Redo").flat().shortcut("Ctrl+Shift+Z"),
            )
            .clicked()
        {
            let _ = cx.run("pick.redo", json!({}));
        }
    }

    fn rail(&self, _cx: &mut Cx) -> Vec<RailItem> {
        vec![
            RailItem {
                name: "Editor",
                icon: Icon::Adjust,
                key: None,
                active: self.view == PickView::Editor,
                separator_before: false,
            },
            RailItem {
                name: "Palettes",
                icon: Icon::Palettes,
                key: None,
                active: self.view == PickView::Library,
                separator_before: false,
            },
        ]
    }

    fn rail_clicked(&mut self, index: usize, _cx: &mut Cx) {
        self.view = match index {
            1 => PickView::Library,
            _ => PickView::Editor,
        };
    }

    fn stage(&mut self, ui: &mut Ui, cx: &mut Cx) {
        match self.view {
            PickView::Editor => stage::show(ui, cx),
            PickView::Library => library::show(ui, cx),
        }
    }

    fn tabs(&self) -> &'static [&'static str] {
        TABS
    }

    fn inspector(&mut self, ui: &mut Ui, cx: &mut Cx, tab: usize) {
        match tab {
            1 => formats::show(ui, cx),
            _ => adjust::show(ui, cx),
        }
    }
}

/// Whether `id` can run now, by its spec's `enabled` check.
fn history_enabled(cx: &Cx, id: &str) -> bool {
    cx.session()
        .registry()
        .get(id)
        .is_some_and(|spec| (spec.enabled)(cx.session(), &json!({})).is_ok())
}
