//! The color slider (docs/ux-guidelines.md §5): a mono channel letter, a 14 pt pill track
//! filled with the channel's live gradient, a 20 pt knob in the current color with a white
//! ring, and a numeric entry.
//!
//! The slider never edits anything itself. It reports what the user did as
//! [`SliderEvent`]s: a drag is `DragStart`, one `Value` per change and `DragEnd`, so the
//! caller can send one coalesce key per drag. A click on the track, an arrow key or a typed
//! value is a single `Value`. Shift while dragging sets `locked` (the hue lock), and a
//! double-click on the knob is `Reset` (back to the "Was" color).

use anchan_color::{Channel, Model, ModelColor};
use anchan_core::Color;
use egui::{
    Align2, AsIdSalt, Color32, ColorImage, CornerRadius, Event, FontId, Id, IdSalt, Key, Modifiers,
    Pos2, Rect, Response, Sense, Stroke, StrokeKind, TextEdit, TextStyle, TextureOptions, Ui, Vec2,
    WidgetInfo,
};

use super::checker::{cached_texture, color32, paint_checker, paint_textured, paper};
use super::lock_arrows;
use crate::tokens::Tokens;

/// Track height in points.
pub const TRACK_HEIGHT: f32 = 14.0;
/// Knob diameter in points.
pub const KNOB_SIZE: f32 = 20.0;
/// Width of the channel letter column.
const LETTER_WIDTH: f32 = 16.0;
/// Width of the numeric entry.
const ENTRY_WIDTH: f32 = 76.0;
/// Gradient samples across the track.
const STOPS: usize = 48;

/// Which value a slider edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SliderChannel {
    /// A channel of the color's model, by index into [`Model::channels`].
    Channel(usize),
    /// Straight alpha.
    Alpha,
}

/// What the user did with a slider this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SliderEvent {
    /// A drag began. Every `Value` until `DragEnd` belongs to it.
    DragStart,
    /// A new value, in the channel's own units (`0..=1` for RGB, degrees for hue).
    /// `locked` is true while Shift is held during a drag: keep the hue.
    Value { value: f64, locked: bool },
    /// The drag ended.
    DragEnd,
    /// The knob was double-clicked: go back to the "Was" color.
    Reset,
}

/// What [`ColorSlider::show`] returns.
#[derive(Debug)]
pub struct SliderOutput {
    /// The track's response.
    pub response: Response,
    /// What happened, in order.
    pub events: Vec<SliderEvent>,
}

/// How a channel is shown in the entry: `value * scale` with `decimals`, then `suffix`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    pub scale: f64,
    pub decimals: usize,
    pub suffix: &'static str,
}

impl Display {
    /// The value as entry text.
    pub fn format(&self, value: f64) -> String {
        format!(
            "{:.*}{}",
            self.decimals,
            value * self.scale + 0.0,
            self.suffix
        )
    }

    /// Entry text back to a value. A trailing `%` or `°` is ignored.
    pub fn parse(&self, text: &str) -> Option<f64> {
        let t = text.trim().trim_end_matches(['%', '°']).trim();
        let v: f64 = t.parse().ok()?;
        v.is_finite().then(|| v / self.scale)
    }

    /// One step of the arrow keys: the smallest shown unit.
    pub fn step(&self) -> f64 {
        10f64.powi(-(self.decimals as i32)) / self.scale
    }
}

/// The letter, accessible name and display of one slider.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChannelSpec {
    /// Shown in the letter column, in the mono font.
    pub letter: &'static str,
    /// Accessible name of the track; the entry is "`name` value".
    pub name: &'static str,
    pub min: f64,
    pub max: f64,
    pub wraps: bool,
    pub display: Display,
}

const fn display(scale: f64, decimals: usize, suffix: &'static str) -> Display {
    Display {
        scale,
        decimals,
        suffix,
    }
}

const BYTE: Display = display(255.0, 0, "");
const PERCENT: Display = display(100.0, 0, "%");
const DEGREES: Display = display(1.0, 0, "°");
const FINE_PERCENT: Display = display(100.0, 1, "%");
const FINE: Display = display(1.0, 3, "");
const FINE_DEGREES: Display = display(1.0, 1, "°");

