//! The inspector controls the Style and Frame tabs share: section captions, the dim note, the
//! value slider (docs/ux-guidelines.md §5), the colors dropdown ([`ColorSource`]: the basic
//! colors or a palette) and the row of its color swatches with "+" for a custom color. They
//! only draw and report what the user did; the tabs turn that into commands.

use anchan_core::Color;
use anchan_ui_kit::Tokens;
use anchan_ui_kit::widgets::swatch::{Swatch, SwatchShape};
use anchan_ui_kit::widgets::{Button, Dropdown, Entry, Icon, on_fill};
use egui::{
    Align, CornerRadius, Id, Key, Layout, Pos2, Rect, RichText, Role, Sense, Stroke, StrokeKind,
    Ui, Vec2, WidgetInfo,
};

/// The preset colors of the color rows, as in the mockup: red, orange, yellow, green, blue,
/// white and black. Annotation content, not chrome, so they are not tokens.
pub const PRESETS: [(&str, [u8; 3]); 7] = [
    ("Red", [224, 27, 36]),
    ("Orange", [255, 120, 0]),
    ("Yellow", [246, 211, 45]),
    ("Green", [46, 194, 126]),
    ("Blue", [53, 132, 228]),
    ("White", [255, 255, 255]),
    ("Black", [0, 0, 0]),
];

/// The first choice of the colors dropdown: [`PRESETS`].
pub const BASIC: &str = "Basic";
/// The colors dropdown's accessible name.
pub const COLORS_NAME: &str = "Colors";

/// The colors the color rows offer (`snap.colors`): [`BASIC`] or one palette's.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorSource {
    /// [`BASIC`] then every palette, as the dropdown lists them.
    pub names: Vec<String>,
    /// Which of `names` is shown.
    pub chosen: usize,
    /// Its colors, with their names.
    pub colors: Vec<(String, Color)>,
}

impl Default for ColorSource {
    fn default() -> Self {
        ColorSource::basic(Vec::new())
    }
}

impl ColorSource {
    /// The basic colors, with `palettes` as the dropdown's other choices.
    pub fn basic(palettes: Vec<String>) -> ColorSource {
        let mut names = vec![BASIC.to_owned()];
        names.extend(palettes);
        ColorSource {
            names,
            chosen: 0,
            colors: PRESETS
                .iter()
                .map(|(name, rgb)| {
                    (
                        (*name).to_owned(),
                        Color::from_rgba8(rgb[0], rgb[1], rgb[2], 255),
                    )
                })
                .collect(),
        }
    }

    /// The dropdown, above the first color row of a pass only (the others follow it). Returns
    /// the name chosen.
    pub fn dropdown(&self, ui: &mut Ui, t: &Tokens) -> Option<String> {
        let pass = ui.ctx().cumulative_pass_nr();
        let drawn = Id::unique("anchan-snap-colors-drawn");
        if ui.data(|d| d.get_temp::<u64>(drawn)) == Some(pass) {
            return None;
        }
        ui.data_mut(|d| d.insert_temp(drawn, pass));
        let names: Vec<&str> = self.names.iter().map(String::as_str).collect();
        let mut chosen = self.chosen;
        let changed = ui
            .add(Dropdown::new(t, COLORS_NAME, &mut chosen, &names))
            .changed();
        ui.add_space(t.spacing.grid);
        (changed && chosen != self.chosen)
            .then(|| names.get(chosen).map(|n| (*n).to_owned()))
            .flatten()
    }
}

/// The knob's diameter, also the slider's height.
const KNOB: f32 = 20.0;

/// A small caps section label.
pub fn caption(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .size(t.type_scale.caption)
            .color(t.colors.fg_dim),
    );
}

/// A section label with a value at the end (`WIDTH ... 5 px`).
pub fn caption_value(ui: &mut Ui, t: &Tokens, text: &str, value: &str) {
    ui.horizontal(|ui| {
        caption(ui, t, text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(value)
                    .size(t.type_scale.caption)
                    .color(t.colors.fg),
            );
        });
    });
}

/// A dim caption-sized line: a hint or an empty state.
pub fn note(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.label(
        RichText::new(text)
            .size(t.type_scale.caption)
            .color(t.colors.fg_dim),
    );
}

/// A fresh coalesce key for one drag: `<what>.<n>`, so the drag is one undo step.
pub fn drag_key(ui: &Ui, what: &str) -> String {
    let counter = Id::unique("anchan-snap-drag-counter");
    let n = ui.data_mut(|d| {
        let n = d.get_temp::<u64>(counter).unwrap_or(0) + 1;
        d.insert_temp(counter, n);
        n
    });
    format!("{what}.{n}")
}

