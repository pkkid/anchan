//! Preferences widgets (docs/ux-guidelines.md §5, §8), libadwaita's preferences dialog:
//!
//! - [`PrefsDialog`]: a modal dialog with a title (or a page switcher when it has several
//!   pages), a close button and scrolling content. Esc or the close button closes it.
//! - [`Group`]: a titled group, holding a card of [`PrefRow`]s or any custom content.
//! - [`PrefRow`]: a row with a title, an optional subtitle and one control: a switch, a spin
//!   entry, a combo (dropdown), a slider, a color button or a custom widget.
//! - [`SpinEntry`] and [`Slider`]: the numeric controls, sharing a [`Number`] range.
//!
//! The control of a row is named by the row's title for assistive technology, and the subtitle
//! is its description. Like every ui-kit widget, rows only report: a row's response is
//! `changed()` on the frame its value changed, and the caller sends the command.
//!
//! Keyboard: Tab moves between controls. A switch toggles with Space or Enter. A spin entry
//! takes typed numbers (committed by Enter or leaving it), and Up and Down step it (Page Up and
//! Page Down step ten times). A slider steps with the arrow keys, Page Up and Page Down, and
//! jumps with Home and End. A combo or color button opens with Enter or Space.

use egui::{
    Align, Align2, Area, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Modal, Modifiers,
    Order, Pos2, Rect, Response, Role, ScrollArea, Sense, Shape, Stroke, TextStyle, Ui, UiBuilder,
    Vec2, Widget, WidgetInfo,
};

use super::button::{Button, Icon};
use super::color_button::ColorButton;
use super::entry::Entry;
use super::menu::Dropdown;
use super::segmented::Segmented;
use super::swatch::SwatchItem;
use super::switch::Switch;
use super::{card, enabled_color, focus_ring, on_fill};
use shade_core::Color;

use crate::Tokens;
use crate::tokens::label_style;

/// Preferences metrics from the tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrefsMetrics {
    /// Width of the dialog.
    pub width: f32,
    /// Height of the dialog's header (title and close button).
    pub header: f32,
    /// Space around the content.
    pub padding: f32,
    /// Space between groups.
    pub group_gap: f32,
    /// Space between a group's title and its card.
    pub title_gap: f32,
    /// Width of a spin entry.
    pub spin_width: f32,
    /// Width of a slider's track.
    pub slider_width: f32,
    /// Height of a slider's track.
    pub track: f32,
    /// Diameter of a slider's knob.
    pub knob: f32,
}

pub fn metrics(tokens: &Tokens) -> PrefsMetrics {
    let g = tokens.spacing.grid;
    PrefsMetrics {
        width: 140.0 * g,
        header: 12.0 * g,
        padding: 6.0 * g,
        group_gap: 6.0 * g,
        title_gap: 3.0 * g,
        spin_width: 24.0 * g,
        slider_width: 40.0 * g,
        track: 1.5 * g,
        knob: 5.0 * g,
    }
}

// Numbers --------------------------------------------------------------------------------

/// The range, step and display of a numeric control. A value `v` is shown as `v * scale` with
/// `decimals` places, then `suffix` (so an opacity of 0.85 shows as `85%` with a scale of 100).
#[derive(Debug, Clone, PartialEq)]
pub struct Number {
    pub min: f64,
    pub max: f64,
    /// What one arrow key press adds.
    pub step: f64,
    pub scale: f64,
    pub decimals: usize,
    pub suffix: String,
}

impl Number {
    /// Values from `min` to `max`, stepped by 1 and shown as they are.
    pub fn new(min: f64, max: f64) -> Number {
        let (min, max) = if min <= max { (min, max) } else { (max, min) };
        Number {
            min,
            max,
            step: 1.0,
            scale: 1.0,
            decimals: 0,
            suffix: String::new(),
        }
    }

    pub fn step(mut self, step: f64) -> Self {
        if step.is_finite() && step > 0.0 {
            self.step = step;
        }
        self
    }

