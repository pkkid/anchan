//! The on/off switch: a pill track, accent when on, with a round knob. Click, Space or Enter
//! toggles it.

use egui::{CornerRadius, Pos2, Response, Role, Sense, Ui, Vec2, Widget, WidgetInfo};

use super::{enabled_color, focus_ring, paint_knob};
use crate::Tokens;

/// Switch metrics (libadwaita's 46 × 26 track and 20 px knob).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwitchMetrics {
    pub width: f32,
    pub height: f32,
    /// Diameter of the knob.
    pub knob: f32,
}

/// The metrics every switch uses.
pub fn metrics(tokens: &Tokens) -> SwitchMetrics {
    let g = tokens.spacing.grid;
    SwitchMetrics {
        width: 11.5 * g,
        height: 6.5 * g,
        knob: 5.0 * g,
    }
}

/// A switch bound to `on`, named `name` for assistive technology (usually its row's title).
#[must_use = "add the switch with `ui.add`"]
pub struct Switch<'a> {
    tokens: &'a Tokens,
    on: &'a mut bool,
    name: String,
}

impl<'a> Switch<'a> {
    /// A switch flipping `on` when clicked.
    pub fn new(tokens: &'a Tokens, on: &'a mut bool, name: impl Into<String>) -> Switch<'a> {
        Switch {
            tokens,
            on,
            name: name.into(),
        }
    }
}

impl Widget for Switch<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let m = metrics(self.tokens);
        let c = &self.tokens.colors;
        let enabled = ui.is_enabled();
        let (rect, mut response) =
            ui.allocate_exact_size(Vec2::new(m.width, m.height), Sense::click());
        if response.clicked() {
            *self.on = !*self.on;
            response.mark_changed();
        }
        let on = *self.on;
        let name = self.name;
        response.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, on, &name));

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let radius = CornerRadius::same((m.height / 2.0) as u8);
            let track = if on {
                c.accent_bg
            } else if response.hovered() {
                c.fg.gamma_multiply(0.25)
            } else {
                c.fg.gamma_multiply(0.20)
            };
            painter.rect_filled(rect, radius, enabled_color(track, enabled));
            let inset = (m.height - m.knob) / 2.0;
            let x = if on {
                rect.max.x - inset - m.knob / 2.0
            } else {
                rect.min.x + inset + m.knob / 2.0
            };
            let center = Pos2::new(x, rect.center().y);
            paint_knob(painter, self.tokens, center, m.knob, enabled);
            focus_ring(painter, self.tokens, &response, rect, radius);
        }
        response
    }
}
