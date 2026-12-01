//! The Snap start screen, shown while no image is open (docs/ux-guidelines.md §7 Snap).
//!
//! The stage has the Area, Window and Screen cards, the delay and pointer options, and the
//! recent screenshots; the inspector has the defaults for new screenshots (the default Look
//! and the `snap.after_capture.*` switches). A card runs `snap.capture`, and the Look and the
//! switches run `settings.set`.
//!
//! Shade's main window hides before `snap.capture` runs and comes back once it finished (for an
//! area or screen capture, once Shade's selector closed), so it is never in the shot. The capture is queued by the dispatcher (it can block on the desktop),
//! so the hide request goes out at least one frame before the capture starts.

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Pos2, Rect, Response, RichText,
    Role, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, ViewportCommand, WidgetInfo,
};
use serde_json::{Value, json};
use shade_ui_kit::Tokens;
use shade_ui_kit::widgets::{Card, Row, Segmented, Switch, on_fill};

use crate::dispatch::{Cx, Run, Ticket};

/// A capture mode card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Select an area.
    #[default]
    Area,
    /// One window.
    Window,
    /// The whole screen.
    Screen,
}

impl Mode {
    /// Every mode, in card order.
    pub const ALL: [Mode; 3] = [Mode::Area, Mode::Window, Mode::Screen];

    /// The `snap.capture` `mode` value.
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Area => "area",
            Mode::Window => "window",
            Mode::Screen => "screen",
        }
    }

    /// The card's title, also its accessible name.
    pub fn label(self) -> &'static str {
        match self {
            Mode::Area => "Area",
            Mode::Window => "Window",
            Mode::Screen => "Screen",
        }
    }

    /// The card's caption.
    fn caption(self) -> &'static str {
        match self {
            Mode::Area => "Select a region",
            Mode::Window => "Pick one window",
            Mode::Screen => "Everything shown",
        }
    }
}

/// The delay choices in seconds, in segment order.
pub const DELAYS: [u64; 4] = [0, 3, 5, 10];
/// The delay segments' labels.
const DELAY_LABELS: [&str; 4] = ["0s", "3s", "5s", "10s"];

/// The settings the inspector's switches edit: (key, row title).
pub const AFTER_CAPTURE: [(&str, &str); 3] = [
    ("snap.after_capture.copy", "Copy to clipboard on capture"),
    ("snap.after_capture.save", "Save to Pictures/Screenshots"),
    (
        "snap.after_capture.open_editor",
        "Open editor after capture",
    ),
];

/// The setting naming the Look new screenshots start with.
pub const DEFAULT_LOOK: &str = "snap.default_look";

/// A mode card's size.
const CARD: Vec2 = Vec2::new(150.0, 120.0);
/// A Look card's size in the inspector.
const LOOK: Vec2 = Vec2::new(68.0, 48.0);

/// The start screen's view state: the options for the next capture (not settings: they only
/// last while Shade runs) and the capture in flight.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StartState {
    /// The mode last captured with, drawn as the primary card.
    pub mode: Mode,
    /// Index into [`DELAYS`].
    pub delay: usize,
    /// Include the pointer in the shot.
    pub pointer: bool,
    /// The queued `snap.capture`, while Shade's window is hidden for it.
    capturing: Option<Ticket>,
    /// The capture opened the selector, and the window stays hidden until it closes.
    selecting: bool,
}

impl StartState {
    /// The `snap.capture` params for `mode` with the current options.
    pub fn params(&self, mode: Mode) -> Value {
        let seconds = DELAYS.get(self.delay).copied().unwrap_or(0);
        json!({
            "mode": mode.as_str(),
            "delay_ms": seconds * 1000,
            "pointer": self.pointer,
        })
    }

    /// Whether a capture is in flight, its selector included.
    pub fn capturing(&self) -> bool {
        self.capturing.is_some() || self.selecting
    }

    /// Hides Shade's window and runs `snap.capture` for `mode`. A command that does not queue
    /// (it failed at once) shows the window again straight away.
    pub fn capture(&mut self, ui: &Ui, cx: &mut Cx, mode: Mode) {
        if self.capturing.is_some() {
            return;
        }
        self.mode = mode;
        let params = self.params(mode);
        hide_windows(ui.ctx());
        match cx.run("snap.capture", params) {
            Run::Started(ticket) => self.capturing = Some(ticket),
            Run::Done(_) | Run::Failed(_) => show_windows(ui.ctx()),
        }
    }