    /// Shows the value multiplied by `scale`.
    pub fn scale(mut self, scale: f64) -> Self {
        if scale.is_finite() && scale != 0.0 {
            self.scale = scale;
        }
        self
    }

    pub fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals.min(6);
        self
    }

    /// Text after the number, such as `" px"` or `"%"`.
    pub fn suffix(mut self, suffix: impl Into<String>) -> Self {
        self.suffix = suffix.into();
        self
    }

    /// `value` within the range. NaN becomes the minimum.
    pub fn clamp(&self, value: f64) -> f64 {
        if value.is_nan() {
            self.min
        } else {
            // Not `f64::clamp`, which panics on bounds set the wrong way round.
            value.max(self.min).min(self.max)
        }
    }

    /// `value` as it is shown, with the suffix.
    pub fn format(&self, value: f64) -> String {
        format!(
            "{:.*}{}",
            self.decimals,
            self.clamp(value) * self.scale,
            self.suffix
        )
    }

    /// The value typed as `text`, with or without the suffix, clamped to the range. `None`
    /// when it is not a number.
    pub fn parse(&self, text: &str) -> Option<f64> {
        let text = text.trim();
        let suffix = self.suffix.trim();
        let text = if suffix.is_empty() {
            text
        } else {
            text.strip_suffix(suffix).unwrap_or(text).trim_end()
        };
        let shown: f64 = text.parse().ok()?;
        shown.is_finite().then(|| self.clamp(shown / self.scale))
    }

    /// `value` moved by `steps` steps, clamped.
    pub fn stepped(&self, value: f64, steps: f64) -> f64 {
        self.clamp(value + steps * self.step)
    }

    /// The share of the range `value` is at, 0 to 1.
    fn fraction(&self, value: f64) -> f64 {
        let span = self.max - self.min;
        if span <= 0.0 {
            0.0
        } else {
            (self.clamp(value) - self.min) / span
        }
    }

    /// The value at a share of the range, snapped to the step from the minimum.
    fn at_fraction(&self, fraction: f64) -> f64 {
        // The ends are exact, even when the step does not divide the range.
        if fraction >= 1.0 {
            return self.max;
        } else if fraction <= 0.0 {
            return self.min;
        }
        let raw = self.min + fraction * (self.max - self.min);
        let snapped = self.min + ((raw - self.min) / self.step).round() * self.step;
        self.clamp(snapped)
    }
}

/// The step count a key asks for: arrows 1, Page Up and Page Down 10. `horizontal` lets Left
/// and Right count too (sliders); a spin entry leaves them to the text cursor.
fn key_steps(ui: &Ui, horizontal: bool) -> Option<f64> {
    ui.input_mut(|i| {
        let mut take = |key| i.consume_key(Modifiers::NONE, key);
        if take(Key::ArrowUp) || (horizontal && take(Key::ArrowRight)) {
            Some(1.0)
        } else if take(Key::ArrowDown) || (horizontal && take(Key::ArrowLeft)) {
            Some(-1.0)
        } else if take(Key::PageUp) {
            Some(10.0)
        } else if take(Key::PageDown) {
            Some(-10.0)
        } else {
            None
        }
    })
}

// Spin entry -----------------------------------------------------------------------------

/// A numeric entry (libadwaita's spin row, as drawn in the mockups: an entry without the
/// buttons). Typing a number and pressing Enter or leaving the entry sets it, clamped; text that
/// is not a number puts the old value back. Up and Down step it while it has focus.
#[must_use = "add the spin entry with `ui.add`"]
pub struct SpinEntry<'a> {
    tokens: &'a Tokens,
    value: &'a mut f64,
    number: Number,
    name: String,
}

impl<'a> SpinEntry<'a> {
    pub fn new(
        tokens: &'a Tokens,
        value: &'a mut f64,
        number: Number,
        name: impl Into<String>,
    ) -> Self {
        SpinEntry {
            tokens,
            value,
            number,
            name: name.into(),
        }
    }
}

/// What a spin entry keeps between frames.
#[derive(Debug, Clone, Default)]
struct SpinState {
    /// The entry's egui id, known after its first frame.
    entry: Option<Id>,
    /// The text being edited while the entry has focus.
    editing: Option<String>,
    /// The text was typed in since the entry took focus, so leaving it commits.
    edited: bool,
}

