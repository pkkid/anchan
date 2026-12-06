//! The color button (docs/ux-guidelines.md §5): a rounded swatch of the current color that
//! opens a popover of palette colors and a hex entry. Click, Enter or Space opens it; the hex
//! entry has focus, so typing a color and pressing Enter sets it. Clicking a palette swatch
//! (or Tab to it and Enter) sets that color. Esc closes the popover without a change. A color
//! dragged from a swatch and dropped on the button sets it too.
//!
//! Like every ui-kit widget it only reports: the response is `changed()` on the frame the color
//! changed, and the caller sends the command.

use anchan_color::Format;
use anchan_core::Color;
use egui::{
    Align, CornerRadius, Id, Key, Layout, Popup, PopupCloseBehavior, Response, Role, Sense, Stroke,
    StrokeKind, Ui, Vec2, Widget, WidgetInfo,
};

use super::checker::{color32, paint_checker};
use super::entry::Entry;
use super::swatch::{DraggedColor, SwatchGrid, SwatchItem};
use super::{flat_overlay, focus_ring, menu};
use crate::Tokens;

/// The accessible name of the hex entry in the popover.
pub const HEX_ENTRY: &str = "Hex";

/// Color button metrics from the tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorButtonMetrics {
    /// Side of the swatch.
    pub size: f32,
    pub radius: u8,
    /// Width of the hex entry in the popover.
    pub entry_width: f32,
}

/// The metrics every color button uses.
pub fn metrics(tokens: &Tokens) -> ColorButtonMetrics {
    let size = 7.5 * tokens.spacing.grid;
    ColorButtonMetrics {
        size,
        radius: tokens.radii.button,
        entry_width: 30.0 * tokens.spacing.grid,
    }
}

/// A color button bound to `color`, named `name` for assistive technology (usually its row's
/// title).
#[must_use = "add the color button with `ui.add`"]
pub struct ColorButton<'a> {
    tokens: &'a Tokens,
    color: &'a mut Color,
    name: String,
    palette: &'a [SwatchItem<'a>],
    columns: usize,
}

/// What the hex entry holds while the popover is open.
#[derive(Debug, Clone, Default)]
struct HexState {
    text: String,
    /// The last Enter held no color.
    invalid: bool,
    /// Focus has been put in the entry since the popover opened.
    focused: bool,
}

impl<'a> ColorButton<'a> {
    /// A color button with no palette: the popover holds only the hex entry.
    pub fn new(tokens: &'a Tokens, color: &'a mut Color, name: impl Into<String>) -> Self {
        ColorButton {
            tokens,
            color,
            name: name.into(),
            palette: &[],
            columns: 6,
        }
    }

    /// The colors offered in the popover.
    pub fn palette(mut self, palette: &'a [SwatchItem<'a>]) -> Self {
        self.palette = palette;
        self
    }

    /// Swatches per row in the popover (6 by default).
    pub fn columns(mut self, columns: usize) -> Self {
        self.columns = columns.max(1);
        self
    }
}

/// Parses what was typed in the hex entry. Accepts anything the color parser does (hex with or
/// without `#`, `rgb()`, `hsl()`, ...).
pub fn parse_hex(text: &str) -> Option<Color> {
    anchan_color::parse(text).ok().map(|p| p.color)
}

