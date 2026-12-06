//! The [`Screen`] trait: what a tool puts into the shared shell (docs/ux-guidelines.md §2).
//!
//! The shell ([`crate::shell`]) owns the layout: the header bar with the tool switcher, the
//! floating rail (or the inspector's tool grid), the stage, the inspector with its tab row,
//! and the palette tray. A screen only fills those slots, so the Pick and Snap screens grow
//! without touching the shell. Every slot gets a [`Cx`], whose only way to change anything is
//! [`Cx::run`].

use anchan_engine::{Context, Tool};
use anchan_ui_kit::widgets::{Icon, Menu};
use egui::Ui;

use crate::dispatch::Cx;

/// One button of the floating rail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RailItem {
    /// The accessible name and tooltip ("Palettes").
    pub name: &'static str,
    /// What the button shows.
    pub icon: Icon,
    /// The key shown in the tooltip, if the tool has one.
    pub key: Option<&'static str>,
    /// Drawn with the accent fill.
    pub active: bool,
    /// Draws a separator above this item (between drawing and utility tools).
    pub separator_before: bool,
}

/// A tool's content in the shared shell. Only [`Screen::stage`] and [`Screen::inspector`]
/// are required; the rest default to empty.
pub trait Screen {
    /// The tool this screen is, for the switcher.
    fn tool(&self) -> Tool;

    /// The keymap context while this screen has focus.
    fn context(&self) -> Context;

    /// The header title, such as the color name or the file name.
    fn title(&self, cx: &mut Cx) -> String;

    /// The header subtitle, such as the palette or the image size.
    fn subtitle(&self, _cx: &mut Cx) -> Option<String> {
        None
    }

    /// Tool actions after the switcher (left to right), such as "Pick color".
    fn header_start(&mut self, _ui: &mut Ui, _cx: &mut Cx) {}

    /// Actions before the main menu (laid out right to left), such as the pin.
    fn header_end(&mut self, _ui: &mut Ui, _cx: &mut Cx) {}

    /// The tool's own items at the top of the main menu, above Quit. Returns whether it added
    /// any (a separator then follows).
    fn menu(&mut self, _m: &mut Menu<'_, '_>, _cx: &mut Cx) -> bool {
        false
    }

    /// The rail buttons, top to bottom. No items means no rail.
    fn rail(&self, _cx: &mut Cx) -> Vec<RailItem> {
        Vec::new()
    }

    /// Whether the wide layout shows the rail items as a grid at the top of the inspector
    /// instead of the floating rail (Snap's tools). The narrow layout always floats them.
    fn tool_grid(&self) -> bool {
        false
    }

    /// The rail button at `index` was clicked.
    fn rail_clicked(&mut self, _index: usize, _cx: &mut Cx) {}

    /// The stage: the work area.
    fn stage(&mut self, ui: &mut Ui, cx: &mut Cx);

    /// The inspector's tab labels. Empty means no tab row.
    fn tabs(&self) -> &'static [&'static str];

    /// The inspector content of tab `tab` (an index into [`Screen::tabs`]).
    fn inspector(&mut self, ui: &mut Ui, cx: &mut Cx, tab: usize);

    /// A tab the screen wants open instead of `current`, such as Snap's Style after a click on
    /// the stage selects a shape. Polled every frame after the stage and before the inspector; `Some` once.
    fn take_tab(&mut self, _current: usize) -> Option<usize> {
        None
    }

    /// The window's close button (or the compositor) asked to close it. Returns true to close
    /// now; false keeps it open, for a screen that asks first and closes later through
    /// [`Screen::take_close`].
    fn close_requested(&mut self, _cx: &mut Cx) -> bool {
        true
    }

    /// Whether a close this screen held back may go ahead now. Polled every frame; true once.
    fn take_close(&mut self) -> bool {
        false
    }

    /// Whether the shell shows the palette tray under the stage. Snap does not: its colors,
    /// palettes included, are in the inspector.
    fn has_tray(&self) -> bool {
        true
    }

    /// The palette tray. `compact` is the narrow layout: the active palette only.
    fn tray(&mut self, ui: &mut Ui, cx: &mut Cx, compact: bool) {
        crate::palette_tray::show(ui, cx, compact, self.tool());
    }
}
