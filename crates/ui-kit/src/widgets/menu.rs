//! Popover menus and the dropdown (docs/ux-guidelines.md §5).
//!
//! Items are 32 px tall. Accelerators sit right-aligned and dim, radio and check marks sit in a
//! leading column, and submenus get a trailing chevron. Arrow keys move between items, Enter or
//! Space fires the focused one, and Esc closes the popover.

use egui::{
    Align, Color32, CornerRadius, Frame, Galley, Id, Layout, Margin, Popup, Pos2, Rect, Response,
    Role, Sense, Stroke, TextStyle, Ui, Vec2, Widget, WidgetInfo,
};
use std::sync::Arc;

use super::button::{ICON_SIZE, Icon};
use super::{enabled_color, flat_overlay, focus_ring};
use crate::Tokens;

/// Menu metrics from the tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuMetrics {
    /// Height of an item.
    pub item: f32,
    /// Radius of the popover.
    pub radius: u8,
    /// Radius of an item's hover fill.
    pub item_radius: u8,
    /// Padding inside the popover.
    pub padding: f32,
    /// Space left and right of an item's content.
    pub item_padding_x: f32,
    /// Width of the leading mark column.
    pub mark_column: f32,
    /// The narrowest a popover gets.
    pub min_width: f32,
}

pub fn metrics(tokens: &Tokens) -> MenuMetrics {
    let g = tokens.spacing.grid;
    MenuMetrics {
        item: 8.0 * g,
        radius: tokens.radii.card,
        item_radius: tokens.radii.button.saturating_sub(2),
        padding: 1.5 * g,
        item_padding_x: 3.0 * g,
        mark_column: 6.0 * g,
        min_width: 50.0 * g,
    }
}

/// The popover frame: `popover_bg`, the card radius and the large shadow.
pub fn frame(tokens: &Tokens) -> Frame {
    let m = metrics(tokens);
    Frame::new()
        .fill(tokens.colors.popover_bg)
        .corner_radius(CornerRadius::same(m.radius))
        .shadow(tokens.shadows.large)
        .stroke(Stroke::NONE)
        .inner_margin(Margin::same(m.padding as i8))
}

/// The egui style a submenu is drawn with, so its frame matches [`frame`].
fn submenu_style(tokens: &Tokens) -> egui::style::StyleModifier {
    let t = *tokens;
    egui::style::StyleModifier::new(move |style: &mut egui::Style| {
        let m = metrics(&t);
        let v = &mut style.visuals;
        v.window_fill = t.colors.popover_bg;
        v.window_stroke = Stroke::NONE;
        v.menu_corner_radius = CornerRadius::same(m.radius);
        v.popup_shadow = t.shadows.large;
        style.spacing.menu_margin = Margin::same(m.padding as i8);
    })
}

/// Opens a popover menu below `button` when it is clicked, and shows it while it is open.
/// Returns what `content` returned while the menu is open.
pub fn popover<R>(
    tokens: &Tokens,
    button: &Response,
    content: impl FnOnce(&mut Menu<'_, '_>) -> R,
) -> Option<R> {
    show(tokens, Popup::menu(button), content)
}

/// Opens a popover menu at the pointer when `response` is right-clicked (the context menu).
pub fn context<R>(
    tokens: &Tokens,
    response: &Response,
    content: impl FnOnce(&mut Menu<'_, '_>) -> R,
) -> Option<R> {
    show(tokens, Popup::context_menu(response), content)
}

/// The id of the popover [`popover`] opens for `button`, to open or close it from code.
pub fn popover_id(button: &Response) -> Id {
    Popup::default_response_id(button)
}

fn show<R>(
    tokens: &Tokens,
    popup: Popup<'_>,
    content: impl FnOnce(&mut Menu<'_, '_>) -> R,
) -> Option<R> {
    let m = metrics(tokens);
    popup
        .frame(frame(tokens))
        .layout(Layout::top_down_justified(Align::Min))
        .gap(tokens.spacing.grid)
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.set_min_width(m.min_width);
            let mut menu = Menu { ui, tokens };
            content(&mut menu)
        })
        .map(|r| r.inner)
}

/// The leading mark of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    None,
    Radio(bool),
    Check(bool),
}

/// The inside of an open popover menu.
pub struct Menu<'u, 't> {
    ui: &'u mut Ui,
    tokens: &'t Tokens,
}

impl Menu<'_, '_> {
    /// The underlying `Ui`, for content that is not an item.
    pub fn ui(&mut self) -> &mut Ui {
        self.ui
    }

