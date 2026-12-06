//! The mini picker (docs/ux-guidelines.md §3): Pick's mini window, 360 × 556, with its own
//! header (the full-window button, Adjust and Palettes tabs, title, menu and close).
//!
//! The app draws it in the main window, in place of the shell, while `pick.mode` is mini, and
//! calls [`show`] each frame with the window's whole area. Its keys resolve in the `pick`
//! context.
//!
//! - [`adjust`]: the swatch, the value row, the sliders and the active palette strip.
//! - [`palettes`]: search and new, the active palette as a grid, the others as strips, Import
//!   and Export.
//! - [`menu`]: the context menu (right-click on the window, or the header's menu button) and
//!   the swatch menu (right-click on a palette color).
//!
//! Everything the window shows comes from queries and every change goes through `cx.run`. The
//! tab, the shown model and format, Always on Top and Show Opacity are view state, kept in
//! [`MiniState`]. Always on Top is a window level request, which GNOME on Wayland ignores, so
//! the menu offers it only off Wayland ([`MiniState::level_ignored`]).

pub mod adjust;
pub mod menu;
pub mod palettes;

use anchan_ui_kit::widgets::{
    Button, ButtonLayout, HeaderBar, Icon, Segmented, headerbar, menu as kit_menu, window,
};
use egui::{
    Align, Layout, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2, ViewportCommand, WindowLevel,
};

use serde_json::json;

use crate::dispatch::{Cx, Ticket};
use crate::mode;
use crate::shell::ShellOutput;

/// The window's size in points.
pub const SIZE: Vec2 = Vec2::new(360.0, 556.0);

/// The tabs, in order: their accessible names and tooltips.
pub const TABS: &[&str] = &["Adjust", "Palettes"];
/// The tabs' icons, in [`TABS`] order.
pub const TAB_ICONS: &[Icon] = &[Icon::Adjust, Icon::Palettes];

/// The accessible name of the header's menu button.
pub const MENU_NAME: &str = "Main menu";

/// A palette color the swatch menu acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwatchTarget {
    /// The palette's name.
    pub palette: String,
    /// The color's index in the palette.
    pub index: usize,
    /// The color's hex.
    pub hex: String,
    /// The palette is "Recent colors": its colors can only be removed or moved out.
    pub recent: bool,
}

/// A palette color being renamed in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rename {
    /// The color renamed.
    pub target: SwatchTarget,
    /// The name being typed.
    pub text: String,
}

/// The mini picker's view state.
#[derive(Debug, Clone)]
pub struct MiniState {
    /// The open tab.
    pub tab: usize,
    /// Always on Top is on.
    pub on_top: bool,
    /// The desktop ignores the window level a client asks for (Wayland), so the menu leaves
    /// Always on Top out. The app sets it from the root window's handle.
    pub level_ignored: bool,
    /// The alpha slider shows (Show Opacity).
    pub show_opacity: bool,
    /// The format the value entry writes the color in (Color Format), a `pick.format` id.
    pub format: String,
    /// The index into [`crate::pick::adjust::MODELS`] the sliders show; the session's model
    /// until the dropdown changes it.
    pub model: Option<usize>,
    /// The value entry's text being typed, while it has focus.
    pub draft: Option<String>,
    /// Slider drags started so far, for a fresh coalesce key per drag.
    pub drags: u64,
    /// A slider drag is in progress.
    pub dragging: bool,
    /// The Palettes tab's search text.
    pub search: String,
    /// Palettes whose card is not in its default state (the active one starts expanded, the
    /// others collapsed).
    pub toggled: Vec<String>,
    /// A palette color being renamed.
    pub rename: Option<Rename>,
    /// The palette color clicked last on the Palettes tab; Delete removes it.
    pub selected: Option<SwatchTarget>,
    /// A palette being renamed: its name and the name being typed.
    pub palette_rename: Option<(String, String)>,
    /// The palette whose card is being dragged to a new place.
    pub drag: Option<String>,
    /// The palette color being dragged to a new place, in its palette or another.
    pub color_drag: Option<SwatchTarget>,
    /// The Adjust tab's strip shows "Recent colors" rather than the active palette (which
    /// Recent colors can never be).
    pub strip_recent: bool,
    /// The file chooser of an import, while it is open.
    pub import: Option<Ticket>,
    /// The file chooser of an export and the palette exported, while it is open.
    pub export: Option<(Ticket, String)>,
    /// The root pass the window was last drawn in, to tell a reopened window.
    pub last_pass: Option<u64>,
}