/// Letter, name and display for each model's channels, in [`Model::channels`] order.
fn labels(model: Model) -> &'static [(&'static str, &'static str, Display)] {
    match model {
        Model::Rgb => &[
            ("R", "Red", BYTE),
            ("G", "Green", BYTE),
            ("B", "Blue", BYTE),
        ],
        Model::Hsl => &[
            ("H", "Hue", DEGREES),
            ("S", "Saturation", PERCENT),
            ("L", "Lightness", PERCENT),
        ],
        Model::Hsv => &[
            ("H", "Hue", DEGREES),
            ("S", "Saturation", PERCENT),
            ("V", "Value", PERCENT),
        ],
        Model::Cmyk => &[
            ("C", "Cyan", PERCENT),
            ("M", "Magenta", PERCENT),
            ("Y", "Yellow", PERCENT),
            ("K", "Black", PERCENT),
        ],
        Model::Oklab => &[
            ("L", "Lightness", FINE_PERCENT),
            ("a", "Green-red", FINE),
            ("b", "Blue-yellow", FINE),
        ],
        Model::Oklch => &[
            ("L", "Lightness", FINE_PERCENT),
            ("C", "Chroma", FINE),
            ("H", "Hue", FINE_DEGREES),
        ],
    }
}

impl SliderChannel {
    /// Every slider for `model`: its channels, then alpha.
    pub fn all(model: Model) -> Vec<SliderChannel> {
        (0..model.channels().len())
            .map(SliderChannel::Channel)
            .chain([SliderChannel::Alpha])
            .collect()
    }

    /// The letter, name, range and display of this slider in `model`. `None` for a channel
    /// index the model does not have.
    pub fn spec(self, model: Model) -> Option<ChannelSpec> {
        match self {
            SliderChannel::Alpha => Some(ChannelSpec {
                letter: "A",
                name: "Alpha",
                min: 0.0,
                max: 1.0,
                wraps: false,
                display: PERCENT,
            }),
            SliderChannel::Channel(i) => {
                let Channel {
                    min, max, wraps, ..
                } = *model.channels().get(i)?;
                let (letter, name, display) = *labels(model).get(i)?;
                Some(ChannelSpec {
                    letter,
                    name,
                    min,
                    max,
                    wraps,
                    display,
                })
            }
        }
    }

    /// This slider's value in `color`.
    pub fn value(self, color: &ModelColor) -> f64 {
        match self {
            SliderChannel::Alpha => color.alpha(),
            SliderChannel::Channel(i) => color.values().get(i).copied().unwrap_or(0.0),
        }
    }

    /// `color` with this slider at `value` (fitted to the range). The color is returned
    /// unchanged if the value cannot be used.
    pub fn with(self, color: ModelColor, value: f64) -> ModelColor {
        let out = match self {
            SliderChannel::Alpha => color.with_alpha(value),
            SliderChannel::Channel(i) => color.with_channel(i, value),
        };
        out.unwrap_or(color)
    }

    /// The track gradient: `stops` sRGB colors from the range's start to its end, each the
    /// current color with only this slider changed. Channel gradients are opaque; the alpha
    /// gradient keeps alpha so it shows over the checkerboard.
    pub fn gradient(self, color: &ModelColor, stops: usize) -> Vec<Color> {
        let Some(spec) = self.spec(color.model()) else {
            return Vec::new();
        };
        let base = match self {
            SliderChannel::Alpha => *color,
            SliderChannel::Channel(_) => color.with_alpha(1.0).unwrap_or(*color),
        };
        let last = stops.saturating_sub(1).max(1) as f64;
        (0..stops)
            .map(|k| {
                let v = spec.min + (spec.max - spec.min) * (k as f64 / last);
                // A hue's max wraps to its min; stop just short so the end shows 360°.
                let v = if spec.wraps && k + 1 == stops {
                    spec.max - 1e-9
                } else {
                    v
                };
                self.with(base, v).color()
            })
            .collect()
    }
}