    /// A plain item. Clicking it (or Enter on it) closes the menu; check `clicked()`.
    pub fn item(&mut self, label: &str, accel: Option<&str>) -> Response {
        self.add(label, accel, Mark::None, false)
    }

    /// A radio item, marked with a dot when `selected`.
    pub fn radio(&mut self, label: &str, selected: bool, accel: Option<&str>) -> Response {
        self.add(label, accel, Mark::Radio(selected), false)
    }

    /// A check item that flips `on` when clicked.
    pub fn check(&mut self, label: &str, on: &mut bool, accel: Option<&str>) -> Response {
        let mut r = self.add(label, accel, Mark::Check(*on), false);
        if r.clicked() {
            *on = !*on;
            r.mark_changed();
        }
        r
    }

    /// A dim section heading ("Copy as").
    pub fn section(&mut self, label: &str) {
        let m = metrics(self.tokens);
        let c = &self.tokens.colors;
        let galley = self.ui.painter().layout_no_wrap(
            label.to_string(),
            crate::tokens::label_style().resolve(self.ui.style()),
            c.fg_dim,
        );
        let (rect, response) = self.ui.allocate_exact_size(
            Vec2::new(galley.size().x + 2.0 * m.item_padding_x, m.item * 0.75),
            Sense::hover(),
        );
        let text = label.to_string();
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
        let pos = Pos2::new(
            rect.min.x + m.item_padding_x,
            rect.center().y - galley.size().y / 2.0,
        );
        self.ui.painter().galley(pos, galley, c.fg_dim);
    }

    /// A thin separator between groups.
    pub fn separator(&mut self) {
        let g = self.tokens.spacing.grid;
        let (rect, _) = self
            .ui
            .allocate_exact_size(Vec2::new(0.0, 2.0 * g + 1.0), Sense::hover());
        self.ui.painter().hline(
            rect.x_range(),
            rect.center().y,
            Stroke::new(1.0, self.tokens.colors.border),
        );
    }

    /// An item that opens a submenu on hover, click, Enter or Right.
    pub fn submenu<R>(
        &mut self,
        label: &str,
        content: impl FnOnce(&mut Menu<'_, '_>) -> R,
    ) -> Option<R> {
        let response = self.add(label, None, Mark::None, true);
        let tokens = self.tokens;
        let m = metrics(tokens);
        let config = egui::containers::menu::MenuConfig::new().style(submenu_style(tokens));
        egui::containers::menu::SubMenu::new()
            .config(config)
            .show(self.ui, &response, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.set_min_width(m.min_width);
                let mut menu = Menu { ui, tokens };
                content(&mut menu)
            })
            .map(|r| r.inner)
    }

    fn add(&mut self, label: &str, accel: Option<&str>, mark: Mark, submenu: bool) -> Response {
        let m = metrics(self.tokens);
        let c = &self.tokens.colors;
        let ui = &mut *self.ui;
        let enabled = ui.is_enabled();
        let fg = enabled_color(c.fg, enabled);
        let body = TextStyle::Body.resolve(ui.style());
        let label_g = ui.painter().layout_no_wrap(label.to_string(), body, fg);
        let accel_g: Option<Arc<Galley>> = accel.map(|a| {
            ui.painter().layout_no_wrap(
                a.to_string(),
                TextStyle::Small.resolve(ui.style()),
                enabled_color(c.fg_dim, enabled),
            )
        });
        let lead = if mark == Mark::None {
            m.item_padding_x
        } else {
            m.mark_column
        };
        let trail = accel_g
            .as_ref()
            .map_or(0.0, |g| g.size().x + 6.0 * self.tokens.spacing.grid)
            + if submenu {
                ICON_SIZE + 2.0 * self.tokens.spacing.grid
            } else {
                0.0
            };
        let desired = Vec2::new(lead + label_g.size().x + trail + m.item_padding_x, m.item);
        let response = ui.allocate_response(desired, Sense::click());
        let rect = response.rect;

        let text = label.to_string();
        response.widget_info(|| match mark {
            Mark::None => WidgetInfo::labeled(Role::MenuItem, enabled, &text),
            Mark::Radio(on) => WidgetInfo::selected(Role::MenuItemRadio, enabled, on, &text),
            Mark::Check(on) => WidgetInfo::selected(Role::MenuItemCheckBox, enabled, on, &text),
        });

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let radius = CornerRadius::same(m.item_radius);
            let focused = response.has_focus();
            let fill: Option<Color32> = flat_overlay(self.tokens, &response)
                .or_else(|| focused.then(|| c.fg.gamma_multiply(0.07)));
            if let Some(fill) = fill {
                painter.rect_filled(rect, radius, fill);
            }
            let cy = rect.center().y;
            let mark_center = Pos2::new(rect.min.x + m.mark_column / 2.0, cy);
            match mark {
                Mark::Radio(true) => {
                    painter.circle_filled(mark_center, 3.0, fg);
                }
                Mark::Check(true) => {
                    let r = Rect::from_center_size(mark_center, Vec2::splat(ICON_SIZE));
                    Icon::Check.paint(painter, r, fg);
                }
                _ => {}
            }
            let pos = Pos2::new(rect.min.x + lead, cy - label_g.size().y / 2.0);
            painter.galley(pos, label_g, fg);
            let mut right = rect.max.x - m.item_padding_x;
            if submenu {
                let r = Rect::from_center_size(
                    Pos2::new(right - ICON_SIZE / 2.0, cy),
                    Vec2::splat(ICON_SIZE),
                );
                Icon::ChevronRight.paint(painter, r, enabled_color(c.fg_dim, enabled));
                right -= ICON_SIZE + 2.0 * self.tokens.spacing.grid;
            }
            if let Some(g) = accel_g {
                let pos = Pos2::new(right - g.size().x, cy - g.size().y / 2.0);
                painter.galley(pos, g, c.fg_dim);
            }
            focus_ring(painter, self.tokens, &response, rect, radius);
        }

        if response.clicked() && !submenu {
            ui.close();
        }
        response
    }
}