impl Widget for SpinEntry<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let m = metrics(self.tokens);
        let id = ui.next_auto_id().with("shade-spin");
        let mut state = ui
            .ctx()
            .data(|d| d.get_temp::<SpinState>(id))
            .unwrap_or_default();
        let focused = state
            .entry
            .is_some_and(|e| ui.ctx().memory(|mem| mem.has_focus(e)));
        let mut changed = false;
        if focused && let Some(steps) = key_steps(ui, false) {
            let base = state
                .editing
                .as_deref()
                .and_then(|t| self.number.parse(t))
                .unwrap_or(*self.value);
            let next = self.number.stepped(base, steps);
            changed |= next != *self.value;
            *self.value = next;
            state.editing = Some(self.number.format(next));
            state.edited = false;
        }
        // Pending text stays shown until it is committed, even when focus already moved away
        // before this frame (a click or Tab to another control).
        let mut text = match &state.editing {
            Some(t) => t.clone(),
            None => self.number.format(*self.value),
        };
        let mut response = ui.add(
            Entry::new(self.tokens, &mut text, &self.name)
                .monospace()
                .width(m.spin_width),
        );
        state.entry = Some(response.id);
        state.edited |= response.changed();
        if response.has_focus() {
            state.editing = Some(text);
        } else if state.editing.take().is_some()
            && std::mem::take(&mut state.edited)
            && let Some(v) = self.number.parse(&text)
        {
            // Typed text (this frame's, which may hold keys that came with the Enter), committed
            // by Enter or by leaving the entry. Text left untouched never
            // commits, so a value finer than the display keeps its precision.
            changed |= v != *self.value;
            *self.value = v;
        }
        ui.ctx().data_mut(|d| d.insert_temp(id, state));
        // Changed only when the number changed, not on each keystroke.
        response.flags.set(egui::response::Flags::CHANGED, changed);
        let n = &self.number;
        let (value, min, max, step) = (
            *self.value * n.scale,
            n.min * n.scale,
            n.max * n.scale,
            n.step * n.scale,
        );
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_role(Role::SpinButton);
            node.set_numeric_value(value);
            node.set_min_numeric_value(min);
            node.set_max_numeric_value(max);
            node.set_numeric_value_step(step);
        });
        response
    }
}

// Slider ---------------------------------------------------------------------------------

/// A plain slider (libadwaita's scale): an accent-filled trough, a round knob and the value in
/// the monospace face to its right. Drag or click to set it; the arrow keys, Page Up and Page
/// Down step it, and Home and End jump to the ends. Use the response's `drag_started()` and
/// `drag_stopped()` to coalesce a drag into one edit.
#[must_use = "add the slider with `ui.add`"]
pub struct Slider<'a> {
    tokens: &'a Tokens,
    value: &'a mut f64,
    number: Number,
    name: String,
}

impl<'a> Slider<'a> {
    pub fn new(
        tokens: &'a Tokens,
        value: &'a mut f64,
        number: Number,
        name: impl Into<String>,
    ) -> Self {
        Slider {
            tokens,
            value,
            number,
            name: name.into(),
        }
    }
}