/// A slider for one channel of a color. See the module docs.
#[derive(Debug, Clone, Copy)]
pub struct ColorSlider<'t> {
    tokens: &'t Tokens,
    color: ModelColor,
    channel: SliderChannel,
    id_salt: Option<IdSalt>,
}

impl<'t> ColorSlider<'t> {
    /// A slider for `channel` of `color`.
    pub fn new(tokens: &'t Tokens, color: ModelColor, channel: SliderChannel) -> Self {
        ColorSlider {
            tokens,
            color,
            channel,
            id_salt: None,
        }
    }

    /// Distinguishes two sliders for the same channel in one `Ui`.
    pub fn id_salt(mut self, salt: impl AsIdSalt) -> Self {
        self.id_salt = Some(IdSalt::new(salt));
        self
    }

    /// Lays the slider out on one row and reports what the user did.
    pub fn show(self, ui: &mut Ui) -> SliderOutput {
        let t = self.tokens;
        let model = self.color.model();
        let spec = self.channel.spec(model).unwrap_or(ChannelSpec {
            letter: "?",
            name: "Unknown",
            min: 0.0,
            max: 1.0,
            wraps: false,
            display: PERCENT,
        });
        let id = ui
            .scope_id()
            .with(("anchan-color-slider", self.channel, self.id_salt));
        let value = self.channel.value(&self.color);
        let mut events = Vec::new();

        let response = ui
            .horizontal(|ui| {
                let row = t.spacing.control;
                let gap = ui.spacing().item_spacing.x;

                // Letter.
                let (letter_rect, _) =
                    ui.allocate_exact_size(Vec2::new(LETTER_WIDTH, row), Sense::hover());
                ui.painter().text(
                    letter_rect.left_center(),
                    Align2::LEFT_CENTER,
                    spec.letter,
                    FontId::monospace(t.type_scale.label),
                    t.colors.fg_dim,
                );

                // Track.
                let width = (ui.available_width() - ENTRY_WIDTH - gap).max(KNOB_SIZE * 2.0);
                let (rect, response) = ui.allocate_exact_size(
                    Vec2::new(width, row),
                    Sense::click_and_drag() | Sense::focusable_noninteractive(),
                );
                let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                events.extend(pointer_events(ui, id, &spec, value, rect, &response));
                events.extend(key_events(ui, &spec, value, &response));
                paint_track(ui, id, &self, &spec, value, rect, response.has_focus());

                // Entry.
                entry(ui, id, &spec, value, &mut events);
                response
            })
            .inner;

        let shown = spec.display.format(value);
        response.widget_info(|| {
            let mut info = WidgetInfo::slider(true, value * spec.display.scale, spec.name);
            info.current_text_value = Some(shown.clone());
            info
        });
        SliderOutput { response, events }
    }
}

/// Where along the track a value sits: the knob's travel is inset by the track's radius.
fn travel(rect: Rect) -> (f32, f32) {
    let r = TRACK_HEIGHT / 2.0;
    (rect.left() + r, (rect.width() - TRACK_HEIGHT).max(1.0))
}

fn value_at(spec: &ChannelSpec, rect: Rect, x: f32) -> f64 {
    let (left, span) = travel(rect);
    let f = f64::from(((x - left) / span).clamp(0.0, 1.0));
    let v = spec.min + (spec.max - spec.min) * f;
    if spec.wraps {
        v.min(spec.max - 1e-9)
    } else {
        v
    }
}

fn x_of(spec: &ChannelSpec, rect: Rect, value: f64) -> f32 {
    let (left, span) = travel(rect);
    let f = ((value - spec.min) / (spec.max - spec.min)).clamp(0.0, 1.0);
    left + span * f as f32
}