    /// Brings the window back once the capture finished, whatever its result (a failure is
    /// already a toast, and a cancel needs none). Call every frame.
    pub fn poll(&mut self, ui: &Ui, cx: &mut Cx) {
        if let Some(ticket) = self.capturing
            && cx.finished(ticket).is_some()
        {
            self.capturing = None;
            // An area or screen capture opened Shade's selector: stay hidden until it
            // closes, so the window is never over it.
            self.selecting = cx.session().selection().is_some();
            if !self.selecting {
                show_windows(ui.ctx());
            }
        }
        if self.selecting && cx.session().selection().is_none() {
            self.selecting = false;
            show_windows(ui.ctx());
        }
        if self.capturing() {
            // A hidden window still needs frames to run the capture and come back.
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        }
    }
}

/// Hides the main window for a capture. It is the viewport being drawn: the root, or its own
/// viewport when the process started with another window.
fn hide_windows(ctx: &egui::Context) {
    ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
    ctx.request_repaint();
}

/// Shows the main window again after a capture.
fn show_windows(ctx: &egui::Context) {
    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(ViewportCommand::Focus);
}

/// Draws the start screen on the stage.
pub fn show(ui: &mut Ui, cx: &mut Cx, state: &mut StartState) {
    let t = cx.tokens;
    let g = t.spacing.grid;
    let area = ui.max_rect();
    let column = area.width().min(900.0);
    let mut col = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(
                Pos2::new(area.center().x - column / 2.0, area.min.y),
                Vec2::new(column, area.height()),
            ))
            .layout(Layout::top_down(Align::Center)),
    );
    let ui = &mut col;
    ui.add_space((area.height() * 0.1).clamp(4.0 * g, 20.0 * g));
    ui.label(
        RichText::new("Take a screenshot")
            .size(t.type_scale.title_large)
            .strong()
            .color(t.colors.fg),
    );
    ui.add_space(g);
    ui.label(RichText::new("or paste an image with Ctrl+V").color(t.colors.fg_dim));
    ui.add_space(8.0 * g);

    // The mode cards, narrower when the stage is (the window can be 360 points wide).
    let gap = 4.0 * g;
    let card_w = ((ui.available_width() - 2.0 * gap) / 3.0).clamp(0.0, CARD.x);
    let row_w = 3.0 * card_w + 2.0 * gap;
    let (row, _) = ui.allocate_exact_size(Vec2::new(row_w, CARD.y), Sense::hover());
    let mut chosen = None;
    for (i, mode) in Mode::ALL.into_iter().enumerate() {
        let min = Pos2::new(row.min.x + i as f32 * (card_w + gap), row.min.y);
        let rect = Rect::from_min_size(min, Vec2::new(card_w, CARD.y));
        if mode_card(ui, &t, mode, mode == state.mode, rect).clicked() {
            chosen = Some(mode);
        }
    }
    if let Some(mode) = chosen {
        state.capture(ui, cx, mode);
    }
    ui.add_space(5.0 * g);

    // The delay and pointer options, centered on the width they had last frame.
    let width_id = egui::Id::unique("shade-snap-options-width");
    let last_w: Option<f32> = ui.data(|d| d.get_temp(width_id));
    let avail = ui.available_rect_before_wrap();
    let x = last_w.map_or(avail.min.x, |w| avail.center().x - w / 2.0);
    let mut pill_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(
                Pos2::new(x.max(avail.min.x), avail.min.y),
                // One control high, plus the margins: the row centers its items vertically.
                Vec2::new(avail.width(), t.spacing.control + 3.0 * g),
            ))
            .layout(Layout::left_to_right(Align::Center)),
    );
    let pill = Frame::new()
        .fill(t.colors.card_bg)
        .corner_radius(t.radii.card)
        .inner_margin(Vec2::new(3.0 * g, 1.5 * g))
        .show(&mut pill_ui, |ui| {
            ui.spacing_mut().item_spacing.x = 3.0 * g;
            plain_text(ui, "Delay", t.colors.fg);
            ui.add(Segmented::new(
                &t,
                "shade-snap-delay",
                &mut state.delay,
                &DELAY_LABELS,
            ));
            // Painted, not a label: the switch carries the name for assistive technology.
            plain_text(ui, "Include pointer", t.colors.fg);
            ui.add(Switch::new(&t, &mut state.pointer, "Include pointer"));
        })
        .response
        .rect;
    if last_w != Some(pill.width()) {
        ui.data_mut(|d| d.insert_temp(width_id, pill.width()));
        ui.ctx().request_repaint();
    }
    ui.allocate_exact_size(Vec2::new(pill.width(), pill.height()), Sense::hover());
    ui.add_space(3.0 * g);
    ui.label(
        RichText::new("Shade asks the desktop for the screenshot, then opens it here.")
            .size(t.type_scale.caption)
            .color(t.colors.fg_dim),
    );
    ui.add_space(10.0 * g);

    // Recent screenshots. Nothing records them yet, so the empty state shows.
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.label(
            RichText::new("Recent screenshots")
                .size(t.type_scale.title)
                .strong()
                .color(t.colors.fg),
        );
        ui.add_space(2.0 * g);
        ui.label(RichText::new("No recent screenshots yet.").color(t.colors.fg_dim));
    });
}

