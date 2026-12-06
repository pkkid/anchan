//! Swatches (docs/ux-guidelines.md §5): a rounded square or circle of one color with a faint
//! ring, a selected ring (2 pt foreground outside a 3 pt gap), a name and hex tooltip, and
//! drag and drop of colors. [`SwatchStrip`] lays swatches out in a row (the tray), and
//! [`SwatchGrid`] in wrapped rows (palettes).
//!
//! Like every ui-kit widget, swatches only report: a click, or a color dropped on them.
//! Translucent colors sit over the checkerboard.

use anchan_color::Format;
use anchan_core::Color;
use egui::{
    CornerRadius, Id, IdSalt, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};

use crate::tokens::Tokens;
use crate::widgets::checker::{color32, paint_checker};

/// Room kept around each swatch for the selected ring: the 3 pt gap plus the 2 pt ring.
pub const RING_OUTSET: f32 = 5.0;

/// The drag-and-drop payload for a color.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DraggedColor {
    pub color: Color,
    /// The widget the drag started on, so a drop back onto it is ignored.
    pub source: Id,
}

/// A rounded square or a circle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SwatchShape {
    #[default]
    Rounded,
    Round,
}

/// What [`Swatch::show`] returns.
#[derive(Debug)]
pub struct SwatchOutput {
    pub response: Response,
    /// A color dragged from elsewhere and released on this swatch.
    pub dropped: Option<Color>,
}

/// One color swatch.
#[derive(Debug, Clone, Copy)]
pub struct Swatch<'a> {
    tokens: &'a Tokens,
    color: Color,
    name: Option<&'a str>,
    size: f32,
    shape: SwatchShape,
    selected: bool,
    drops: bool,
}

/// The tooltip and accessible text of a color: its name, if any, and its hex.
pub fn describe(color: Color, name: Option<&str>) -> String {
    let hex = Format::Hex.write(color);
    match name {
        Some(name) if !name.is_empty() => format!("{name}\n{hex}"),
        _ => hex,
    }
}

impl<'a> Swatch<'a> {
    /// A 30 pt rounded swatch of `color`.
    pub fn new(tokens: &'a Tokens, color: Color) -> Self {
        Swatch {
            tokens,
            color,
            name: None,
            size: 30.0,
            shape: SwatchShape::Rounded,
            selected: false,
            drops: true,
        }
    }

    /// The color's name, shown in the tooltip and used as the accessible label.
    pub fn name(mut self, name: Option<&'a str>) -> Self {
        self.name = name;
        self
    }

    /// Side (or diameter) in points.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn shape(mut self, shape: SwatchShape) -> Self {
        self.shape = shape;
        self
    }

    /// Draws the selected ring.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Takes no dropped color: no drop ring while a color is dragged over it and no
    /// [`SwatchOutput::dropped`]. For a layout that places dropped colors itself (it can still
    /// be dragged).
    pub fn no_drop(mut self) -> Self {
        self.drops = false;
        self
    }

    /// Allocates the swatch plus [`RING_OUTSET`] on each side, paints it and handles drag and
    /// drop.
    pub fn show(self, ui: &mut Ui) -> SwatchOutput {
        let t = self.tokens;
        let outer = Vec2::splat(self.size + 2.0 * RING_OUTSET);
        let (rect, response) = ui.allocate_exact_size(outer, Sense::click_and_drag());
        let body = rect.shrink(RING_OUTSET);
        let text = describe(self.color, self.name);
        let label = self
            .name
            .filter(|n| !n.is_empty())
            .map_or_else(|| Format::Hex.write(self.color), str::to_string);
        let selected = self.selected;
        response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, selected, &label));
        let response = response.on_hover_text(text.clone());
        // Names show on focus as well as hover (docs/ux-guidelines.md §9).
        if response.has_focus() && !response.hovered() {
            response.show_tooltip_text(text);
        }

        response.dnd_set_drag_payload(DraggedColor {
            color: self.color,
            source: response.id,
        });
        let hovering = self.drops
            && response
                .dnd_hover_payload::<DraggedColor>()
                .is_some_and(|p| p.source != response.id);
        let dropped = response
            .dnd_release_payload::<DraggedColor>()
            .filter(|p| self.drops && p.source != response.id)
            .map(|p| p.color);

        paint(ui, t, body, self.shape, self.color, response.id);
        let ring = if hovering || response.has_focus() {
            Some(t.colors.accent_fg)
        } else if self.selected {
            Some(t.colors.fg)
        } else {
            None
        };
        if let Some(color) = ring {
            let outset = body.expand(RING_OUTSET - 1.0);
            let radius = corner(t, self.shape, outset.width());
            ui.painter()
                .rect_stroke(outset, radius, Stroke::new(2.0, color), StrokeKind::Middle);
        }
        SwatchOutput { response, dropped }
    }
}

/// The corner radius of a swatch `size` points wide.
fn corner(t: &Tokens, shape: SwatchShape, size: f32) -> CornerRadius {
    let r = match shape {
        SwatchShape::Rounded => t.radii.swatch(size),
        SwatchShape::Round => size / 2.0,
    };
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

/// Paints a swatch body: shadow, checkerboard if translucent, the color and a faint ring.
fn paint(ui: &Ui, t: &Tokens, body: Rect, shape: SwatchShape, color: Color, id: Id) {
    let radius = corner(t, shape, body.width());
    let painter = ui.painter();
    painter.add(t.shadows.small.as_shape(body, radius));
    if color.a() < 1.0 {
        paint_checker(painter, id.with("checker"), body, radius, t);
    }
    painter.rect_filled(body, radius, color32(color));
    painter.rect_stroke(
        body,
        radius,
        Stroke::new(1.0, t.colors.border),
        StrokeKind::Inside,
    );
}

/// One swatch in a strip or grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwatchItem<'a> {
    pub color: Color,
    pub name: Option<&'a str>,
}

