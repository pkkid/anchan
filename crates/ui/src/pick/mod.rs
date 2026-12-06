//! The Pick screen in the shared shell: "Pick color" (`pick.eyedropper`), Undo and Redo in
//! the header, Show Magnifier in the main menu ([`magnifier_item`]), a rail switching the stage between the editor and the palettes library, and the
//! Adjust and Formats inspector tabs (Mix stays hidden until product.md §7 question 3).
//!
//! Each slot has its own module, drawn with `show(ui, cx)`: [`stage`] (the editor stage),
//! [`library`] (the palettes library), [`adjust`] and [`formats`] (the inspector tabs).

pub mod adjust;
pub mod formats;
pub mod library;
pub mod stage;

use anchan_engine::{Context, Tool};
use anchan_ui_kit::widgets::{Button, Icon, Menu};
use egui::Ui;
use serde_json::{Value, json};

use crate::dispatch::Cx;
use crate::palette_tray;
use crate::screen::{RailItem, Screen};

/// The menu item that turns the eyedropper's magnifier on or off.
pub const SHOW_MAGNIFIER: &str = "Show Magnifier";
/// The setting it changes: on, the eyedropper shows Anchan's magnifier over a frozen
/// screenshot; off, it uses the desktop's own picker (`pick.eyedropper`).
pub const MAGNIFIER_KEY: &str = "pick.magnifier";

/// Whether the eyedropper shows the magnifier ([`MAGNIFIER_KEY`], on when unreadable).
pub fn magnifier_on(cx: &mut Cx) -> bool {
    cx.query("settings.get", json!({ "key": MAGNIFIER_KEY }))
        .ok()
        .and_then(|v| v.get("value").and_then(Value::as_bool))
        .unwrap_or(true)
}

/// The Show Magnifier check item: `settings.set` on [`MAGNIFIER_KEY`].
pub fn magnifier_item(m: &mut Menu<'_, '_>, cx: &mut Cx) {
    let mut on = magnifier_on(cx);
    if m.check(SHOW_MAGNIFIER, &mut on, None).clicked() {
        let _ = cx.run("settings.set", json!({ "key": MAGNIFIER_KEY, "value": on }));
    }
}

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
        stage::text_of(&state, "name")
            .or_else(|| stage::text_of(&state, "hex"))
            .unwrap_or("Pick")
            .to_owned()
    }

    /// The color's hex.
    fn subtitle(&self, cx: &mut Cx) -> Option<String> {
        palette_tray::current_hex(cx)
    }

    fn header_start(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let t = cx.tokens;
        if ui.add(Button::new(&t, "Pick color").accent()).clicked() {
            let _ = cx.run("pick.eyedropper", json!({}));
        }
        let undo = cx.enabled("pick.undo");
        let redo = cx.enabled("pick.redo");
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

    fn menu(&mut self, m: &mut Menu<'_, '_>, cx: &mut Cx) -> bool {
        magnifier_item(m, cx);
        true
    }

    fn inspector(&mut self, ui: &mut Ui, cx: &mut Cx, tab: usize) {
        match tab {
            1 => formats::show(ui, cx),
            _ => adjust::show(ui, cx),
        }
    }
}