/// A labelled value slider: an accent-filled pill track and a round knob.
#[derive(Debug, Clone, Copy)]
pub struct Slider<'a> {
    /// Its egui id, which also keeps the drag's state.
    pub id: Id,
    /// The label and accessible name.
    pub name: &'a str,
    /// The range, in shown units; values are whole numbers.
    pub min: f64,
    pub max: f64,
    /// The coalesce key prefix of a drag (see [`drag_key`]).
    pub what: &'a str,
    /// A drag sends every new value with its coalesce key (`true`), or only the last one,
    /// once, when it ends.
    pub live: bool,
    /// Room kept at the end of the track's row, in points.
    pub trailing: f32,
}

/// A value the slider sends: a whole drag shares `coalesce`.
#[derive(Debug, Clone, PartialEq)]
pub struct Slid {
    pub value: f64,
    pub coalesce: Option<String>,
}

/// A slider drag in progress: the value it shows and its coalesce key.
#[derive(Debug, Clone)]
struct SliderDrag {
    value: f64,
    coalesce: String,
}

impl Slider<'_> {
    /// Draws the caption (`text` of the shown value) and the track under it. A click or Left
    /// and Right while it has focus send a single step. Returns the value to send, if any, and
    /// the track's whole row.
    pub fn show(
        self,
        ui: &mut Ui,
        t: &Tokens,
        current: f64,
        text: impl Fn(f64) -> String,
    ) -> (Option<Slid>, Rect) {
        let c = &t.colors;
        let id = self.id;
        let drag: Option<SliderDrag> = ui.data(|d| d.get_temp(id));
        let shown = drag.as_ref().map_or(current, |d| d.value);
        caption_value(ui, t, self.name, &text(shown));

        let (row, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), KNOB), Sense::hover());
        let rect = Rect::from_min_max(row.min, Pos2::new(row.max.x - self.trailing, row.max.y));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        let span = (self.max - self.min).max(f64::EPSILON);
        let x0 = rect.min.x + KNOB / 2.0;
        let x1 = rect.max.x - KNOB / 2.0;
        let value_at = |x: f32| {
            let f = f64::from(((x - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0));
            (self.min + f * span).round()
        };
        let name = self.name;
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Slider, true, name);
            info.value = Some(shown);
            info
        });

        let mut send = None;
        let mut next = drag;
        if response.drag_started() {
            next = Some(SliderDrag {
                value: shown,
                coalesce: drag_key(ui, self.what),
            });
        }
        if response.dragged()
            && let (Some(pos), Some(d)) = (response.interact_pointer_pos(), next.as_mut())
        {
            let v = value_at(pos.x);
            if (v - d.value).abs() > f64::EPSILON {
                d.value = v;
                if self.live {
                    send = Some((v, Some(d.coalesce.clone())));
                }
            }
        }
        if response.drag_stopped() {
            if let Some(d) = next.take()
                && !self.live
                && (d.value - current).abs() > f64::EPSILON
            {
                send = Some((d.value, None));
            }
        } else if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            let v = value_at(pos.x);
            if (v - current).abs() > f64::EPSILON {
                send = Some((v, None));
            }
        }
        if response.has_focus() && next.is_none() {
            let step = ui.input(|i| {
                if i.key_pressed(Key::ArrowRight) {
                    1.0
                } else if i.key_pressed(Key::ArrowLeft) {
                    -1.0
                } else {
                    0.0
                }
            });
            if step != 0.0 {
                send = Some((current + step, None));
            }
        }
        ui.data_mut(|m| match next {
            Some(d) => {
                m.insert_temp(id, d);
            }
            None => {
                m.remove::<SliderDrag>(id);
            }
        });

        // Paint: track, accent fill up to the knob, knob with a soft shadow and a ring.
        let f = ((shown - self.min) / span).clamp(0.0, 1.0) as f32;
        let knob_x = x0 + f * (x1 - x0);
        let track = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), 6.0));
        let radius = CornerRadius::same(3);
        let painter = ui.painter();
        painter.rect_filled(track, radius, c.fg.gamma_multiply(0.15));
        let filled = Rect::from_min_max(track.min, Pos2::new(knob_x, track.max.y));
        painter.rect_filled(filled, radius, c.accent_bg);
        let center = Pos2::new(knob_x, rect.center().y);
        let body = Rect::from_center_size(center, Vec2::splat(KNOB));
        let round = CornerRadius::same((KNOB / 2.0) as u8);
        painter.add(t.shadows.small.as_shape(body, round));
        painter.circle_filled(center, KNOB / 2.0, on_fill(t));
        painter.circle_stroke(center, KNOB / 2.0, Stroke::new(1.0, c.border));
        if response.has_focus() {
            painter.rect_stroke(
                body.expand(2.0),
                round,
                Stroke::new(2.0, c.accent_fg.gamma_multiply(0.5)),
                StrokeKind::Outside,
            );
        }
        let send = send.map(|(v, coalesce)| Slid {
            value: v.clamp(self.min, self.max),
            coalesce,
        });
        (send, row)
    }
}