/// What the pointer did on the track: a click jumps, a drag reports start, values and end,
/// and a double-click on the knob resets.
fn pointer_events(
    ui: &Ui,
    id: Id,
    spec: &ChannelSpec,
    value: f64,
    rect: Rect,
    response: &Response,
) -> Vec<SliderEvent> {
    let mut events = Vec::new();
    let knob_center = Pos2::new(x_of(spec, rect, value), rect.center().y);
    let knob = Rect::from_center_size(knob_center, Vec2::splat(KNOB_SIZE));
    let press = ui.input(|i| i.pointer.press_origin());
    // A click is reported after release, when the press origin is gone; use where the
    // pointer interacted instead.
    let on_knob = press
        .or_else(|| response.interact_pointer_pos())
        .is_some_and(|p| knob.contains(p));
    let locked = ui.input(|i| i.modifiers.shift);
    let offset_key = id.with("grab");
    let offset = || ui.data(|d| d.get_temp::<f32>(offset_key)).unwrap_or(0.0);

    if response.double_clicked() && on_knob {
        events.push(SliderEvent::Reset);
    } else if response.clicked()
        && !on_knob
        && let Some(p) = response.interact_pointer_pos()
    {
        let value = value_at(spec, rect, p.x);
        events.push(SliderEvent::Value { value, locked });
    }
    if response.drag_started() {
        let grab = if on_knob {
            press.map_or(0.0, |p| knob_center.x - p.x)
        } else {
            0.0
        };
        ui.data_mut(|d| d.insert_temp(offset_key, grab));
        events.push(SliderEvent::DragStart);
    }
    if response.dragged()
        && let Some(p) = response.interact_pointer_pos()
    {
        let v = value_at(spec, rect, p.x + offset());
        if response.drag_started() || v != value {
            events.push(SliderEvent::Value { value: v, locked });
        }
    }
    if response.drag_stopped() {
        // The release can arrive with a pointer move in the same frame, after which
        // `dragged()` is already false; report where a button came up before the end.
        let release = ui.input(|i| {
            i.events.iter().rev().find_map(|e| match e {
                Event::PointerButton {
                    pos,
                    pressed: false,
                    ..
                } => Some(*pos),
                _ => None,
            })
        });
        if !response.dragged()
            && let Some(p) = release
        {
            let v = value_at(spec, rect, p.x + offset());
            if v != value {
                events.push(SliderEvent::Value { value: v, locked });
            }
        }
        ui.data_mut(|d| d.remove::<f32>(offset_key));
        events.push(SliderEvent::DragEnd);
    }
    events
}

/// The keys pressed this frame while the track has focus, as one `Value`: arrows step by the
/// smallest shown unit (ten with Shift), Page Up and Page Down by ten steps, and Home and End
/// jump to the ends.
fn key_events(ui: &Ui, spec: &ChannelSpec, value: f64, response: &Response) -> Option<SliderEvent> {
    if !response.has_focus() {
        return None;
    }
    lock_arrows(ui, response.id, true);
    let keys: Vec<(Key, Modifiers)> = ui.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => Some((*key, *modifiers)),
                _ => None,
            })
            .collect()
    });
    let mut v = value;
    let mut moved = false;
    for (key, mods) in keys {
        let step = spec.display.step() * if mods.shift { 10.0 } else { 1.0 };
        let next = match key {
            Key::ArrowRight | Key::ArrowUp => v + step,
            Key::ArrowLeft | Key::ArrowDown => v - step,
            Key::PageUp => v + step * 10.0,
            Key::PageDown => v - step * 10.0,
            Key::Home => spec.min,
            Key::End => spec.max,
            _ => continue,
        };
        v = fit(spec, next);
        moved = true;
    }
    moved.then_some(SliderEvent::Value {
        value: v,
        locked: false,
    })
}