/// A color dropped on a strip or grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwatchDrop {
    pub color: Color,
    /// The swatch it landed on, or `None` for the space around them (add it).
    pub onto: Option<usize>,
}

/// What a strip or grid reports.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct SwatchSetOutput {
    /// The swatch clicked this frame.
    pub clicked: Option<usize>,
    /// A color dropped on the set this frame.
    pub dropped: Option<SwatchDrop>,
}

/// Swatches in one row, such as the tray.
#[derive(Debug, Clone)]
pub struct SwatchStrip<'a> {
    set: Set<'a>,
}

/// Swatches in rows of `columns`, such as a palette.
#[derive(Debug, Clone)]
pub struct SwatchGrid<'a> {
    set: Set<'a>,
    columns: usize,
}

/// What a strip and a grid share: the items and how each swatch looks.
#[derive(Debug, Clone)]
struct Set<'a> {
    tokens: &'a Tokens,
    items: &'a [SwatchItem<'a>],
    selected: Option<usize>,
    size: f32,
    shape: SwatchShape,
    id_salt: IdSalt,
}

impl<'a> Set<'a> {
    fn new(tokens: &'a Tokens, items: &'a [SwatchItem<'a>], salt: &str) -> Self {
        Set {
            tokens,
            items,
            selected: None,
            size: 30.0,
            shape: SwatchShape::Rounded,
            id_salt: IdSalt::new(salt),
        }
    }

    fn show(&self, ui: &mut Ui, columns: usize) -> SwatchSetOutput {
        let mut out = SwatchSetOutput::default();
        let id = ui.scope_id().with(self.id_salt);
        let inner = ui.push_id(id, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let cell = self.size + 2.0 * RING_OUTSET;
            ui.vertical(|ui| {
                // Keep every column, filled or not, so the empty cells take drops.
                ui.set_min_width(cell * columns.max(1) as f32);
                // An empty set still keeps one row, so the first color can be dropped in.
                ui.set_min_height(cell);
                for (row, chunk) in self.items.chunks(columns.max(1)).enumerate() {
                    ui.horizontal(|ui| {
                        for (col, item) in chunk.iter().enumerate() {
                            let index = row * columns.max(1) + col;
                            let shown = ui.push_id(index, |ui| {
                                Swatch::new(self.tokens, item.color)
                                    .name(item.name)
                                    .size(self.size)
                                    .shape(self.shape)
                                    .selected(self.selected == Some(index))
                                    .show(ui)
                            });
                            let s = shown.inner;
                            if s.response.clicked() {
                                out.clicked = Some(index);
                            }
                            if let Some(color) = s.dropped {
                                out.dropped = Some(SwatchDrop {
                                    color,
                                    onto: Some(index),
                                });
                            }
                        }
                    });
                }
            })
            .response
        });
        // The space around the swatches takes drops that missed every swatch.
        let area = ui.interact(inner.inner.rect, id.with("drop"), Sense::hover());
        if let Some(p) = area.dnd_release_payload::<DraggedColor>() {
            out.dropped = Some(SwatchDrop {
                color: p.color,
                onto: None,
            });
        }
        out
    }
}

/// The builder methods a strip and a grid share, writing through to their [`Set`].
macro_rules! set_builders {
    () => {
        /// The selected swatch, drawn with the selected ring.
        pub fn selected(mut self, index: Option<usize>) -> Self {
            self.set.selected = index;
            self
        }

        /// Each swatch's side in points.
        pub fn size(mut self, size: f32) -> Self {
            self.set.size = size;
            self
        }

        pub fn shape(mut self, shape: SwatchShape) -> Self {
            self.set.shape = shape;
            self
        }

        /// Distinguishes two sets in one `Ui`.
        pub fn id_salt(mut self, salt: impl egui::AsIdSalt) -> Self {
            self.set.id_salt = IdSalt::new(salt);
            self
        }
    };
}

impl<'a> SwatchStrip<'a> {
    /// A strip of `items`, 30 pt rounded swatches by default.
    pub fn new(tokens: &'a Tokens, items: &'a [SwatchItem<'a>]) -> Self {
        SwatchStrip {
            set: Set::new(tokens, items, "anchan-swatch-strip"),
        }
    }

    set_builders!();

    /// Lays the swatches out in one row and reports a click or a drop.
    pub fn show(&self, ui: &mut Ui) -> SwatchSetOutput {
        self.set.show(ui, self.set.items.len())
    }
}

impl<'a> SwatchGrid<'a> {
    /// A grid of `items` in rows of `columns`, 30 pt rounded swatches by default.
    pub fn new(tokens: &'a Tokens, items: &'a [SwatchItem<'a>], columns: usize) -> Self {
        SwatchGrid {
            set: Set::new(tokens, items, "anchan-swatch-grid"),
            columns,
        }
    }

    set_builders!();

    /// Lays the swatches out in rows and reports a click or a drop.
    pub fn show(&self, ui: &mut Ui) -> SwatchSetOutput {
        self.set.show(ui, self.columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describe_names_and_hex() {
        let c = Color::from_rgba8(0x35, 0x84, 0xe4, 255);
        assert_eq!(describe(c, Some("Anchan Blue")), "Anchan Blue\n#3584E4");
        assert_eq!(describe(c, None), "#3584E4");
        assert_eq!(describe(c, Some("")), "#3584E4");
    }
}
