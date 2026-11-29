//! Cards of rows, libadwaita's boxed list (docs/ux-guidelines.md §5): a rounded card holding
//! rows 46 px tall (56 with a subtitle), split by thin separators. Each row has a title, an
//! optional subtitle and a trailing switch, value, button or chevron.

use egui::{
    Align, CornerRadius, Layout, Pos2, Rect, Response, Role, Sense, Shape, Stroke, TextStyle, Ui,
    UiBuilder, Vec2,
};

use super::button::{Button, ICON_SIZE, Icon};
use super::switch::Switch;
use super::{enabled_color, flat_overlay, focus_ring};
use crate::Tokens;

/// Card metrics from the tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardMetrics {
    pub radius: u8,
    /// A row with a title only.
    pub row: f32,
    /// A row with a subtitle.
    pub row_subtitle: f32,
    /// Space left and right of a row's content.
    pub padding_x: f32,
}

pub fn metrics(tokens: &Tokens) -> CardMetrics {
    CardMetrics {
        radius: tokens.radii.card,
        row: tokens.spacing.row,
        row_subtitle: tokens.spacing.row_subtitle,
        padding_x: 3.0 * tokens.spacing.grid,
    }
}

/// What sits at the end of a row.
pub enum Trailing<'a> {
    None,
    /// A switch, named by the row's title.
    Switch(&'a mut bool),
    /// A dim value.
    Value(String),
    /// A raised button with this label.
    Button(String),
    /// A chevron: the whole row is activatable and opens something.
    Chevron,
}

/// One row of a card.
pub struct Row<'a> {
    title: String,
    subtitle: Option<String>,
    trailing: Trailing<'a>,
}

impl<'a> Row<'a> {
    pub fn new(title: impl Into<String>) -> Row<'a> {
        Row {
            title: title.into(),
            subtitle: None,
            trailing: Trailing::None,
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn switch(mut self, on: &'a mut bool) -> Self {
        self.trailing = Trailing::Switch(on);
        self
    }

    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.trailing = Trailing::Value(value.into());
        self
    }

    pub fn button(mut self, label: impl Into<String>) -> Self {
        self.trailing = Trailing::Button(label.into());
        self
    }

    pub fn chevron(mut self) -> Self {
        self.trailing = Trailing::Chevron;
        self
    }
}

/// A card of rows. Show it with [`Card::show`] and add rows with [`CardUi::row`].
pub struct Card<'t> {
    tokens: &'t Tokens,
}

/// The inside of a card while it is being shown.
pub struct CardUi<'u, 't> {
    ui: &'u mut Ui,
    tokens: &'t Tokens,
    rows: Vec<Rect>,
    /// Rows to tint (hovered or pressed activatable rows), drawn under the content.
    overlays: Vec<(usize, egui::Color32)>,
}

impl<'t> Card<'t> {
    pub fn new(tokens: &'t Tokens) -> Card<'t> {
        Card { tokens }
    }

    /// Shows the card over the available width. `add_rows` adds its rows.
    pub fn show<R>(self, ui: &mut Ui, add_rows: impl FnOnce(&mut CardUi<'_, 't>) -> R) -> R {
        let m = metrics(self.tokens);
        let background = ui.painter().add(Shape::Noop);
        let inner = ui
            .scope(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut card = CardUi {
                    ui,
                    tokens: self.tokens,
                    rows: Vec::new(),
                    overlays: Vec::new(),
                };
                let inner = add_rows(&mut card);
                (inner, card.rows, card.overlays)
            })
            .inner;
        let (inner, rows, overlays) = inner;
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
            return inner;
        };
        let rect = first.union(*last);
        let c = &self.tokens.colors;
        let r = m.radius;
        let radius = CornerRadius::same(r);
        let mut shapes = vec![
            Shape::Rect(self.tokens.shadows.small.as_shape(rect, radius)),
            Shape::rect_filled(rect, radius, c.card_bg),
        ];
        let n = rows.len();
        for (i, color) in overlays {
            let top = if i == 0 { r } else { 0 };
            let bottom = if i + 1 == n { r } else { 0 };
            let radius = CornerRadius {
                nw: top,
                ne: top,
                sw: bottom,
                se: bottom,
            };
            shapes.push(Shape::rect_filled(rows[i], radius, color));
        }
        for row in rows.iter().skip(1) {
            shapes.push(Shape::hline(
                row.x_range(),
                row.top(),
                Stroke::new(1.0, c.border),
            ));
        }
        ui.painter().set(background, Shape::Vec(shapes));
        inner
    }
}