/// Paints the track (the gradient, over the checkerboard for alpha) and the knob.
fn paint_track(
    ui: &Ui,
    id: Id,
    slider: &ColorSlider<'_>,
    spec: &ChannelSpec,
    value: f64,
    rect: Rect,
    focused: bool,
) {
    let t = slider.tokens;
    let painter = ui.painter();
    let track = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), TRACK_HEIGHT));
    let radius = CornerRadius::same((TRACK_HEIGHT / 2.0) as u8);
    if slider.channel == SliderChannel::Alpha {
        paint_checker(painter, id.with("checker"), track, radius, t);
    }
    // One texel per stop, stretched so the first and last texel centres sit at the ends of
    // the knob's travel; past them the sampler clamps, which fills the rounded caps.
    let stops = slider.channel.gradient(&slider.color, STOPS);
    let n = stops.len().max(1) as f32;
    let pixels: Vec<Color32> = stops.iter().map(|c| color32(*c)).collect();
    let image = ColorImage::new([pixels.len(), 1], pixels);
    let texture = cached_texture(ui.ctx(), id.with("gradient"), image, TextureOptions::LINEAR);
    let (_, span) = travel(track);
    let du = ((n - 1.0) / n) / span;
    let r = TRACK_HEIGHT / 2.0;
    let uv = Rect::from_min_max(
        Pos2::new(0.5 / n - r * du, 0.0),
        Pos2::new((n - 0.5) / n + r * du, 1.0),
    );
    paint_textured(painter, track, radius, &texture, uv);
    painter.rect_stroke(
        track,
        radius,
        Stroke::new(1.0, t.colors.border),
        StrokeKind::Inside,
    );

    // The knob: the current color, opaque, in a paper ring (the accent while focused).
    let center = Pos2::new(x_of(spec, rect, value), rect.center().y);
    let knob = Rect::from_center_size(center, Vec2::splat(KNOB_SIZE));
    let ring = if focused {
        t.colors.accent_fg
    } else {
        paper(t)
    };
    painter.add(
        t.shadows
            .small
            .as_shape(knob, CornerRadius::same(KNOB_SIZE as u8 / 2)),
    );
    painter.circle_filled(center, KNOB_SIZE / 2.0, paper(t));
    painter.circle_filled(
        center,
        KNOB_SIZE / 2.0 - 3.0,
        color32(slider.color.with_alpha(1.0).unwrap_or(slider.color).color()),
    );
    painter.circle_stroke(center, KNOB_SIZE / 2.0 - 1.0, Stroke::new(2.0, ring));
}

/// A value brought into range: hue wraps, everything else clamps.
fn fit(spec: &ChannelSpec, v: f64) -> f64 {
    if spec.wraps {
        let span = spec.max - spec.min;
        spec.min + (v - spec.min).rem_euclid(span)
    } else {
        v.clamp(spec.min, spec.max)
    }
}

/// The numeric entry. Text typed into it is kept until Enter or focus leaves, then parsed.
fn entry(ui: &mut Ui, id: Id, spec: &ChannelSpec, value: f64, events: &mut Vec<SliderEvent>) {
    let entry_id = id.with("entry");
    let shown = spec.display.format(value);
    // A draft is kept from the first keystroke until it is committed, even if focus has
    // already moved on (Tab) by the time this frame runs.
    let mut text = ui
        .data(|d| d.get_temp::<String>(entry_id))
        .unwrap_or_else(|| shown.clone());
    let response = ui.add_sized(
        Vec2::new(ENTRY_WIDTH, ui.spacing().interact_size.y),
        TextEdit::singleline(&mut text)
            .id(entry_id)
            .font(TextStyle::Monospace)
            .align(Align2::LEFT_CENTER),
    );
    let label = format!("{} value", spec.name);
    ui.ctx()
        .accesskit_node_builder(response.id, |b| b.set_label(label));
    let enter = ui.input(|i| i.key_pressed(Key::Enter));
    if response.lost_focus() || (response.has_focus() && enter) {
        ui.data_mut(|d| d.remove::<String>(entry_id));
        if text != shown
            && let Some(v) = spec.display.parse(&text)
        {
            events.push(SliderEvent::Value {
                value: fit(spec, v),
                locked: false,
            });
        }
    } else if response.has_focus() && text != shown {
        ui.data_mut(|d| d.insert_temp(entry_id, text));
    } else if response.has_focus() {
        ui.data_mut(|d| d.remove::<String>(entry_id));
    }
}
