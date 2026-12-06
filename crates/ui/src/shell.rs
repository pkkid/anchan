//! The shared Snap and Pick shell (docs/ux-guidelines.md §2).
//!
//! ```text
//! +-------------+--------------------------------------------------------------+
//! | [Snap|Pick|Ruler] [start actions]   Title / subtitle  [end] [⤡] [≡] [x]     |  header 48
//! +-------------+------+-------------------------------------------------------+
//! | tool grid   | rail |                     stage                             |
//! | inspector   |      |                                                       |
//! |  340 px     +------+-------------------------------------------------------+
//! |             | palette tray (Pick only)                                64 px |
//! +-------------+--------------------------------------------------------------+
//! ```
//!
//! The inspector is on the left. A screen whose tools belong in it ([`Screen::tool_grid`],
//! Snap) shows its rail items there as a grid of [`GRID_COLUMNS`] columns above the tabs;
//! otherwise they float over the stage's left edge as the rail.
//!
//! Under [`NARROW_BELOW`] points wide, the inspector becomes an overlay sidebar on the left
//! toggled by the "Inspector" header button, the tools float as the rail, and the tray shows
//! the active palette only. A screen without a
//! tray ([`Screen::has_tray`], Snap) gives its height to the stage. The shell draws the
//! layout, the switcher and the mini-window button ([`mode::button`]); a [`Screen`] fills each
//! slot.

use std::cell::RefCell;

use anchan_engine::Tool;
use anchan_ui_kit::Tokens;
use anchan_ui_kit::widgets::{
    Button, ButtonLayout, HeaderBar, Icon, Segmented, WindowButton, headerbar, on_fill, popover,
    window,
};
use egui::{
    Align, Area, CornerRadius, Frame, Id, Layout, Order, Pos2, Rect, ResizeDirection, Response,
    Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo,
};
use serde_json::json;

use crate::dispatch::Cx;
use crate::mode;
use crate::screen::{RailItem, Screen};

/// The inspector's width.
pub const INSPECTOR_WIDTH: f32 = 340.0;
/// The palette tray's height.
pub const TRAY_HEIGHT: f32 = 64.0;
/// Windows narrower than this use the narrow layout.
pub const NARROW_BELOW: f32 = 900.0;
/// A rail button's size, and the height of a tool grid button.
pub const RAIL_BUTTON: f32 = 40.0;
/// Columns of the inspector's tool grid.
pub const GRID_COLUMNS: usize = 6;

/// The tool switcher's segments, in order.
pub const SWITCHER: [(&str, Tool); 3] = [
    ("Snap", Tool::Snap),
    ("Pick", Tool::Pick),
    ("Ruler", Tool::Ruler),
];

/// Whether a window `width` points wide uses the narrow layout.
pub fn is_narrow(width: f32) -> bool {
    width < NARROW_BELOW
}

/// The shell's own view state: the open inspector tab of each tool, and whether the narrow
/// overlay inspector is open. Pure view state, so not a command (docs/architecture.md §3).
#[derive(Debug, Clone, Default)]
pub struct ShellState {
    tabs: Vec<(Tool, usize)>,
    /// The narrow layout's overlay inspector is open.
    pub inspector_open: bool,
}

impl ShellState {
    /// The open inspector tab of `tool` (0 until changed).
    pub fn tab(&self, tool: Tool) -> usize {
        self.tabs
            .iter()
            .find(|(t, _)| *t == tool)
            .map_or(0, |(_, i)| *i)
    }

    /// Opens tab `index` of `tool`'s inspector.
    pub fn set_tab(&mut self, tool: Tool, index: usize) {
        match self.tabs.iter_mut().find(|(t, _)| *t == tool) {
            Some(slot) => slot.1 = index,
            None => self.tabs.push((tool, index)),
        }
    }
}

/// What the user did to the window in the shell this frame. The app acts on it: it owns the
/// windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ShellOutput {
    /// A window button was clicked.
    pub window: Option<WindowButton>,
    /// A drag started on the header bar's background: move the window.
    pub drag: bool,
    /// The header bar's background was double-clicked: toggle maximized.
    pub toggle_maximize: bool,
    /// A press on the window's resize band: resize the window from this edge or corner.
    pub resize: Option<ResizeDirection>,
}