impl Default for MiniState {
    fn default() -> MiniState {
        MiniState {
            tab: 0,
            on_top: false,
            level_ignored: false,
            show_opacity: true,
            format: "hex".into(),
            model: None,
            draft: None,
            drags: 0,
            dragging: false,
            search: String::new(),
            toggled: Vec::new(),
            rename: None,
            selected: None,
            palette_rename: None,
            drag: None,
            color_drag: None,
            strip_recent: false,
            import: None,
            export: None,
            last_pass: None,
        }
    }
}

/// Draws the mini picker over `rect` and reports what the user did to the window: a window
/// button, or a drag on the header that moves it.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    cx: &mut Cx,
    state: &mut MiniState,
    layout: &ButtonLayout,
) -> ShellOutput {
    let t = cx.tokens;
    palettes::collect_files(cx, state);
    // A new viewport starts at the normal level: a window reopened while pinned asks again.
    let pass = ui.ctx().cumulative_pass_nr_for(egui::ViewportId::ROOT);
    let drawn_before = state
        .last_pass
        .is_some_and(|last| last == pass || last + 1 == pass);
    state.last_pass = Some(pass);
    if state.on_top && !state.level_ignored && !drawn_before {
        set_on_top(ui, state, true);
    }
    let rounded = window::is_rounded(ui.ctx());
    window::background(ui.painter(), rect, &t, t.colors.window_bg, rounded);
    let header_h = headerbar::metrics(&t).height;
    let body = Rect::from_min_max(rect.min + Vec2::new(0.0, header_h), rect.max);
    // The whole window, header included, takes the right-click for the context menu;
    // everything drawn after it sits on top and keeps its own clicks.
    let background = ui.interact(rect, ui.scope_id().with("anchan-mini-body"), Sense::click());
    let header_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), header_h));
    let grab = mode::header_grab(ui, header_rect, "anchan-mini-header");

    let mut header = ui.new_child(
        UiBuilder::new()
            .max_rect(header_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    let title = match state.tab {
        1 => "Palettes",
        _ => "Pick",
    };
    let shown = state.tab;
    let mut tab = shown;
    let mut expand = false;
    let out = HeaderBar::new(&t, title)
        .button_layout(layout.clone())
        .top_radius(window::radius(&t, rounded))
        .show(
            &mut header,
            |ui| {
                expand = ui
                    .add(Button::icon(&t, Icon::Expand, mode::TO_FULL).flat())
                    .clicked();
                let tabs = Segmented::new(&t, "anchan-mini-tabs", &mut tab, TABS).icons(TAB_ICONS);
                let _ = ui.add(tabs);
            },
            |ui| {
                let button = ui.add(Button::icon(&t, Icon::Menu, MENU_NAME).flat());
                let _ = kit_menu::popover(&t, &button, |m| menu::context(m, cx, state));
            },
        );
    if tab != shown {
        state.tab = tab;
    }
    if expand {
        let _ = cx.run("app.mode", json!({ "tool": "pick", "mode": "full" }));
    }

    let mut inner = ui.new_child(
        UiBuilder::new()
            .max_rect(body.shrink2(Vec2::new(t.spacing.panel, 3.0 * t.spacing.grid)))
            .layout(Layout::top_down(Align::Min)),
    );
    match state.tab {
        1 => palettes::show(&mut inner, cx, state),
        _ => adjust::show(&mut inner, cx, state),
    }
    let _ = kit_menu::context(&t, &background, |m| menu::context(m, cx, state));
    let _ = kit_menu::context(&t, &grab, |m| menu::context(m, cx, state));
    // Fixed size: an outline, and no resize edges.
    window::border(ui.painter(), rect, &t, rounded);
    ShellOutput {
        window: out.window,
        drag: grab.drag_started(),
        toggle_maximize: false,
        resize: None,
    }
}

/// Turns Always on Top on or off. The window level is a request to the compositor, which GNOME
/// on Wayland ignores ([`MiniState::level_ignored`]).
pub fn set_on_top(ui: &Ui, state: &mut MiniState, on: bool) {
    state.on_top = on;
    let level = if on {
        WindowLevel::AlwaysOnTop
    } else {
        WindowLevel::Normal
    };
    ui.ctx()
        .send_viewport_cmd(ViewportCommand::WindowLevel(level));
}

/// A magnifier.
pub(crate) fn paint_search(ui: &Ui, c: Pos2, color: egui::Color32) {
    let stroke = Stroke::new(1.5, color);
    let painter = ui.painter();
    painter.circle_stroke(c + Vec2::new(-1.5, -1.5), 4.5, stroke);
    painter.line_segment([c + Vec2::new(2.0, 2.0), c + Vec2::new(5.5, 5.5)], stroke);
}