impl Widget for Slider<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let t = self.tokens;
        let m = metrics(t);
        let c = &t.colors;
        let g = t.spacing.grid;
        let enabled = ui.is_enabled();
        let n = &self.number;
        let font = FontId::monospace(t.type_scale.label);
        let label_w = [n.format(n.min), n.format(n.max)]
            .into_iter()
            .map(|s| ui.painter().layout_no_wrap(s, font.clone(), c.fg).size().x)
            .fold(0.0, f32::max)
            .ceil();
        let gap = 2.0 * g;
        let size = Vec2::new(m.slider_width + gap + label_w, t.spacing.control);
        let (rect, mut response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let track = Rect::from_min_size(rect.min, Vec2::new(m.slider_width, rect.height()));
        // The knob's center travels inside the track so the knob never overhangs it.
        let travel = track.shrink2(Vec2::new(m.knob / 2.0, 0.0)).x_range();

        let mut next = *self.value;
        if let Some(pos) = response.interact_pointer_pos()
            && (response.dragged() || response.clicked())
        {
            response.request_focus();
            let f = if travel.span() > 0.0 {
                (pos.x - travel.min) / travel.span()
            } else {
                0.0
            };
            next = n.at_fraction(f64::from(f));
        }
        if response.has_focus() {
            if let Some(steps) = key_steps(ui, true) {
                next = n.stepped(next, steps);
            } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Home)) {
                next = n.min;
            } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::End)) {
                next = n.max;
            }
        }
        if response.has_focus() {
            ui.memory_mut(|mem| {
                mem.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                );
            });
        }
        if next != *self.value {
            *self.value = next;
            response.mark_changed();
        }
        let value = *self.value;
        let shown = n.format(value);
        let name = self.name;
        let scale = n.scale;
        response.widget_info(|| {
            let mut info = WidgetInfo::slider(enabled, value * scale, &name);
            info.current_text_value = Some(shown.clone());
            info
        });
        let (min, max, step) = (n.min * scale, n.max * scale, n.step * scale);
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_min_numeric_value(min);
            node.set_max_numeric_value(max);
            node.set_numeric_value_step(step);
        });

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let trough = Rect::from_center_size(track.center(), Vec2::new(track.width(), m.track));
            let radius = CornerRadius::same((m.track / 2.0) as u8);
            painter.rect_filled(
                trough,
                radius,
                enabled_color(c.fg.gamma_multiply(0.15), enabled),
            );
            let x = travel.min + n.fraction(value) as f32 * travel.span();
            let fill = Rect::from_min_max(trough.min, Pos2::new(x, trough.max.y));
            painter.rect_filled(fill, radius, enabled_color(c.accent_bg, enabled));
            let center = Pos2::new(x, track.center().y);
            let knob = Rect::from_center_size(center, Vec2::splat(m.knob));
            let knob_radius = CornerRadius::same((m.knob / 2.0) as u8);
            painter.add(t.shadows.small.as_shape(knob, knob_radius));
            painter.circle_filled(center, m.knob / 2.0, enabled_color(on_fill(t), enabled));
            focus_ring(painter, t, &response, knob, knob_radius);
            painter.text(
                Pos2::new(rect.max.x, rect.center().y),
                Align2::RIGHT_CENTER,
                shown,
                font,
                enabled_color(c.fg, enabled),
            );
        }
        response
    }
}

// Rows -----------------------------------------------------------------------------------