/// Draws `screen` in the shell over `rect` and reports what the user did to the window. The
/// shell is the whole window: it draws the window's rounded shape, its outline and its resize
/// edges ([`window`]).
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    cx: &mut Cx,
    screen: &mut dyn Screen,
    state: &mut ShellState,
    layout: &ButtonLayout,
) -> ShellOutput {
    let t = cx.tokens;
    let narrow = is_narrow(rect.width());
    let header_h = headerbar::metrics(&t).height;
    let header_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), header_h));
    let body = Rect::from_min_max(Pos2::new(rect.min.x, header_rect.max.y), rect.max);
    let rounded = window::is_rounded(ui.ctx());
    let r = window::radius(&t, rounded);
    window::background(ui.painter(), rect, &t, t.colors.window_bg, rounded);

    // Registered before the header's widgets, so they sit on top of it.
    let grab = ui.interact(
        header_rect,
        Id::unique("anchan-shell-header"),
        Sense::click_and_drag(),
    );
    let button = header(ui, header_rect, cx, screen, state, layout, narrow);
    let mut out = ShellOutput {
        window: button,
        drag: grab.drag_started(),
        toggle_maximize: grab.double_clicked(),
        resize: None,
    };

    let (main, inspector_rect) = if narrow {
        (body, None)
    } else {
        let split = (body.min.x + INSPECTOR_WIDTH).min(body.max.x);
        (
            Rect::from_min_max(Pos2::new(split, body.min.y), body.max),
            Some(Rect::from_min_max(body.min, Pos2::new(split, body.max.y))),
        )
    };
    let has_tray = screen.has_tray();
    let tray_top = if has_tray {
        (main.max.y - TRAY_HEIGHT).max(main.min.y)
    } else {
        main.max.y
    };
    let stage_rect = Rect::from_min_max(main.min, Pos2::new(main.max.x, tray_top));
    let tray_rect = Rect::from_min_max(Pos2::new(main.min.x, tray_top), main.max);
    let bottom_corners = CornerRadius {
        sw: if narrow { r } else { 0 },
        se: r,
        ..CornerRadius::ZERO
    };

    let in_grid = !narrow && screen.tool_grid();
    stage(
        ui,
        stage_rect,
        cx,
        screen,
        !in_grid,
        if has_tray {
            CornerRadius::ZERO
        } else {
            bottom_corners
        },
    );
    // After the stage, so a tab its input asks for shows in the same frame.
    let tool = screen.tool();
    if let Some(tab) = screen.take_tab(state.tab(tool)) {
        state.set_tab(tool, tab);
    }
    if has_tray {
        tray(ui, tray_rect, cx, screen, narrow, bottom_corners);
    }
    let bottom_left = CornerRadius {
        sw: r,
        ..CornerRadius::ZERO
    };
    match inspector_rect {
        Some(side) => {
            let painter = ui.painter();
            painter.rect_filled(side, bottom_left, t.colors.sidebar_bg);
            painter.vline(
                side.max.x - 0.5,
                side.y_range(),
                Stroke::new(1.0, t.colors.border),
            );
            let mut inner = ui.new_child(
                UiBuilder::new()
                    .max_rect(side.shrink(t.spacing.panel))
                    .layout(Layout::top_down(Align::Min)),
            );
            if in_grid {
                let items = screen.rail(cx);
                if let Some(index) = tool_grid(&mut inner, &t, &items) {
                    screen.rail_clicked(index, cx);
                }
            }
            inspector(&mut inner, cx, screen, state);
        }
        None if state.inspector_open => {
            let width = INSPECTOR_WIDTH.min(body.width());
            Area::new(Id::unique("anchan-shell-inspector"))
                .order(Order::Foreground)
                .fixed_pos(body.min)
                .show(ui.ctx(), |ui| {
                    // The shadow stops short of the bottom corner, which stays transparent
                    // when the window is rounded.
                    let panel =
                        Rect::from_min_max(body.min, Pos2::new(body.min.x + width, body.max.y));
                    let clip = Rect::from_min_max(
                        Pos2::new(rect.min.x, rect.min.y),
                        Pos2::new(rect.max.x, rect.max.y - f32::from(r)),
                    );
                    ui.painter()
                        .with_clip_rect(clip)
                        .add(t.shadows.large.as_shape(panel, bottom_left));
                    Frame::new()
                        .fill(t.colors.sidebar_bg)
                        .corner_radius(bottom_left)
                        .inner_margin(t.spacing.panel)
                        .show(ui, |ui| {
                            let inner = Vec2::new(
                                width - 2.0 * t.spacing.panel,
                                body.height() - 2.0 * t.spacing.panel,
                            );
                            ui.set_min_size(inner);
                            ui.set_max_size(inner);
                            inspector(ui, cx, screen, state);
                        });
                });
        }
        None => {}
    }
    window::border(ui.painter(), rect, &t, rounded);
    // Last, so the band sits over the content along the edges.
    out.resize = window::resize_edges(ui, rect);
    out
}

