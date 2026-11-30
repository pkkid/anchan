//! The mini picker window (docs/ux-guidelines.md §3): a compact Pick, 360 × 556, with its own
//! header (Adjust and Palettes tabs, title, pin, menu and close).
//!
//! The app opens it as its own viewport for `app.open { tool: "pick-mini" }` and calls [`show`]
//! each frame with the window's whole area. Its keys resolve in the `pick` context.
//!
//! - [`adjust`]: the swatch, the value row, the sliders and the active palette strip.
//! - [`palettes`]: search and new, the active palette as a grid, the others as strips, Import
//!   and Export.
//! - [`menu`]: the context menu (right-click on the window, or the header's menu button) and
//!   the swatch menu (right-click on a palette color).
//!
//! Everything the window shows comes from queries and every change goes through `cx.run`. The
//! tab, the shown model and format, Always on Top and Show Opacity are view state, kept in
//! [`MiniState`].

pub mod adjust;
pub mod menu;
pub mod palettes;

use egui::{
    Align, CornerRadius, Layout, Pos2, Rect, Response, Role, Sense, Shape, Stroke, Ui, UiBuilder,
    Vec2, ViewportCommand, WidgetInfo, WindowLevel,
};
use serde_json::{Value, json};
use shade_ui_kit::Tokens;
use shade_ui_kit::widgets::{
    Button, ButtonLayout, HeaderBar, Icon, Segmented, WindowButton, headerbar, menu as kit_menu,
    window,
};

use crate::dispatch::{Cx, Run, Ticket};

/// The window's size in points.
pub const SIZE: Vec2 = Vec2::new(360.0, 556.0);

/// The tabs, in order.
pub const TABS: &[&str] = &["Adjust", "Palettes"];

/// The accessible name of the header's pin button (Always on Top).
pub const PIN_NAME: &str = "Pin window";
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
    /// Always on Top is on (the pin).
    pub on_top: bool,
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
            show_opacity: true,
            format: "hex".into(),
            model: None,
            draft: None,
            drags: 0,
            dragging: false,
            search: String::new(),
            toggled: Vec::new(),
            rename: None,
            import: None,
            export: None,
            last_pass: None,
        }
    }
}

/// Draws the mini picker over `rect`. Returns the window button clicked, if any.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    cx: &mut Cx,
    state: &mut MiniState,
    layout: &ButtonLayout,
) -> Option<WindowButton> {
    let t = cx.tokens;
    palettes::collect_files(cx, state);
    // A new viewport starts at the normal level: a window reopened while pinned asks again.
    let pass = ui.ctx().cumulative_pass_nr_for(egui::ViewportId::ROOT);
    let drawn_before = state
        .last_pass
        .is_some_and(|last| last == pass || last + 1 == pass);
    state.last_pass = Some(pass);
    if state.on_top && !drawn_before {
        set_on_top(ui, state, true);
    }
    let rounded = window::is_rounded(ui.ctx());
    window::background(ui.painter(), rect, &t, t.colors.window_bg, rounded);
    let header_h = headerbar::metrics(&t).height;
    let body = Rect::from_min_max(rect.min + Vec2::new(0.0, header_h), rect.max);
    // The whole window, header included, takes the right-click for the context menu;
    // everything drawn after it sits on top and keeps its own clicks.
    let background = ui.interact(rect, ui.scope_id().with("shade-mini-body"), Sense::click());

    let mut header = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(
                rect.min,
                Vec2::new(rect.width(), header_h),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    let title = match state.tab {
        1 => "Palettes",
        _ => "Pick",
    };
    let shown = state.tab;
    let mut tab = shown;
    let out = HeaderBar::new(&t, title)
        .button_layout(layout.clone())
        .top_radius(window::radius(&t, rounded))
        .show(
            &mut header,
            |ui| {
                let _ = ui.add(Segmented::new(&t, "shade-mini-tabs", &mut tab, TABS));
            },
            |ui| {
                let button = ui.add(Button::icon(&t, Icon::Menu, MENU_NAME).flat());
                let _ = kit_menu::popover(&t, &button, |m| menu::context(m, cx, state));
                if pin(ui, &t, state.on_top).clicked() {
                    set_on_top(ui, state, !state.on_top);
                }
            },
        );
    if tab != shown {
        state.tab = tab;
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
    // Fixed size: an outline, and no resize edges.
    window::border(ui.painter(), rect, &t, rounded);
    out.window
}

/// Turns Always on Top on or off. The window level is a request to the compositor: GNOME on
/// Wayland ignores it, so the context menu says how to do it there instead.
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

/// The header's pin button: flat, raised while Always on Top is on.
fn pin(ui: &mut Ui, t: &Tokens, on: bool) -> Response {
    let size = Vec2::splat(t.spacing.control);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    let radius = CornerRadius::same(t.radii.button);
    if on {
        painter.rect_filled(rect, radius, t.colors.fg.gamma_multiply(0.15));
    } else if response.hovered() {
        painter.rect_filled(rect, radius, t.colors.fg.gamma_multiply(0.08));
    }
    paint_pin(ui, rect.center(), t.colors.fg);
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(2.0, t.colors.accent_fg.gamma_multiply(0.5)),
            egui::StrokeKind::Outside,
        );
    }
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, PIN_NAME));
    response.on_hover_text("Always on Top")
}