/// Text that is not a widget of its own, beside a control named the same.
fn plain_text(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::TextStyle::Body.resolve(ui.style()),
        color,
    );
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
}

/// One mode card: an icon, the mode and a caption. The primary card has the accent fill.
fn mode_card(ui: &mut Ui, t: &Tokens, mode: Mode, primary: bool, rect: Rect) -> Response {
    let c = &t.colors;
    let response = ui.interact(
        rect,
        egui::Id::unique(("shade-snap-mode", mode.label())),
        Sense::click(),
    );
    let name = mode.label();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let radius = CornerRadius::same(t.radii.card);
    let pressed = response.is_pointer_button_down_on();
    let (fill, fg, dim) = if primary {
        let on = on_fill(t);
        (c.accent_bg, on, on.gamma_multiply(0.8))
    } else {
        (c.card_bg, c.fg, c.fg_dim)
    };
    let painter = ui.painter();
    painter.add(t.shadows.small.as_shape(rect, radius));
    painter.rect_filled(rect, radius, fill);
    if pressed {
        painter.rect_filled(rect, radius, c.fg.gamma_multiply(0.12));
    } else if response.hovered() {
        painter.rect_filled(rect, radius, c.fg.gamma_multiply(0.05));
    }
    let icon = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.min.y + 0.35 * rect.height()),
        Vec2::splat(26.0),
    );
    mode_icon(painter, mode, icon, fg);
    painter.text(
        Pos2::new(rect.center().x, rect.min.y + 0.66 * rect.height()),
        Align2::CENTER_CENTER,
        name,
        FontId::proportional(t.type_scale.title),
        fg,
    );
    painter.text(
        Pos2::new(rect.center().x, rect.min.y + 0.83 * rect.height()),
        Align2::CENTER_CENTER,
        mode.caption(),
        FontId::proportional(t.type_scale.caption),
        dim,
    );
    response
}

/// The card icons: corner brackets (area), a window, a monitor.
fn mode_icon(painter: &egui::Painter, mode: Mode, r: Rect, color: Color32) {
    let stroke = Stroke::new(1.8, color);
    let p = |x: f32, y: f32| r.min + Vec2::new(x, y) * r.width();
    match mode {
        Mode::Area => {
            let k = 0.28;
            for (cx, cy, dx, dy) in [
                (0.0, 0.0, 1.0, 1.0),
                (1.0, 0.0, -1.0, 1.0),
                (0.0, 1.0, 1.0, -1.0),
                (1.0, 1.0, -1.0, -1.0),
            ] {
                painter.add(Shape::line(
                    vec![p(cx + dx * k, cy), p(cx, cy), p(cx, cy + dy * k)],
                    stroke,
                ));
            }
        }
        Mode::Window => {
            let body = Rect::from_min_max(p(0.0, 0.1), p(1.0, 0.9));
            painter.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Middle);
            painter.hline(body.x_range(), p(0.0, 0.3).y, stroke);
        }
        Mode::Screen => {
            let body = Rect::from_min_max(p(0.0, 0.05), p(1.0, 0.72));
            painter.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Middle);
            painter.vline(p(0.5, 0.0).x, p(0.0, 0.72).y..=p(0.0, 0.92).y, stroke);
            painter.hline(p(0.3, 0.0).x..=p(0.7, 0.0).x, p(0.0, 0.92).y, stroke);
        }
    }
}