/// The header bar: the switcher and the screen's start actions, the title, then the main
/// menu, the screen's end actions, the narrow inspector toggle and the busy state.
fn header(
    ui: &mut Ui,
    rect: Rect,
    cx: &mut Cx,
    screen: &mut dyn Screen,
    state: &mut ShellState,
    layout: &ButtonLayout,
    narrow: bool,
) -> Option<WindowButton> {
    let t = cx.tokens;
    let radius = window::radius(&t, window::is_rounded(ui.ctx()));
    let mut bar = HeaderBar::new(&t, screen.title(cx))
        .button_layout(layout.clone())
        .top_radius(radius);
    if let Some(sub) = screen.subtitle(cx) {
        bar = bar.subtitle(sub);
    }
    let mut header_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    // Both sides need the context and the screen; HeaderBar runs them one after the other.
    let shared = RefCell::new((cx, screen, state));
    let out = bar.show(
        &mut header_ui,
        |ui| {
            let mut guard = shared.borrow_mut();
            let (cx, screen, _) = &mut *guard;
            switcher(ui, cx, screen.tool());
            screen.header_start(ui, cx);
        },
        |ui| {
            let mut guard = shared.borrow_mut();
            let (cx, screen, state) = &mut *guard;
            let menu = ui.add(Button::icon(&t, Icon::Menu, "Main menu"));
            let quit = popover(&t, &menu, |m| {
                if screen.menu(m, cx) {
                    m.separator();
                }
                m.item("Quit", Some("Ctrl+Q")).clicked()
            });
            if quit == Some(true) {
                let _ = cx.run("app.quit", json!({}));
            }
            let _ = mode::button(ui, cx, screen.tool());
            screen.header_end(ui, cx);
            if narrow
                && ui
                    .add(Button::new(&t, "Inspector").selected(state.inspector_open))
                    .clicked()
            {
                state.inspector_open = !state.inspector_open;
            }
            if let Some(label) = cx.busy_shown().map(str::to_owned) {
                ui.add(egui::Spinner::new());
                ui.label(format!("{label}…"));
            }
        },
    );
    out.window
}

/// The Snap, Pick and Ruler switcher. Choosing a segment runs `app.open` for its tool; the
/// shown segment always follows the current screen.
fn switcher(ui: &mut Ui, cx: &mut Cx, current: Tool) {
    let t = cx.tokens;
    let labels = SWITCHER.map(|(label, _)| label);
    let mut selected = SWITCHER
        .iter()
        .position(|(_, tool)| *tool == current)
        .unwrap_or(0);
    if ui
        .add(Segmented::new(
            &t,
            "anchan-tool-switcher",
            &mut selected,
            &labels,
        ))
        .changed()
        && let Some((_, tool)) = SWITCHER.get(selected)
    {
        let _ = cx.run("app.open", json!({ "tool": tool }));
    }
}

/// The stage in the view color, with generous margins, and (when `with_rail`) the floating
/// rail over its left edge.
fn stage(
    ui: &mut Ui,
    rect: Rect,
    cx: &mut Cx,
    screen: &mut dyn Screen,
    with_rail: bool,
    corners: CornerRadius,
) {
    let t = cx.tokens;
    ui.painter().rect_filled(rect, corners, t.colors.view_bg);
    let margin = 2.0 * t.spacing.panel;
    let mut inner = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink(margin))
            .layout(Layout::top_down(Align::Min)),
    );
    inner.set_clip_rect(rect);
    screen.stage(&mut inner, cx);

    if !with_rail {
        return;
    }
    let items = screen.rail(cx);
    if let Some(index) = rail(ui, rect, &t, &items) {
        screen.rail_clicked(index, cx);
    }
}

/// The floating rail pill, vertically centered on the stage's left edge. Returns the index of
/// the clicked item.
fn rail(ui: &mut Ui, stage: Rect, t: &Tokens, items: &[RailItem]) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    let g = t.spacing.grid;
    let pad = g;
    let sep = 2.0 * g + 1.0;
    let seps = items.iter().filter(|i| i.separator_before).count() as f32;
    let height = items.len() as f32 * RAIL_BUTTON + seps * sep + 2.0 * pad;
    let width = RAIL_BUTTON + 2.0 * pad;
    let pill = Rect::from_min_size(
        Pos2::new(stage.min.x + 3.0 * g, stage.center().y - height / 2.0),
        Vec2::new(width, height),
    );
    let painter = ui.painter().with_clip_rect(stage);
    painter.add(t.shadows.small.as_shape(pill, t.radii.window));
    painter.rect(
        pill,
        t.radii.window,
        t.colors.popover_bg,
        Stroke::new(1.0, t.colors.border),
        StrokeKind::Inside,
    );
    let mut y = pill.min.y + pad;
    let mut clicked = None;
    for (i, item) in items.iter().enumerate() {
        if item.separator_before {
            painter.hline(
                (pill.min.x + 2.0 * g)..=(pill.max.x - 2.0 * g),
                y + g,
                Stroke::new(1.0, t.colors.border),
            );
            y += sep;
        }
        let r = Rect::from_min_size(Pos2::new(pill.min.x + pad, y), Vec2::splat(RAIL_BUTTON));
        if rail_button(ui, t, item, r).clicked() {
            clicked = Some(i);
        }
        y += RAIL_BUTTON;
    }
    clicked
}