/// A push pin: a head, a collar and a needle.
fn paint_pin(ui: &Ui, c: Pos2, color: egui::Color32) {
    let p = |x: f32, y: f32| c + Vec2::new(x, y);
    let stroke = Stroke::new(1.5, color);
    let painter = ui.painter();
    painter.add(Shape::convex_polygon(
        vec![p(-3.0, -7.0), p(3.0, -7.0), p(3.0, -1.0), p(-3.0, -1.0)],
        color,
        Stroke::NONE,
    ));
    painter.line_segment([p(-6.0, 0.5), p(6.0, 0.5)], stroke);
    painter.line_segment([p(0.0, 0.5), p(0.0, 7.5)], stroke);
}

/// An eyedropper: a tilted barrel with a bulb at the top right.
pub(crate) fn paint_eyedropper(ui: &Ui, c: Pos2, color: egui::Color32) {
    let p = |x: f32, y: f32| c + Vec2::new(x, y);
    let stroke = Stroke::new(1.6, color);
    let painter = ui.painter();
    painter.line_segment([p(-6.0, 6.0), p(2.0, -2.0)], stroke);
    painter.line_segment([p(-6.0, 6.0), p(-7.0, 7.0)], stroke);
    painter.line_segment([p(-1.0, -5.0), p(5.0, 1.0)], stroke);
    painter.circle_filled(p(3.5, -3.5), 3.2, color);
}

/// A magnifier.
pub(crate) fn paint_search(ui: &Ui, c: Pos2, color: egui::Color32) {
    let stroke = Stroke::new(1.5, color);
    let painter = ui.painter();
    painter.circle_stroke(c + Vec2::new(-1.5, -1.5), 4.5, stroke);
    painter.line_segment([c + Vec2::new(2.0, 2.0), c + Vec2::new(5.5, 5.5)], stroke);
}

/// A palette: a round board with a thumb hole.
pub(crate) fn paint_palette(ui: &Ui, c: Pos2, color: egui::Color32) {
    let painter = ui.painter();
    painter.circle_stroke(c, 6.5, Stroke::new(1.5, color));
    painter.circle_filled(c + Vec2::new(2.5, 2.5), 1.8, color);
    painter.circle_filled(c + Vec2::new(-2.5, -2.0), 1.2, color);
}

/// Runs a command, and returns its result when it ran at once and succeeded.
pub(crate) fn run(cx: &mut Cx, id: &str, params: Value) -> Option<Value> {
    match cx.run(id, params) {
        Run::Done(v) => Some(v),
        _ => None,
    }
}

/// Every palette as `palette.list` gives it, with `query` when not empty.
pub(crate) fn palette_list(cx: &mut Cx, query: &str) -> Value {
    let params = if query.trim().is_empty() {
        json!({})
    } else {
        json!({ "query": query.trim() })
    };
    cx.query("palette.list", params).unwrap_or_default()
}

/// The name of the active palette in a `palette.list` result.
pub(crate) fn active_name(list: &Value) -> Option<String> {
    list.get("palettes")?
        .as_array()?
        .iter()
        .find(|p| p.get("active").and_then(Value::as_bool) == Some(true))?
        .get("name")?
        .as_str()
        .map(str::to_owned)
}

/// Whether `id` can run now, by its spec's `enabled` check.
pub(crate) fn enabled(cx: &Cx, id: &str) -> bool {
    cx.session()
        .registry()
        .get(id)
        .is_some_and(|spec| (spec.enabled)(cx.session(), &json!({})).is_ok())
}