impl CardUi<'_, '_> {
    /// Adds a row. The response is `clicked()` for an activatable (chevron) row or its button,
    /// and `changed()` when its switch flipped.
    pub fn row(&mut self, row: Row<'_>) -> Response {
        let tokens = self.tokens;
        let m = metrics(tokens);
        let c = &tokens.colors;
        let ui = &mut *self.ui;
        let enabled = ui.is_enabled();
        let height = if row.subtitle.is_some() {
            m.row_subtitle
        } else {
            m.row
        };
        let activatable = matches!(row.trailing, Trailing::Chevron);
        let sense = if activatable {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, mut response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), sense);
        let index = self.rows.len();
        self.rows.push(rect);
        if activatable && let Some(fill) = flat_overlay(tokens, &response) {
            self.overlays.push((index, fill));
        }

        let content = rect.shrink2(Vec2::new(m.padding_x, 0.0));
        let mut trailing_w = 0.0;
        let mut trailing_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(content)
                .layout(Layout::right_to_left(Align::Center)),
        );
        let title = row.title.clone();
        let row_id = response.id;
        let row_response = response.clone();
        let mut switch_id = None;
        match row.trailing {
            Trailing::None => {}
            Trailing::Switch(on) => {
                let r = trailing_ui.add(Switch::new(tokens, on, &title));
                switch_id = Some(r.id);
                trailing_w = r.rect.width();
                if r.changed() {
                    response.mark_changed();
                }
            }
            Trailing::Value(value) => {
                let galley = trailing_ui.painter().layout_no_wrap(
                    value.clone(),
                    TextStyle::Body.resolve(trailing_ui.style()),
                    enabled_color(c.fg_dim, enabled),
                );
                let size = galley.size();
                let pos = Pos2::new(content.max.x - size.x, rect.center().y - size.y / 2.0);
                trailing_ui.painter().galley(pos, galley, c.fg_dim);
                trailing_w = size.x;
                ui.ctx()
                    .accesskit_node_builder(row_id, |node| node.set_value(value));
            }
            Trailing::Button(label) => {
                let r = trailing_ui.add(Button::new(tokens, label));
                trailing_w = r.rect.width();
                response = response.union(r);
            }
            Trailing::Chevron => {
                let icon = Rect::from_center_size(
                    Pos2::new(content.max.x - ICON_SIZE / 2.0, rect.center().y),
                    Vec2::splat(ICON_SIZE),
                );
                Icon::ChevronRight.paint(ui.painter(), icon, enabled_color(c.fg_dim, enabled));
                trailing_w = ICON_SIZE;
                let row_title = title.clone();
                response
                    .widget_info(|| egui::WidgetInfo::labeled(Role::Button, enabled, &row_title));
            }
        }

        // The row names itself by its title, except a switch row, whose switch carries the
        // title; the subtitle is the description of whichever node is named.
        if !activatable && switch_id.is_none() {
            row_response.widget_info(|| egui::WidgetInfo::labeled(Role::Row, enabled, &title));
        }
        if let Some(sub) = &row.subtitle {
            let named = switch_id.unwrap_or(row_id);
            let sub = sub.clone();
            ui.ctx()
                .accesskit_node_builder(named, |node| node.set_description(sub));
        }

        // Title and subtitle, left-aligned and centered as a block.
        let text_w = (content.width() - trailing_w - 2.0 * tokens.spacing.grid).max(0.0);
        let painter = ui.painter();
        let title_g = painter.layout(
            row.title,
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
        if activatable {
            focus_ring(
                painter,
                tokens,
                &response,
                rect.shrink(2.0),
                CornerRadius::same(tokens.radii.button),
            );
        }
        response
    }
}