/// A raised button showing the chosen option and a chevron; clicking it opens a popover of
/// radio items. The response is `changed()` when the choice changed.
#[must_use = "add the dropdown with `ui.add`"]
pub struct Dropdown<'a> {
    tokens: &'a Tokens,
    name: String,
    selected: &'a mut usize,
    options: &'a [&'a str],
}

impl<'a> Dropdown<'a> {
    /// A dropdown named `name` for assistive technology.
    pub fn new(
        tokens: &'a Tokens,
        name: impl Into<String>,
        selected: &'a mut usize,
        options: &'a [&'a str],
    ) -> Dropdown<'a> {
        Dropdown {
            tokens,
            name: name.into(),
            selected,
            options,
        }
    }
}

impl Widget for Dropdown<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let b = super::button::metrics(self.tokens);
        let c = &self.tokens.colors;
        let enabled = ui.is_enabled();
        let fg = enabled_color(c.fg, enabled);
        let font = TextStyle::Button.resolve(ui.style());
        let widest = self
            .options
            .iter()
            .map(|o| {
                ui.painter()
                    .layout_no_wrap((*o).to_string(), font.clone(), fg)
                    .size()
                    .x
            })
            .fold(0.0, f32::max);
        let width = (2.0 * b.padding_x + widest + b.gap + ICON_SIZE).ceil();
        let (rect, mut response) =
            ui.allocate_exact_size(Vec2::new(width, b.height), Sense::click());
        let current = self
            .options
            .get(*self.selected)
            .copied()
            .unwrap_or_default();
        let name = self.name.clone();
        response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, enabled, &name));
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_value(current));

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let radius = CornerRadius::same(b.radius);
            let alpha = if response.is_pointer_button_down_on() {
                0.30
            } else if response.hovered() {
                0.15
            } else {
                0.10
            };
            painter.rect_filled(
                rect,
                radius,
                enabled_color(c.fg.gamma_multiply(alpha), enabled),
            );
            let g = painter.layout_no_wrap(current.to_string(), font, fg);
            painter.galley(
                Pos2::new(rect.min.x + b.padding_x, rect.center().y - g.size().y / 2.0),
                g,
                fg,
            );
            let icon = Rect::from_center_size(
                Pos2::new(rect.max.x - b.padding_x - ICON_SIZE / 2.0, rect.center().y),
                Vec2::splat(ICON_SIZE),
            );
            Icon::ChevronDown.paint(painter, icon, fg);
            focus_ring(painter, self.tokens, &response, rect, radius);
        }

        let tokens = self.tokens;
        let options = self.options;
        let chosen = popover(tokens, &response, |menu| {
            let mut chosen = None;
            for (i, option) in options.iter().enumerate() {
                if menu.radio(option, i == *self.selected, None).clicked() {
                    chosen = Some(i);
                }
            }
            chosen
        })
        .flatten();
        if let Some(i) = chosen
            && i != *self.selected
        {
            *self.selected = i;
            response.mark_changed();
        }
        response
    }
}
