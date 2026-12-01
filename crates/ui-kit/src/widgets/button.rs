//! Buttons (docs/ux-guidelines.md §5, §9): flat, raised, accent and destructive, with a label,
//! an [`Icon`], or both. An icon-only button always has a tooltip and an accessible name, so
//! there is no way to build one without a name.

use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Response, Role, Sense,
    Shape, Stroke, StrokeKind, TextStyle, Ui, Vec2, Widget, WidgetInfo,
};

use super::checker::mix;
use super::{enabled_color, flat_overlay, focus_ring, on_fill, raised_fill};
use crate::Tokens;

/// Icons are drawn in a 16 px box.
pub const ICON_SIZE: f32 = 16.0;

/// The 16 px icon box centered on `center`.
pub(crate) fn icon_box(center: Pos2) -> Rect {
    Rect::from_center_size(center, Vec2::splat(ICON_SIZE))
}

/// The symbolic icons. The window and menu chrome (`Close` to `Plus`) is drawn as strokes; the
/// tool, layer and OSD icons and `Copy` come from the bundled Material Symbols Rounded subset
/// ([`crate::fonts::ICONS`]). Both draw in the current text color in a 16 px box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Close,
    Minimize,
    Maximize,
    Menu,
    ChevronRight,
    ChevronDown,
    Check,
    Plus,
    /// Copy (`content_copy`).
    Copy,
    /// The select tool (`arrow_selector_tool`).
    Select,
    /// The pen tool (`stylus`).
    Pen,
    /// The highlighter tool (`ink_highlighter`).
    Highlighter,
    /// The line tool (`pen_size_2`).
    Line,
    /// The arrow tool (`north_east`).
    Arrow,
    /// The rectangle tool (`rectangle`).
    Rectangle,
    /// The oval tool (`circle`).
    Oval,
    /// The text tool (`title`).
    Text,
    /// The number badge tool (`counter_1`).
    Number,
    /// The hide (blur and pixelate) tool (`blur_on`).
    Hide,
    /// The crop tool (`crop`).
    Crop,
    /// The eyedropper tool (`colorize`).
    Eyedropper,
    /// Undo (`undo`).
    Undo,
    /// Redo (`redo`).
    Redo,
    /// Delete (`delete`).
    Delete,
    /// Zoom in (`zoom_in`).
    ZoomIn,
    /// Zoom out (`zoom_out`).
    ZoomOut,
    /// Zoom to fit (`fit_screen`).
    ZoomFit,
    /// Zoom to actual size, 1:1 (`photo_size_select_actual`).
    ZoomActual,
    /// Crop the whole export rather than the screenshot (`crop_free`).
    CropExport,
    /// Apply a pending change, such as a crop (`check`).
    Apply,
    /// Reset a pending change (`restart_alt`).
    Reset,
    /// The color editor view (`tune`).
    Adjust,
    /// The palettes view (`palette`).
    Palettes,
    /// Switch to the full window (`open_in_full`).
    Expand,
    /// Switch to the mini window (`close_fullscreen`).
    Collapse,
    /// Save (`download`).
    Save,
    /// A new capture (`photo_camera`).
    Camera,
}

impl Icon {
    /// Every icon, for galleries and tests.
    pub const ALL: [Icon; 37] = [
        Icon::Close,
        Icon::Minimize,
        Icon::Maximize,
        Icon::Menu,
        Icon::ChevronRight,
        Icon::ChevronDown,
        Icon::Check,
        Icon::Plus,
        Icon::Copy,
        Icon::Select,
        Icon::Pen,
        Icon::Highlighter,
        Icon::Line,
        Icon::Arrow,
        Icon::Rectangle,
        Icon::Oval,
        Icon::Text,
        Icon::Number,
        Icon::Hide,
        Icon::Crop,
        Icon::Eyedropper,
        Icon::Undo,
        Icon::Redo,
        Icon::Delete,
        Icon::ZoomIn,
        Icon::ZoomOut,
        Icon::ZoomFit,
        Icon::ZoomActual,
        Icon::CropExport,
        Icon::Apply,
        Icon::Reset,
        Icon::Adjust,
        Icon::Palettes,
        Icon::Expand,
        Icon::Collapse,
        Icon::Save,
        Icon::Camera,
    ];