/// Draws the inspector of the start screen: the defaults for new screenshots.
pub fn inspector(ui: &mut Ui, cx: &mut Cx) {
    let t = cx.tokens;
    let g = t.spacing.grid;
    ui.label(
        RichText::new("Defaults for new screenshots")
            .size(t.type_scale.title)
            .strong()
            .color(t.colors.fg),
    );
    ui.add_space(3.0 * g);
    ui.label(
        RichText::new("LOOK")
            .size(t.type_scale.caption)
            .color(t.colors.fg_dim),
    );
    ui.add_space(g);
    looks_row(ui, cx);
    ui.add_space(4.0 * g);

    let mut changes = Vec::new();
    let mut values: Vec<bool> = AFTER_CAPTURE
        .iter()
        .map(|(key, _)| setting_bool(cx, key))
        .collect();
    Card::new(&t).show(ui, |card| {
        for ((key, title), on) in AFTER_CAPTURE.iter().zip(values.iter_mut()) {
            if card.row(Row::new(*title).switch(on)).changed() {
                changes.push((*key, *on));
            }
        }
    });
    for (key, on) in changes {
        let _ = cx.run("settings.set", json!({ "key": key, "value": on }));
    }
}

/// A bool setting, false when it cannot be read.
fn setting_bool(cx: &Cx, key: &str) -> bool {
    cx.session()
        .settings()
        .get(key)
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

/// The Look cards: None, then each saved Look. Clicking one makes it the default.
fn looks_row(ui: &mut Ui, cx: &mut Cx) {
    let t = cx.tokens;
    let list = cx.query("snap.look.list", json!({})).unwrap_or_default();
    let current = list
        .get("default_look")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let mut names = vec![String::new()];
    names.extend(
        list.get("looks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|l| l.get("name").and_then(Value::as_str).map(str::to_owned)),
    );
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(2.0 * t.spacing.grid, 2.0 * t.spacing.grid);
        for name in &names {
            let selected = current.eq_ignore_ascii_case(name);
            if look_card(ui, &t, name, selected).clicked() {
                chosen = Some(name.clone());
            }
        }
    });
    if let Some(name) = chosen
        && !name.eq_ignore_ascii_case(&current)
    {
        let _ = cx.run(
            "settings.set",
            json!({ "key": DEFAULT_LOOK, "value": name }),
        );
    }
}

/// One Look card: a miniature frame and its name ("None" for no Look).
fn look_card(ui: &mut Ui, t: &Tokens, name: &str, selected: bool) -> Response {
    let c = &t.colors;
    let label = if name.is_empty() { "None" } else { name };
    let caption = FontId::proportional(t.type_scale.caption);
    let height = LOOK.y + t.spacing.grid + t.type_scale.caption + 2.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(LOOK.x, height), Sense::click());
    let access = format!("Look: {label}");
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &access));
    let tile = Rect::from_min_size(rect.min, LOOK);
    let radius = CornerRadius::same(t.radii.button);
    let painter = ui.painter();
    painter.rect_filled(tile, radius, c.card_bg);
    if !name.is_empty() {
        let inner = tile.shrink2(Vec2::new(0.2 * LOOK.x, 0.25 * LOOK.y));
        painter.rect_filled(inner, CornerRadius::same(3), c.view_bg);
    }
    if response.hovered() {
        painter.rect_filled(tile, radius, c.fg.gamma_multiply(0.05));
    }
    if selected {
        painter.rect_stroke(
            tile,
            radius,
            Stroke::new(2.0, c.accent_bg),
            StrokeKind::Inside,
        );
    }
    painter.text(
        Pos2::new(tile.center().x, tile.max.y + t.spacing.grid),
        Align2::CENTER_TOP,
        label,
        caption,
        if selected { c.fg } else { c.fg_dim },
    );
    response
}
