//! The single-line entry: the foreground at 10% with the button radius, a focus ring in the
//! accent color, and an accessible name of its own (entries rarely have a visible label).

use egui::{
    Align2, CornerRadius, FontSelection, Frame, Margin, Response, Stroke, TextEdit, TextStyle, Ui,
    Vec2, Widget,
};

use super::{enabled_color, focus_ring};
use crate::Tokens;

/// Entry metrics from the tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EntryMetrics {
    pub height: f32,
    pub radius: u8,
    pub padding_x: f32,
}

/// The metrics every entry uses.
pub fn metrics(tokens: &Tokens) -> EntryMetrics {
    EntryMetrics {
        height: tokens.spacing.control,
        radius: tokens.radii.button,
        padding_x: 2.0 * tokens.spacing.grid,
    }
}

/// A single-line entry editing `text`.
#[must_use = "add the entry with `ui.add`"]
pub struct Entry<'a> {
    tokens: &'a Tokens,
    text: &'a mut String,
    name: String,
    hint: Option<String>,
    monospace: bool,
    width: Option<f32>,
    trailing: f32,
}

impl<'a> Entry<'a> {
    /// An entry named `name` for assistive technology.
    pub fn new(tokens: &'a Tokens, text: &'a mut String, name: impl Into<String>) -> Entry<'a> {
        Entry {
            tokens,
            text,
            name: name.into(),
            hint: None,
            monospace: false,
            width: None,
            trailing: 0.0,
        }
    }

    /// Dim placeholder text shown while the entry is empty.
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Uses the monospace face, for values (hex, numbers).
    pub fn monospace(mut self) -> Self {
        self.monospace = true;
        self
    }

    /// A fixed width instead of the available width.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Keeps `space` points free at the right end, inside the field, for a button the caller
    /// puts there (such as a dropdown): the text never runs under it.
    pub fn trailing(mut self, space: f32) -> Self {
        self.trailing = space.max(0.0);
        self
    }
}

impl Widget for Entry<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let m = metrics(self.tokens);
        let c = &self.tokens.colors;
        let enabled = ui.is_enabled();
        let width = self.width.unwrap_or_else(|| ui.available_width());
        let radius = CornerRadius::same(m.radius);
        let style = if self.monospace {
            TextStyle::Monospace
        } else {
            TextStyle::Body
        };
        let frame = Frame::new()
            .fill(enabled_color(c.fg.gamma_multiply(0.10), enabled))
            .corner_radius(radius)
            .stroke(Stroke::NONE)
            .inner_margin(Margin {
                left: m.padding_x as i8,
                right: (m.padding_x + self.trailing).min(127.0) as i8,
                top: 0,
                bottom: 0,
            });
        let mut edit = TextEdit::singleline(self.text)
            .frame(frame)
            .font(FontSelection::Style(style))
            .text_color(enabled_color(c.fg, enabled))
            .align(Align2::LEFT_CENTER)
            .min_size(Vec2::new(width, m.height))
            .desired_width(width - 2.0 * m.padding_x - self.trailing);
        if let Some(hint) = self.hint {
            edit = edit.hint_text(hint);
        }
        let response = edit.ui(ui);
        let name = self.name;
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_label(name));
        focus_ring(ui.painter(), self.tokens, &response, response.rect, radius);
        response
    }
}