    /// The Material Symbols code point of a font icon, or `None` for a stroked one. Each is
    /// listed in `assets/icons/icons.txt`, which `scripts/icon-subset.py` reads.
    pub fn symbol(self) -> Option<char> {
        Some(match self {
            Icon::Close
            | Icon::Minimize
            | Icon::Maximize
            | Icon::Menu
            | Icon::ChevronRight
            | Icon::ChevronDown
            | Icon::Check
            | Icon::Plus => return None,
            Icon::Copy => '\u{e14d}',
            Icon::Select => '\u{f82f}',
            Icon::Pen => '\u{f604}',
            Icon::Highlighter => '\u{e6d1}',
            Icon::Line => '\u{f754}',
            Icon::Arrow => '\u{f1e1}',
            Icon::Rectangle => '\u{eb54}',
            Icon::Oval => '\u{ef4a}',
            Icon::Text => '\u{e264}',
            Icon::Number => '\u{f784}',
            Icon::Hide => '\u{e3a5}',
            Icon::Crop => '\u{e3be}',
            Icon::Eyedropper => '\u{e3b8}',
            Icon::Undo => '\u{e166}',
            Icon::Redo => '\u{e15a}',
            Icon::Delete => '\u{e92e}',
            Icon::ZoomIn => '\u{e8ff}',
            Icon::ZoomOut => '\u{e900}',
            Icon::ZoomFit => '\u{ea10}',
            Icon::ZoomActual => '\u{e693}',
            Icon::CropExport => '\u{e3c2}',
            Icon::Apply => '\u{e668}',
            Icon::Reset => '\u{f053}',
            Icon::Adjust => '\u{e429}',
            Icon::Palettes => '\u{e40a}',
            Icon::Expand => '\u{f1ce}',
            Icon::Collapse => '\u{f1cf}',
            Icon::Save => '\u{f090}',
            Icon::Camera => '\u{e412}',
        })
    }

    /// Draws the icon centered in `rect` in `color`.
    pub fn paint(self, painter: &Painter, rect: Rect, color: Color32) {
        if let Some(symbol) = self.symbol() {
            // The symbols sit centered in their em square, which is the row's middle, so a
            // centered 16 px row is the 16 px icon box.
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                symbol,
                FontId::new(ICON_SIZE, FontFamily::Name(crate::fonts::ICONS.into())),
                color,
            );
            return;
        }
        let r = icon_box(rect.center());
        let p = |x: f32, y: f32| r.min + Vec2::new(x, y) * (r.width() / ICON_SIZE);
        let stroke = Stroke::new(1.5, color);
        let line = |points: Vec<Pos2>| painter.add(Shape::line(points, stroke));
        match self {
            Icon::Close => {
                line(vec![p(4.0, 4.0), p(12.0, 12.0)]);
                line(vec![p(12.0, 4.0), p(4.0, 12.0)]);
            }
            Icon::Minimize => {
                line(vec![p(4.0, 11.5), p(12.0, 11.5)]);
            }
            Icon::Maximize => {
                painter.rect_stroke(
                    Rect::from_min_max(p(4.0, 4.0), p(12.0, 12.0)),
                    CornerRadius::same(1),
                    stroke,
                    StrokeKind::Middle,
                );
            }
            Icon::Menu => {
                for y in [4.5, 8.0, 11.5] {
                    line(vec![p(3.0, y), p(13.0, y)]);
                }
            }
            Icon::ChevronRight => {
                line(vec![p(6.0, 4.0), p(10.0, 8.0), p(6.0, 12.0)]);
            }
            Icon::ChevronDown => {
                line(vec![p(4.0, 6.0), p(8.0, 10.0), p(12.0, 6.0)]);
            }
            Icon::Check => {
                line(vec![p(3.5, 8.5), p(6.5, 11.5), p(12.5, 4.5)]);
            }
            Icon::Plus => {
                line(vec![p(8.0, 3.0), p(8.0, 13.0)]);
                line(vec![p(3.0, 8.0), p(13.0, 8.0)]);
            }
            // Drawn from the font above.
            _ => {}
        }
    }
}

