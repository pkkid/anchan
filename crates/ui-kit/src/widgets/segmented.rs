//! The segmented control (docs/ux-guidelines.md §5): 2 to 5 exclusive choices in a track, the
//! active one raised in `segment_active_bg` with a soft shadow and a medium label, the others in
//! dim text. Click a segment to choose it; with a segment focused, Left and Right (and Home and
//! End) move the choice and the focus together.

use egui::{
    CornerRadius, FontId, Id, IdSalt, Key, Modifiers, Pos2, Rect, Response, Role, Sense, TextStyle,
    Ui, Vec2, Widget, WidgetInfo,
};

use super::{enabled_color, flat_overlay, focus_ring};
use crate::{Tokens, fonts};

/// Segmented control metrics from the tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SegmentedMetrics {
    /// Height of the track.
    pub height: f32,
    /// Radius of a segment.
    pub radius: u8,
    /// Space between the track's edge and the segments.
    pub inset: f32,
    /// Space left and right of a segment's label.
    pub padding_x: f32,
}

impl SegmentedMetrics {
    /// The track's radius: the segment radius plus the inset, so the corners stay concentric.
    pub fn track_radius(&self) -> u8 {
        self.radius.saturating_add(self.inset as u8)
    }
}

pub fn metrics(tokens: &Tokens) -> SegmentedMetrics {
    SegmentedMetrics {
        height: tokens.spacing.control,
        radius: tokens.radii.segment,
        inset: 3.0,
        padding_x: 4.0 * tokens.spacing.grid,
    }
}

/// A segmented control over `labels`, writing the chosen index to `selected`. The returned
/// response is `changed()` when the choice changed this frame.
#[must_use = "add the control with `ui.add`"]
pub struct Segmented<'a> {
    tokens: &'a Tokens,
    id_salt: IdSalt,
    selected: &'a mut usize,
    labels: &'a [&'a str],
    expand: bool,
}

impl<'a> Segmented<'a> {
    pub fn new(
        tokens: &'a Tokens,
        id_salt: impl egui::AsIdSalt,
        selected: &'a mut usize,
        labels: &'a [&'a str],
    ) -> Segmented<'a> {
        Segmented {
            tokens,
            id_salt: IdSalt::new(id_salt),
            selected,
            labels,
            expand: false,
        }
    }

    /// Stretches the control over the available width, with equal segments (inspector tabs).
    pub fn expand(mut self) -> Self {
        self.expand = true;
        self
    }
}

impl Widget for Segmented<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let m = metrics(self.tokens);
        let c = &self.tokens.colors;
        let enabled = ui.is_enabled();
        let count = self.labels.len().max(1);
        let fg = enabled_color(c.fg, enabled);
        let dim = enabled_color(c.fg_dim, enabled);
        let font = TextStyle::Button.resolve(ui.style());
        // The active label is medium, so size every segment by its medium width: choosing a
        // segment never moves the others.
        let active_font = FontId::new(font.size, fonts::medium());
        let text = ui.painter().clone();
        let layout = |label: &str, font: &FontId, color| {
            text.layout_no_wrap(label.to_string(), font.clone(), color)
        };
        let widest = self
            .labels
            .iter()
            .map(|l| layout(l, &active_font, fg).size().x)
            .fold(0.0, f32::max);
        let segment_w = widest + 2.0 * m.padding_x;
        let natural = segment_w * count as f32 + 2.0 * m.inset;
        let width = if self.expand {
            ui.available_width().max(natural)
        } else {
            natural
        };
        let (track, mut response) =
            ui.allocate_exact_size(Vec2::new(width, m.height), Sense::hover());
        let segment_w = (width - 2.0 * m.inset) / count as f32;

        let base = ui.scope_id().with_salt(self.id_salt);
        let ids: Vec<Id> = (0..self.labels.len()).map(|i| base.with(i)).collect();
        let before = *self.selected;
        let mut segments = Vec::with_capacity(ids.len());
        for (i, id) in ids.iter().enumerate() {
            let rect = Rect::from_min_size(
                Pos2::new(
                    track.min.x + m.inset + segment_w * i as f32,
                    track.min.y + m.inset,
                ),
                Vec2::new(segment_w, m.height - 2.0 * m.inset),
            );
            let r = ui.interact(rect, *id, Sense::click());
            if r.clicked() {
                *self.selected = i;
            }
            segments.push(r);
        }

        // Arrow keys move the choice while a segment has focus, instead of moving focus away.
        let focused = ids
            .iter()
            .position(|id| ui.memory(|mem| mem.has_focus(*id)));
        if let Some(index) = focused {
            ui.memory_mut(|mem| {
                mem.set_focus_lock_filter(
                    ids[index],
                    egui::EventFilter {
                        horizontal_arrows: true,
                        ..Default::default()
                    },
                );
            });
            let last = ids.len() - 1;
            let target = ui.input_mut(|i| {
                if i.consume_key(Modifiers::NONE, Key::ArrowRight) {
                    Some((index + 1).min(last))
                } else if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                    Some(index.saturating_sub(1))
                } else if i.consume_key(Modifiers::NONE, Key::Home) {
                    Some(0)
                } else if i.consume_key(Modifiers::NONE, Key::End) {
                    Some(last)
                } else {
                    None
                }
            });
            if let Some(target) = target {
                *self.selected = target;
                ui.memory_mut(|mem| mem.request_focus(ids[target]));
            }
        }
        if !self.labels.is_empty() {
            *self.selected = (*self.selected).min(self.labels.len() - 1);
        }

        for (i, r) in segments.iter().enumerate() {
            let label = self.labels[i];
            let on = *self.selected == i;
            r.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, on, label));
        }

        if ui.is_rect_visible(track) {
            let painter = ui.painter();
            painter.rect_filled(
                track,
                CornerRadius::same(m.track_radius()),
                c.segment_track_bg,
            );
            let radius = CornerRadius::same(m.radius);
            for (i, (r, label)) in segments.iter().zip(self.labels).enumerate() {
                let on = *self.selected == i;
                if on {
                    painter.add(self.tokens.shadows.small.as_shape(r.rect, radius));
                    painter.rect_filled(r.rect, radius, c.segment_active_bg);
                } else if let Some(fill) = flat_overlay(self.tokens, r) {
                    painter.rect_filled(r.rect, radius, fill);
                }
                let (galley, color) = if on {
                    (layout(label, &active_font, fg), fg)
                } else {
                    (layout(label, &font, dim), dim)
                };
                let pos = r.rect.center() - galley.size() / 2.0;
                painter.galley(pos, galley, color);
                focus_ring(painter, self.tokens, r, r.rect, radius);
            }
        }

        for r in segments {
            response = response.union(r);
        }
        if *self.selected != before {
            response.mark_changed();
        }
        response
    }
}