/// The rail items as a grid of [`GRID_COLUMNS`] equal buttons across the inspector, then a
/// rule. Separators are dropped: the rows already group the tools. Returns the index of the
/// clicked item.
fn tool_grid(ui: &mut Ui, t: &Tokens, items: &[RailItem]) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    let g = t.spacing.grid;
    let rows = items.len().div_ceil(GRID_COLUMNS);
    let width = ui.available_width();
    let cell = (width - (GRID_COLUMNS - 1) as f32 * g) / GRID_COLUMNS as f32;
    let height = rows as f32 * RAIL_BUTTON + (rows - 1) as f32 * g;
    let (area, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let mut clicked = None;
    for (i, item) in items.iter().enumerate() {
        let (row, col) = (i / GRID_COLUMNS, i % GRID_COLUMNS);
        let min = area.min + Vec2::new(col as f32 * (cell + g), row as f32 * (RAIL_BUTTON + g));
        let r = Rect::from_min_size(min, Vec2::new(cell, RAIL_BUTTON));
        if rail_button(ui, t, item, r).clicked() {
            clicked = Some(i);
        }
    }
    ui.add_space(t.spacing.panel / 2.0);
    let y = ui.cursor().min.y;
    ui.painter()
        .hline(area.x_range(), y + 0.5, Stroke::new(1.0, t.colors.border));
    ui.add_space(t.spacing.panel / 2.0 + 1.0);
    clicked
}

fn rail_button(ui: &mut Ui, t: &Tokens, item: &RailItem, rect: Rect) -> Response {
    let c = &t.colors;
    let response = ui.interact(rect, Id::unique(("anchan-rail", item.name)), Sense::click());
    let radius = CornerRadius::same(t.radii.button);
    let painter = ui.painter();
    let fg = if item.active {
        painter.rect_filled(rect, radius, c.accent_bg);
        on_fill(t)
    } else {
        if response.is_pointer_button_down_on() {
            painter.rect_filled(rect, radius, c.fg.gamma_multiply(0.16));
        } else if response.hovered() {
            painter.rect_filled(rect, radius, c.fg.gamma_multiply(0.07));
        }
        c.fg
    };
    item.icon.paint(painter, rect, fg);
    let name = item.name;
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, item.active, name));
    let tip = match item.key {
        Some(key) => format!("{name}  {key}"),
        None => name.to_string(),
    };
    response.on_hover_text(tip)
}

/// The palette tray strip under the stage.
fn tray(
    ui: &mut Ui,
    rect: Rect,
    cx: &mut Cx,
    screen: &mut dyn Screen,
    compact: bool,
    corners: CornerRadius,
) {
    let t = cx.tokens;
    let painter = ui.painter();
    painter.rect_filled(rect, corners, t.colors.headerbar_bg);
    painter.hline(
        rect.x_range(),
        rect.min.y + 0.5,
        Stroke::new(1.0, t.colors.border),
    );
    let mut inner = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(3.0 * t.spacing.grid, 2.0 * t.spacing.grid)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    inner.set_clip_rect(rect);
    screen.tray(&mut inner, cx, compact);
}

/// The inspector: the tab row, then the open tab's content in a scroll area.
fn inspector(ui: &mut Ui, cx: &mut Cx, screen: &mut dyn Screen, state: &mut ShellState) {
    let t = cx.tokens;
    let tool = screen.tool();
    let tabs = screen.tabs();
    let mut tab = state.tab(tool).min(tabs.len().saturating_sub(1));
    if !tabs.is_empty() {
        if ui
            .add(Segmented::new(&t, ("anchan-inspector-tabs", tool), &mut tab, tabs).expand())
            .changed()
        {
            state.set_tab(tool, tab);
        }
        ui.add_space(t.spacing.panel);
    }
    ScrollArea::vertical()
        .id_salt(("anchan-inspector", tool))
        .auto_shrink([false, false])
        .show(ui, |ui| screen.inspector(ui, cx, tab));
}