/// A slider value with its unit: `5 px`, `0.5 px`, `80%`.
pub fn format_value(v: f64, unit: &str) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{v:.0}{unit}")
    } else {
        format!("{v:.1}{unit}")
    }
}

/// A row of the [`ColorSource`]'s colors and "+", which opens an entry for a custom color.
#[derive(Debug, Clone, Copy)]
pub struct ColorRow<'a> {
    /// The colors offered.
    pub source: &'a ColorSource,
    /// Its egui id, which also keeps the entry's state.
    pub id: Id,
    /// The caption; "+" is "Custom <label>" and the entry "<label> hex".
    pub label: &'a str,
    /// The color shown as selected (by its RGB).
    pub current: Option<Color>,
    /// The swatches' alpha (a highlighter's stay translucent).
    pub alpha: f64,
    /// The swatches' size, in points.
    pub size: f32,
    /// Name the swatches "<label> <color>" rather than just the color.
    pub prefixed: bool,
}

impl ColorRow<'_> {
    /// Draws the caption, the swatches and "+" and, while open, the entry. Returns the swatch
    /// clicked or the color dropped on one. The text entered goes to `accept`, which returns
    /// whether it took it (that closes the entry).
    pub fn show(self, ui: &mut Ui, t: &Tokens, accept: impl FnOnce(&str) -> bool) -> Option<Color> {
        caption(ui, t, self.label);
        let lower = self.label.to_lowercase();
        let mut chosen = None;
        let mut open = ui.data(|d| d.get_temp::<bool>(self.id)).unwrap_or(false);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, t.spacing.grid);
            for (name, opaque) in &self.source.colors {
                let opaque = opaque.with_alpha(1.0).unwrap_or(*opaque);
                let color = opaque.with_alpha(self.alpha).unwrap_or(opaque);
                let selected = self.current.is_some_and(|c| same_rgb(c, color));
                let swatch_name = if self.prefixed {
                    format!("{} {name}", self.label)
                } else {
                    name.to_owned()
                };
                let out = Swatch::new(t, color)
                    .name(Some(&swatch_name))
                    .size(self.size)
                    .shape(SwatchShape::Round)
                    .selected(selected)
                    .show(ui);
                if out.response.clicked() {
                    chosen = Some(color);
                }
                if let Some(dropped) = out.dropped {
                    chosen = Some(dropped);
                }
            }
            ui.add_space(t.spacing.grid);
            if ui
                .add(Button::icon(t, Icon::Plus, format!("Custom {lower}")))
                .clicked()
            {
                open = !open;
            }
        });
        if open {
            let text_id = self.id.with("text");
            let mut text = ui
                .data(|d| d.get_temp::<String>(text_id))
                .unwrap_or_default();
            let response = ui.add(
                Entry::new(t, &mut text, format!("{lower} hex"))
                    .hint("#3584e4")
                    .monospace(),
            );
            let entered = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if entered && !text.trim().is_empty() && accept(text.trim()) {
                open = false;
                text.clear();
            }
            ui.data_mut(|d| d.insert_temp(text_id, text));
        }
        ui.data_mut(|d| d.insert_temp(self.id, open));
        chosen
    }
}

/// Whether two colors show the same RGB.
pub fn same_rgb(a: Color, b: Color) -> bool {
    a.to_rgba8()[..3] == b.to_rgba8()[..3]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_values_show_a_decimal_only_when_needed() {
        assert_eq!(format_value(5.0, " px"), "5 px");
        assert_eq!(format_value(5.02, " px"), "5 px");
        assert_eq!(format_value(0.5, " px"), "0.5 px");
        assert_eq!(format_value(80.0, "%"), "80%");
    }

    #[test]
    fn same_rgb_ignores_alpha() {
        let red = Color::from_rgba8(224, 27, 36, 255);
        assert!(same_rgb(red, Color::from_rgba8(224, 27, 36, 90)));
        assert!(!same_rgb(red, Color::from_rgba8(224, 27, 37, 255)));
    }
}