impl Widget for ColorButton<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let t = self.tokens;
        let m = metrics(t);
        let enabled = ui.is_enabled();
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(m.size), Sense::click());
        let hex = Format::Hex.write(*self.color);
        let name = self.name.clone();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &name));
        let value = hex.clone();
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_value(value);
            node.set_has_popup(egui::accesskit::HasPopup::Dialog);
        });
        let mut response = response.on_hover_text(hex);
        let response_id = response.id;

        // A color dropped on the button sets it.
        let hovering_drop = response.dnd_hover_payload::<DraggedColor>().is_some();
        if let Some(p) = response.dnd_release_payload::<DraggedColor>()
            && p.color != *self.color
        {
            *self.color = p.color;
            response.mark_changed();
        }

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let radius = CornerRadius::same(m.radius);
            painter.add(t.shadows.small.as_shape(rect, radius));
            if self.color.a() < 1.0 {
                paint_checker(painter, response_id.with("checker"), rect, radius, t);
            }
            painter.rect_filled(rect, radius, color32(*self.color));
            painter.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, t.colors.border),
                StrokeKind::Inside,
            );
            if enabled && let Some(overlay) = flat_overlay(t, &response) {
                painter.rect_filled(rect, radius, overlay);
            }
            if hovering_drop {
                painter.rect_stroke(
                    rect.expand(2.0),
                    radius,
                    Stroke::new(2.0, t.colors.accent_fg),
                    StrokeKind::Outside,
                );
            }
            focus_ring(painter, t, &response, rect, radius);
        }

        let popup_id = Popup::default_response_id(&response);
        let state_id = popup_id.with("hex");
        let ctx = ui.ctx().clone();
        let was_open = Popup::is_id_open(&ctx, popup_id);
        let mut picked = None;
        let shown = Popup::menu(&response)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .frame(menu::frame(t))
            .layout(Layout::top_down(Align::Min))
            .gap(t.spacing.grid)
            .show(|ui| {
                picked = popover(ui, t, &self, state_id, was_open);
            });
        if shown.is_none() {
            // Closed: the next opening starts from the current color.
            ctx.data_mut(|d| d.remove::<HexState>(state_id));
        }
        if let Some(color) = picked {
            Popup::close_id(&ctx, popup_id);
            ctx.data_mut(|d| d.remove::<HexState>(state_id));
            ctx.memory_mut(|mem| mem.request_focus(response_id));
            if color != *self.color {
                *self.color = color;
                response.mark_changed();
            }
        }
        response
    }
}

/// The popover: the palette grid and the hex entry. Returns the color the user chose.
fn popover(
    ui: &mut Ui,
    t: &Tokens,
    button: &ColorButton<'_>,
    state_id: Id,
    was_open: bool,
) -> Option<Color> {
    let m = metrics(t);
    let g = t.spacing.grid;
    ui.spacing_mut().item_spacing = Vec2::splat(2.0 * g);
    let mut picked = None;
    if !button.palette.is_empty() {
        let selected = button.palette.iter().position(|s| s.color == *button.color);
        let out = SwatchGrid::new(t, button.palette, button.columns)
            .selected(selected)
            .id_salt("anchan-color-button-palette")
            .show(ui);
        if let Some(i) = out.clicked {
            picked = button.palette.get(i).map(|s| s.color);
        }
        if let Some(drop) = out.dropped {
            picked = Some(drop.color);
        }
    }
    let mut state = ui.ctx().data_mut(|d| {
        d.get_temp::<HexState>(state_id)
            .unwrap_or_else(|| HexState {
                text: Format::Hex.write(*button.color),
                ..HexState::default()
            })
    });
    let entry = ui.add(
        Entry::new(t, &mut state.text, HEX_ENTRY)
            .monospace()
            .width(m.entry_width),
    );
    // The entry takes focus once the popover is open, so a typed color goes straight in.
    if was_open && !state.focused {
        entry.request_focus();
        state.focused = true;
    }
    if entry.changed() {
        state.invalid = false;
    }
    if state.invalid {
        ui.painter().rect_stroke(
            entry.rect,
            CornerRadius::same(m.radius),
            Stroke::new(2.0, t.colors.destructive_bg),
            StrokeKind::Outside,
        );
        ui.ctx().accesskit_node_builder(entry.id, |node| {
            node.set_invalid(egui::accesskit::Invalid::True);
        });
    }
    let entered = entry.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if entered {
        match parse_hex(&state.text) {
            Some(color) => picked = Some(color),
            None => {
                state.invalid = true;
                entry.request_focus();
            }
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(state_id, state));
    picked
}