/// How a button is filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ButtonKind {
    /// No fill until hovered. Header bars, OSD pills and icon buttons.
    Flat,
    /// The foreground at 10% (15% hovered, 30% pressed). The default for text buttons.
    Raised,
    /// The accent fill. The one primary action of a view.
    Accent,
    /// The destructive fill. Discard and Delete.
    Destructive,
}

/// Button metrics from the tokens (docs/ux-guidelines.md §4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonMetrics {
    /// Height, and the width of an icon-only button.
    pub height: f32,
    /// Corner radius.
    pub radius: u8,
    /// Space left and right of the content.
    pub padding_x: f32,
    /// Space between an icon and its label.
    pub gap: f32,
}

/// The metrics every button uses.
pub fn metrics(tokens: &Tokens) -> ButtonMetrics {
    ButtonMetrics {
        height: tokens.spacing.control,
        radius: tokens.radii.button,
        padding_x: 3.0 * tokens.spacing.grid,
        gap: 2.0 * tokens.spacing.grid,
    }
}

/// A button. Build it with [`Button::new`] (a label) or [`Button::icon`] (an icon and a name),
/// then add it with `ui.add`.
#[must_use = "add the button with `ui.add`"]
pub struct Button<'t> {
    tokens: &'t Tokens,
    label: Option<String>,
    icon: Option<Icon>,
    name: String,
    shortcut: Option<String>,
    kind: ButtonKind,
    selected: bool,
    min_width: f32,
}

