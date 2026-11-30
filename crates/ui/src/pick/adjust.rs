//! The Adjust inspector tab: the "Was" chip, the value entry, the model tabs and the sliders.
//!
//! - "Was" shows the color before the current edit; clicking it runs `pick.revert`.
//! - The entry shows the hex. Typing keeps a draft; Enter sends it to `pick.set` (the parser
//!   is lenient), Esc or leaving the field drops it. The copy button runs `pick.copy`.
//! - The model dropdown (RGB, HSL, HSV, CMYK, OKLCH) is view state kept in egui memory: it
//!   picks which model the sliders show, and edits are sent in that model.
//! - Each slider sends `pick.adjust` (alpha: `pick.alpha.set`). A drag sends one fresh
//!   `coalesce` key, so the whole drag is one undo step. Shift while dragging changes only the
//!   brightness (HSV value), keeping the hue and saturation. A double-click on a knob reverts.

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Id, Key, Layout, Rect, Role, Sense, Ui, Vec2,
    WidgetInfo,
};
use serde_json::{Value, json};
use shade_ui_kit::fonts;
use shade_ui_kit::widgets::checker::color32;
use shade_ui_kit::widgets::slider::{ColorSlider, SliderChannel, SliderEvent};
use shade_ui_kit::widgets::{Button, Dropdown, Entry, Icon, Model};

use super::stage::{color_of, ink_on, text_of};
use crate::dispatch::Cx;

/// The model tabs: label, model, and the id `pick.adjust` takes.
pub const MODELS: &[(&str, Model, &str)] = &[
    ("RGB", Model::Rgb, "rgb"),
    ("HSL", Model::Hsl, "hsl"),
    ("HSV", Model::Hsv, "hsv"),
    ("CMYK", Model::Cmyk, "cmyk"),
    ("OKLCH", Model::Oklch, "oklch"),
];

/// The accessible name of the value entry.
pub const ENTRY_NAME: &str = "Color value";
/// The accessible name of the model dropdown.
pub const MODEL_NAME: &str = "Color model";
/// The accessible name of the "Was" chip.
pub const WAS_NAME: &str = "Was";
/// Height of the "Was" chip.
const WAS_HEIGHT: f32 = 44.0;
/// Width of the chip's "Was" tag.
const WAS_TAG: f32 = 60.0;

/// View state of the Adjust tab, kept in egui memory.
#[derive(Debug, Clone, Default)]
struct AdjustState {
    /// The model shown: the session's model when the tab is first shown, then the dropdown's.
    model: Option<usize>,
    /// The entry text being typed, while the entry has focus.
    draft: Option<String>,
    /// Drags started so far, for a fresh coalesce key per drag.
    drags: u64,
    /// A slider drag is in progress.
    dragging: bool,
}

fn state_id() -> Id {
    Id::unique("shade-pick-adjust")
}

/// The index into [`MODELS`] the Adjust tab shows.
pub fn shown_model(ui: &Ui, cx: &Cx) -> usize {
    let state: AdjustState = ui.data(|d| d.get_temp(state_id())).unwrap_or_default();
    state.model.unwrap_or_else(|| {
        let model = cx.session().pick().current().model();
        MODELS.iter().position(|(_, m, _)| *m == model).unwrap_or(0)
    })
}

/// Draws the Adjust tab.
pub fn show(ui: &mut Ui, cx: &mut Cx) {
    let Ok(pick) = cx.query("pick.get", json!({})) else {
        return;
    };
    let mut state: AdjustState = ui.data(|d| d.get_temp(state_id())).unwrap_or_default();
    let gap = cx.tokens.spacing.panel;

    was(ui, cx, &pick);
    ui.add_space(gap);
    let tab = value_row(ui, cx, &pick, &mut state);
    ui.add_space(gap);
    sliders(ui, cx, tab, &mut state);

    ui.add_space(gap);
    let t = cx.tokens;
    ui.label(
        egui::RichText::new(
            "Hold Shift while dragging to keep the hue and saturation and change only brightness.",
        )
        .size(t.type_scale.caption)
        .color(t.colors.fg_dim),
    );
    ui.data_mut(|d| d.insert_temp(state_id(), state));
}

/// The "Was" chip: the previous color with its name. Clicking it runs `pick.revert`; it is
/// disabled while the color already is "Was".
fn was(ui: &mut Ui, cx: &mut Cx, pick: &Value) {
    let t = cx.tokens;
    let Some(was) = pick.get("was") else {
        return;
    };
    let Some(color) = color_of(was) else {
        return;
    };
    let enabled = cx
        .session()
        .registry()
        .get("pick.revert")
        .is_some_and(|spec| (spec.enabled)(cx.session(), &json!({})).is_ok());
    let name = text_of(was, "name")
        .or_else(|| text_of(was, "hex"))
        .unwrap_or_default()
        .to_string();
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), WAS_HEIGHT),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let radius = CornerRadius::same(t.radii.card);
    let painter = ui.painter();
    let fill = color32(color);
    let ink = ink_on(cx, color);
    painter.rect_filled(rect, radius, fill);
    let tag = Rect::from_min_size(rect.min, Vec2::new(WAS_TAG, rect.height()));
    painter.rect_filled(
        tag,
        CornerRadius {
            nw: t.radii.card,
            sw: t.radii.card,
            ne: 0,
            se: 0,
        },
        Color32::from_black_alpha(40),
    );
    painter.text(
        tag.left_center() + Vec2::new(t.spacing.panel, 0.0),
        Align2::LEFT_CENTER,
        "Was",
        FontId::new(t.type_scale.caption, fonts::medium()),
        ink.gamma_multiply(0.85),
    );
    painter.text(
        tag.right_center() + Vec2::new(t.spacing.panel, 0.0),
        Align2::LEFT_CENTER,
        &name,
        FontId::new(t.type_scale.body, fonts::bold()),
        ink,
    );
    // The revert arrow: a small curved arrow drawn as a counter-clockwise arc.
    let arrow = rect.right_center() - Vec2::new(t.spacing.panel + 8.0, 0.0);
    let stroke = egui::Stroke::new(
        1.5,
        if enabled {
            ink
        } else {
            ink.gamma_multiply(0.4)
        },
    );
    let points: Vec<egui::Pos2> = (0..=12)
        .map(|k| {
            let a = std::f32::consts::PI * (-0.9 + 1.5 * k as f32 / 12.0);
            arrow + Vec2::new(a.cos(), a.sin()) * 5.5
        })
        .collect();
    if let Some(&start) = points.first() {
        painter.line_segment([start, start + Vec2::new(-3.0, -3.0)], stroke);
        painter.line_segment([start, start + Vec2::new(3.5, -1.5)], stroke);
    }
    painter.add(egui::Shape::line(points, stroke));
    if response.hovered() {
        painter.rect_filled(rect, radius, Color32::from_white_alpha(18));
    }
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, WAS_NAME));
    let response = response.on_hover_text("Revert to previous");
    if response.clicked() {
        let _ = cx.run("pick.revert", json!({}));
    }
}