/// The control at the end of a row.
enum Control<'a> {
    None,
    Switch(&'a mut bool),
    Spin(&'a mut f64, Number),
    Combo(&'a mut usize, &'a [&'a str]),
    Slider(&'a mut f64, Number),
    Color(&'a mut Color, &'a [SwatchItem<'a>]),
    Custom(Box<dyn FnOnce(&mut Ui) -> Response + 'a>),
}

/// One preferences row: a title, an optional subtitle and a control.
pub struct PrefRow<'a> {
    title: String,
    subtitle: Option<String>,
    control: Control<'a>,
}

impl<'a> PrefRow<'a> {
    /// A row with no control, showing only its title (and subtitle).
    pub fn new(title: impl Into<String>) -> PrefRow<'a> {
        PrefRow {
            title: title.into(),
            subtitle: None,
            control: Control::None,
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// A switch row.
    pub fn switch(mut self, on: &'a mut bool) -> Self {
        self.control = Control::Switch(on);
        self
    }

    /// A spin row: a numeric entry.
    pub fn spin(mut self, value: &'a mut f64, number: Number) -> Self {
        self.control = Control::Spin(value, number);
        self
    }

    /// A combo row: a dropdown of `options`.
    pub fn combo(mut self, selected: &'a mut usize, options: &'a [&'a str]) -> Self {
        self.control = Control::Combo(selected, options);
        self
    }

    /// A slider row.
    pub fn slider(mut self, value: &'a mut f64, number: Number) -> Self {
        self.control = Control::Slider(value, number);
        self
    }

    /// A color button row, offering `palette` in its popover.
    pub fn color(mut self, color: &'a mut Color, palette: &'a [SwatchItem<'a>]) -> Self {
        self.control = Control::Color(color, palette);
        self
    }

    /// A row with any control. The control should name itself by the row's title.
    pub fn custom(mut self, add: impl FnOnce(&mut Ui) -> Response + 'a) -> Self {
        self.control = Control::Custom(Box::new(add));
        self
    }
}

/// A titled group of preferences: libadwaita's preferences group. Show rows in a card with
/// [`Group::show`], or anything else (such as preset cards) with [`Group::show_custom`].
pub struct Group<'t> {
    tokens: &'t Tokens,
    title: Option<String>,
    description: Option<String>,
}

/// The card of a group while it is being shown.
pub struct GroupUi<'u, 't> {
    ui: &'u mut Ui,
    tokens: &'t Tokens,
    rows: Vec<Rect>,
}

impl<'t> Group<'t> {
    pub fn new(tokens: &'t Tokens) -> Group<'t> {
        Group {
            tokens,
            title: None,
            description: None,
        }
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Dim text under the title.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Shows the title, then `content` over the available width.
    pub fn show_custom<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
        let t = self.tokens;
        let m = metrics(t);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if let Some(title) = &self.title {
                let r = ui.add(
                    egui::Label::new(
                        egui::RichText::new(title)
                            .text_style(TextStyle::Body)
                            .strong()
                            .color(t.colors.fg),
                    )
                    .selectable(false),
                );
                let text = title.clone();
                r.widget_info(|| WidgetInfo::labeled(Role::Heading, true, &text));
            }
            if let Some(d) = &self.description {
                ui.add_space(t.spacing.grid);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(d)
                            .text_style(label_style())
                            .color(t.colors.fg_dim),
                    )
                    .selectable(false),
                );
            }
            if self.title.is_some() || self.description.is_some() {
                ui.add_space(m.title_gap);
            }
            content(ui)
        })
        .inner
    }

    /// Shows the title and a card of rows added by `add_rows`.
    pub fn show<R>(self, ui: &mut Ui, add_rows: impl FnOnce(&mut GroupUi<'_, 't>) -> R) -> R {
        let tokens = self.tokens;
        self.show_custom(ui, |ui| {
            let background = ui.painter().add(Shape::Noop);
            let mut group = GroupUi {
                ui,
                tokens,
                rows: Vec::new(),
            };
            let inner = add_rows(&mut group);
            let rows = group.rows;
            if let (Some(first), Some(last)) = (rows.first(), rows.last()) {
                let c = &tokens.colors;
                let radius = CornerRadius::same(card::metrics(tokens).radius);
                let rect = first.union(*last);
                let mut shapes = vec![
                    Shape::Rect(tokens.shadows.small.as_shape(rect, radius)),
                    Shape::rect_filled(rect, radius, c.card_bg),
                ];
                for row in rows.iter().skip(1) {
                    shapes.push(Shape::hline(
                        row.x_range(),
                        row.top(),
                        Stroke::new(1.0, c.border),
                    ));
                }
                ui.painter().set(background, Shape::Vec(shapes));
            }
            inner
        })
    }
}

impl GroupUi<'_, '_> {
    /// The underlying `Ui`.
    pub fn ui(&mut self) -> &mut Ui {
        self.ui
    }

    /// Adds a row. The response is the control's: `changed()` when its value changed.
    pub fn row(&mut self, row: PrefRow<'_>) -> Response {
        let tokens = self.tokens;
        let cm = card::metrics(tokens);
        let c = &tokens.colors;
        let ui = &mut *self.ui;
        let enabled = ui.is_enabled();
        let height = if row.subtitle.is_some() {
            cm.row_subtitle
        } else {
            cm.row
        };
        let (rect, row_response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
        self.rows.push(rect);
        let content = rect.shrink2(Vec2::new(cm.padding_x, 0.0));
        let mut trailing = ui.new_child(
            UiBuilder::new()
                .id_salt(("shade-pref-row", &row.title))
                .max_rect(content)
                .layout(Layout::right_to_left(Align::Center)),
        );
        let title = row.title;
        let control = match row.control {
            Control::None => None,
            Control::Switch(on) => Some(trailing.add(Switch::new(tokens, on, &title))),
            Control::Spin(value, number) => {
                Some(trailing.add(SpinEntry::new(tokens, value, number, &title)))
            }
            Control::Combo(selected, options) => {
                Some(trailing.add(Dropdown::new(tokens, &title, selected, options)))
            }
            Control::Slider(value, number) => {
                Some(trailing.add(Slider::new(tokens, value, number, &title)))
            }
            Control::Color(color, palette) => {
                Some(trailing.add(ColorButton::new(tokens, color, &title).palette(palette)))
            }
            Control::Custom(add) => Some(add(&mut trailing)),
        };
        let trailing_w = control.as_ref().map_or(0.0, |r| r.rect.width());

        // The control carries the title; a row with none names itself. The subtitle is the
        // description of whichever is named.
        let named = control.as_ref().map_or(row_response.id, |r| r.id);
        if control.is_none() {
            row_response.widget_info(|| WidgetInfo::labeled(Role::Row, enabled, &title));
        }
        if let Some(sub) = &row.subtitle {
            let sub = sub.clone();
            ui.ctx()
                .accesskit_node_builder(named, |node| node.set_description(sub));
        }

        let text_w = (content.width() - trailing_w - 3.0 * tokens.spacing.grid).max(0.0);
        let painter = ui.painter();
        let title_g = painter.layout(
            title,
            TextStyle::Body.resolve(ui.style()),
            enabled_color(c.fg, enabled),
            text_w,
        );
        let sub_g = row.subtitle.map(|s| {
            painter.layout(
                s,
                TextStyle::Small.resolve(ui.style()),
                enabled_color(c.fg_dim, enabled),
                text_w,
            )
        });
        let gap = 2.0;
        let block_h = title_g.size().y + sub_g.as_ref().map_or(0.0, |g| gap + g.size().y);
        let mut y = rect.center().y - block_h / 2.0;
        let title_h = title_g.size().y;
        painter.galley(Pos2::new(content.min.x, y), title_g, c.fg);
        y += title_h + gap;
        if let Some(g) = sub_g {
            painter.galley(Pos2::new(content.min.x, y), g, c.fg_dim);
        }
        control.unwrap_or(row_response)
    }
}

// Dialog ---------------------------------------------------------------------------------

/// What [`PrefsDialog::show`] returns.
#[derive(Debug)]
pub struct PrefsOutput<R> {
    /// What the content returned.
    pub inner: R,
    /// The user asked to close the dialog (Esc or the close button); the caller closes it.
    pub close: bool,
}

/// The preferences dialog. Build it, then call [`PrefsDialog::show`] every frame while it is
/// open. Changes apply as they are made (there is no Apply button), so closing is always safe.
#[derive(Debug, Clone, PartialEq)]
pub struct PrefsDialog {
    id: Id,
    title: String,
    pages: Vec<String>,
    height: Option<f32>,
}

impl PrefsDialog {
    pub fn new(
        id_source: impl std::hash::Hash + std::fmt::Debug,
        title: impl Into<String>,
    ) -> PrefsDialog {
        PrefsDialog {
            id: Id::unique(("shade-prefs-dialog", id_source)),
            title: title.into(),
            pages: Vec::new(),
            height: None,
        }
    }

    /// Page titles. With two or more, a switcher replaces the title in the header.
    pub fn pages(mut self, pages: &[&str]) -> Self {
        self.pages = pages.iter().map(|p| (*p).to_string()).collect();
        self
    }

    /// The most the content may take before it scrolls. By default, the window's height less
    /// the header and a margin.
    pub fn max_height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// Shows the dialog over a dimmed window. `content` gets the page index and lays out that
    /// page's groups.
    pub fn show<R>(
        &self,
        tokens: &Tokens,
        ctx: &egui::Context,
        page: &mut usize,
        content: impl FnOnce(&mut Ui, usize) -> R,
    ) -> PrefsOutput<R> {
        let m = metrics(tokens);
        let c = &tokens.colors;
        let g = tokens.spacing.grid;
        let screen = ctx.content_rect();
        let width = m.width.min(screen.width() - 2.0 * g);
        let max_h = self
            .height
            .unwrap_or(screen.height() - m.header - 2.0 * m.padding - 4.0 * g)
            .max(0.0);
        let frame = Frame::new()
            .fill(c.popover_bg)
            .corner_radius(CornerRadius::same(tokens.radii.window))
            .shadow(tokens.shadows.large)
            .stroke(Stroke::NONE);
        let area = Area::new(self.id)
            .order(Order::Foreground)
            .kind(egui::UiKind::Modal)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            // The sizing pass gets the whole window, so tall content is not cut to egui's
            // default area size.
            .default_size(screen.size());
        let mut close = false;
        let modal = Modal::new(self.id)
            .area(area)
            .frame(frame)
            .backdrop_color(c.shadow)
            .show(ctx, |ui: &mut Ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                // Header: the title or page switcher centered, the close button at the end.
                let (header, _) =
                    ui.allocate_exact_size(Vec2::new(width, m.header), Sense::hover());
                // The title first, so the close button above it takes the clicks.
                let band = |h: f32| {
                    UiBuilder::new()
                        .max_rect(Rect::from_center_size(header.center(), Vec2::new(width, h)))
                        .layout(Layout::top_down(Align::Center))
                };
                if self.pages.len() > 1 {
                    let pages: Vec<&str> = self.pages.iter().map(String::as_str).collect();
                    let mut center = ui.new_child(band(tokens.spacing.control));
                    let _ = center.add(Segmented::new(tokens, self.id.with("pages"), page, &pages));
                } else {
                    let font = TextStyle::Body.resolve(ui.style());
                    let mut center = ui.new_child(band(ui.fonts_mut(|f| f.row_height(&font))));
                    let r = center.add(
                        egui::Label::new(
                            egui::RichText::new(&self.title)
                                .text_style(TextStyle::Body)
                                .strong()
                                .color(c.fg),
                        )
                        .selectable(false),
                    );
                    let text = self.title.clone();
                    r.widget_info(|| WidgetInfo::labeled(Role::Heading, true, &text));
                }
                let mut end = ui.new_child(
                    UiBuilder::new()
                        .max_rect(header.shrink(2.0 * g))
                        .layout(Layout::right_to_left(Align::Center)),
                );
                if end
                    .add(Button::icon(tokens, Icon::Close, "Close").flat())
                    .clicked()
                {
                    close = true;
                }
                *page = (*page).min(self.pages.len().saturating_sub(1));
                let current = *page;
                ScrollArea::vertical()
                    .id_salt(self.id.with("scroll"))
                    .max_height(max_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        Frame::new()
                            .inner_margin(Margin {
                                left: m.padding as i8,
                                right: m.padding as i8,
                                top: 0,
                                bottom: m.padding as i8,
                            })
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(2.0 * g, m.group_gap);
                                content(ui, current)
                            })
                            .inner
                    })
                    .inner
            });
        if !close && modal.is_top_modal && !modal.any_popup_open {
            close = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        }
        PrefsOutput {
            inner: modal.inner,
            close,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_ends_are_exact_when_the_step_does_not_divide_the_range() {
        let n = Number::new(0.0, 10.0).step(3.0);
        assert_eq!(n.at_fraction(1.0), 10.0);
        assert_eq!(n.at_fraction(1.5), 10.0);
        assert_eq!(n.at_fraction(-1.0), 0.0);
        assert_eq!(n.at_fraction(0.5), 6.0);
    }

    #[test]
    fn clamp_never_panics_on_reversed_bounds() {
        let mut n = Number::new(0.0, 10.0);
        (n.min, n.max) = (10.0, 0.0);
        let _ = n.clamp(5.0);
    }
}