impl<'t> Button<'t> {
    /// A raised text button. Its label is its accessible name.
    pub fn new(tokens: &'t Tokens, label: impl Into<String>) -> Button<'t> {
        let label = label.into();
        Button {
            tokens,
            name: label.clone(),
            label: Some(label),
            icon: None,
            shortcut: None,
            kind: ButtonKind::Raised,
            selected: false,
            min_width: 0.0,
        }
    }

    /// A flat, square icon button. `name` is its accessible name and its tooltip, and should be
    /// the label of the command it runs (docs/ux-guidelines.md §9).
    pub fn icon(tokens: &'t Tokens, icon: Icon, name: impl Into<String>) -> Button<'t> {
        Button {
            tokens,
            label: None,
            icon: Some(icon),
            name: name.into(),
            shortcut: None,
            kind: ButtonKind::Flat,
            selected: false,
            min_width: 0.0,
        }
    }

    /// Adds a leading icon to a text button.
    pub fn with_icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// How the button is filled.
    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    /// [`ButtonKind::Flat`].
    pub fn flat(self) -> Self {
        self.kind(ButtonKind::Flat)
    }

    /// [`ButtonKind::Raised`].
    pub fn raised(self) -> Self {
        self.kind(ButtonKind::Raised)
    }

    /// [`ButtonKind::Accent`].
    pub fn accent(self) -> Self {
        self.kind(ButtonKind::Accent)
    }

    /// [`ButtonKind::Destructive`].
    pub fn destructive(self) -> Self {
        self.kind(ButtonKind::Destructive)
    }

    /// The key that runs the same command, shown in the tooltip after the name.
    pub fn shortcut(mut self, keys: impl Into<String>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }

    /// Draws a flat button as on (a toggle, such as the pin).
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Makes the button at least this wide (dialog responses share the width).
    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    /// The tooltip: the name and shortcut of an icon button, or the shortcut of a text button.
    pub fn tooltip(&self) -> Option<String> {
        match (&self.label, &self.shortcut) {
            (None, None) => Some(self.name.clone()),
            (_, Some(keys)) => Some(format!("{}  {keys}", self.name)),
            (Some(_), None) => None,
        }
    }

    /// The text and icon color.
    fn content_color(&self) -> Color32 {
        match self.kind {
            ButtonKind::Flat | ButtonKind::Raised => self.tokens.colors.fg,
            ButtonKind::Accent | ButtonKind::Destructive => on_fill(self.tokens),
        }
    }

    /// The fill for the button's current state.
    fn fill(&self, response: &Response) -> Option<Color32> {
        let c = &self.tokens.colors;
        let pressed = response.is_pointer_button_down_on();
        match self.kind {
            ButtonKind::Flat if self.selected => {
                Some(c.fg.gamma_multiply(if pressed { 0.30 } else { 0.15 }))
            }
            ButtonKind::Flat => flat_overlay(self.tokens, response),
            ButtonKind::Raised => Some(raised_fill(self.tokens, response)),
            ButtonKind::Accent | ButtonKind::Destructive => {
                let base = if self.kind == ButtonKind::Accent {
                    c.accent_bg
                } else {
                    c.destructive_bg
                };
                let tint = on_fill(self.tokens);
                Some(if pressed {
                    blend(base, c.shadow, 0.3)
                } else if response.hovered() {
                    blend(base, tint, 0.1)
                } else {
                    base
                })
            }
        }
    }
}

/// `over` laid on `base` at `amount` (0 to 1), keeping `base`'s alpha and ignoring `over`'s.
fn blend(base: Color32, over: Color32, amount: f32) -> Color32 {
    let [r, g, b, _] = mix(base, over, amount).to_array();
    Color32::from_rgba_unmultiplied(r, g, b, base.a())
}

impl Widget for Button<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let m = metrics(self.tokens);
        let enabled = ui.is_enabled();
        let color = enabled_color(self.content_color(), enabled);
        let font: FontId = TextStyle::Button.resolve(ui.style());
        let galley = self
            .label
            .as_ref()
            .map(|label| ui.painter().layout_no_wrap(label.clone(), font, color));
        let width = match &galley {
            None => m.height,
            Some(g) => {
                let icon = if self.icon.is_some() {
                    ICON_SIZE + m.gap
                } else {
                    0.0
                };
                (2.0 * m.padding_x + icon + g.size().x).ceil()
            }
        }
        .max(self.min_width);
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, m.height), Sense::click());
        let name = self.name.clone();
        let selected = self.selected;
        response.widget_info(|| {
            if selected {
                WidgetInfo::selected(Role::Button, enabled, true, &name)
            } else {
                WidgetInfo::labeled(Role::Button, enabled, &name)
            }
        });

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let radius = CornerRadius::same(m.radius);
            if let Some(fill) = self.fill(&response) {
                painter.rect_filled(rect, radius, enabled_color(fill, enabled));
            }
            let content_w = galley.as_ref().map_or(ICON_SIZE, |g| {
                g.size().x + self.icon.map_or(0.0, |_| ICON_SIZE + m.gap)
            });
            let mut x = rect.center().x - content_w / 2.0;
            if let Some(icon) = self.icon {
                let icon_rect = Rect::from_min_size(
                    Pos2::new(x, rect.center().y - ICON_SIZE / 2.0),
                    Vec2::splat(ICON_SIZE),
                );
                icon.paint(painter, icon_rect, color);
                x += ICON_SIZE + m.gap;
            }
            if let Some(g) = galley {
                let pos = Pos2::new(x, rect.center().y - g.size().y / 2.0);
                painter.galley(pos, g, color);
            }
            focus_ring(painter, self.tokens, &response, rect, radius);
        }

        match self.tooltip() {
            Some(tip) => response.on_hover_text(tip),
            None => response,
        }
    }
}