/// The value row: the entry, the model dropdown and the copy button. Returns the index into
/// [`MODELS`] to show.
fn value_row(ui: &mut Ui, cx: &mut Cx, pick: &Value, state: &mut AdjustState) -> usize {
    let t = cx.tokens;
    let hex = text_of(pick, "hex").unwrap_or_default().to_string();
    // Pinned on first show: a Shift-drag edits in HSV and must not switch the shown model.
    let mut tab = *state.model.get_or_insert_with(|| shown_model(ui, cx));
    let labels: Vec<&str> = MODELS.iter().map(|(label, _, _)| *label).collect();
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), t.spacing.control),
        Layout::right_to_left(Align::Center),
        |ui| {
            let copy = ui.add(Button::icon(&t, Icon::Copy, "Copy color").accent());
            if copy.clicked() {
                let _ = cx.run("pick.copy", json!({}));
            }
            if ui
                .add(Dropdown::new(&t, MODEL_NAME, &mut tab, &labels))
                .changed()
            {
                state.model = Some(tab);
            }
            let width = ui.available_width();
            let mut text = state.draft.clone().unwrap_or_else(|| hex.clone());
            let response = ui
                .push_id("shade-pick-value", |ui| {
                    ui.add(
                        Entry::new(&t, &mut text, ENTRY_NAME)
                            .monospace()
                            .width(width),
                    )
                })
                .inner;
            if response.lost_focus() {
                // Enter applies the draft; Esc or leaving the field drops it.
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                state.draft = None;
                if enter && text.trim() != hex {
                    let _ = cx.run("pick.set", json!({ "value": text.trim() }));
                }
            } else if response.has_focus() {
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    state.draft = None;
                    response.surrender_focus();
                } else if text != hex || state.draft.is_some() {
                    state.draft = Some(text);
                }
            } else {
                state.draft = None;
            }
        },
    );
    tab
}

/// The model's sliders plus alpha.
fn sliders(ui: &mut Ui, cx: &mut Cx, tab: usize, state: &mut AdjustState) {
    let t = cx.tokens;
    let (_, model, model_id) = MODELS.get(tab).copied().unwrap_or(MODELS[0]);
    let color = cx.session().pick().current().to_model(model);
    for channel in SliderChannel::all(model) {
        let out = ColorSlider::new(&t, color, channel)
            .id_salt(("shade-pick-slider", model_id))
            .show(ui);
        ui.add_space(t.spacing.grid);
        for event in out.events {
            match event {
                SliderEvent::DragStart => {
                    state.drags += 1;
                    state.dragging = true;
                }
                SliderEvent::DragEnd => state.dragging = false,
                SliderEvent::Reset => {
                    let _ = cx.run("pick.revert", json!({}));
                }
                SliderEvent::Value { value, locked } => {
                    let coalesce = state
                        .dragging
                        .then(|| format!("pick-adjust-{}", state.drags));
                    let _ = send(cx, model, model_id, channel, value, locked, coalesce);
                }
            }
        }
    }
}

/// Sends one slider value. With `locked` (Shift held while dragging a channel), the track's
/// position becomes the HSV value instead, so only the brightness changes.
fn send(
    cx: &mut Cx,
    model: Model,
    model_id: &str,
    channel: SliderChannel,
    value: f64,
    locked: bool,
    coalesce: Option<String>,
) -> crate::dispatch::Run {
    let mut params = match channel {
        SliderChannel::Alpha => json!({ "value": value }),
        SliderChannel::Channel(i) => {
            let spec = channel.spec(model);
            let short = model.channels().get(i).map_or("", |c| c.name);
            match (locked, spec) {
                (true, Some(spec)) if spec.max > spec.min => {
                    let fraction = ((value - spec.min) / (spec.max - spec.min)).clamp(0.0, 1.0);
                    json!({ "model": "hsv", "channel": "v", "value": fraction })
                }
                _ => json!({ "model": model_id, "channel": short, "value": value }),
            }
        }
    };
    if let (Some(key), Value::Object(map)) = (coalesce, &mut params) {
        map.insert("coalesce".into(), json!(key));
    }
    let id = match channel {
        SliderChannel::Alpha => "pick.alpha.set",
        SliderChannel::Channel(_) => "pick.adjust",
    };
    cx.run(id, params)
}
