//! The mini picker's Adjust tab.
//!
//! - The swatch (150 px): the color with its nearest name, a round eyedropper button
//!   (`pick.loupe.open`) and the "Was" chip (`pick.revert`, disabled while the color already is
//!   "Was").
//! - The value row: the entry writes the color in the Color Format (`pick.format`); Enter sends
//!   the typed text to `pick.set`, Esc or leaving the field drops it. The copy button opens the
//!   "Copy as" menu ([`formats::copy_button`]). The model dropdown picks the sliders' model.
//! - The sliders: each sends `pick.adjust` (alpha: `pick.alpha.set`, hidden without Show
//!   Opacity), one coalesce key per drag. Shift while dragging changes only the brightness.
//! - The active palette strip: the dropdown sets the active palette (`palette.activate`), a
//!   click on a color runs `pick.set`, right-click opens the swatch menu, and "+" adds the
//!   current color (`palette.color.add`).

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Key, Layout, Pos2, Rect, Role, Sense, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo,
};
use serde_json::{Value, json};
use shade_core::Color;
use shade_ui_kit::fonts;
use shade_ui_kit::widgets::checker::color32;
use shade_ui_kit::widgets::slider::{ColorSlider, SliderChannel, SliderEvent};
use shade_ui_kit::widgets::swatch::{RING_OUTSET, Swatch};
use shade_ui_kit::widgets::{Button, Dropdown, Entry, Icon, Model, menu as kit_menu};

use super::{MiniState, SwatchTarget, enabled, menu, paint_eyedropper, paint_palette};
use crate::dispatch::Cx;
use crate::pick::adjust::{ENTRY_NAME, MODEL_NAME, MODELS, WAS_NAME};
use crate::pick::formats;
use crate::pick::stage::{color_of, ink_on, text_of};

/// Height of the swatch.
pub const SWATCH_HEIGHT: f32 = 150.0;
/// The accessible name of the eyedropper button.
pub const EYEDROPPER_NAME: &str = "Pick color";
/// The accessible name of the active palette dropdown.
pub const PALETTE_NAME: &str = "Active palette";
/// The accessible name of the strip's add button.
pub const ADD_NAME: &str = "Add color to palette";
/// Size of a strip color.
const STRIP_SWATCH: f32 = 26.0;
/// Radius of the swatch.
const SWATCH_RADIUS: u8 = 16;
/// Diameter of the eyedropper button.
const DROPPER: f32 = 36.0;

/// Draws the Adjust tab.
pub fn show(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState) {
    let Ok(pick) = cx.query("pick.get", json!({})) else {
        return;
    };
    let gap = cx.tokens.spacing.panel;
    // The window is a fixed 556 pt: spacing is explicit so everything fits.
    ui.spacing_mut().item_spacing.y = 0.0;
    swatch(ui, cx, &pick);
    ui.add_space(gap);
    let model = value_row(ui, cx, &pick, state);
    ui.add_space(gap);
    sliders(ui, cx, model, state);
    ui.add_space(gap / 2.0);
    let t = cx.tokens;
    let (line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        line.x_range(),
        line.center().y,
        Stroke::new(1.0, t.colors.border),
    );
    ui.add_space(gap / 2.0);
    palette_strip(ui, cx, state, &pick);
}

/// The swatch: the color, its name, the eyedropper and "Was".
fn swatch(ui: &mut Ui, cx: &mut Cx, pick: &Value) {
    let t = cx.tokens;
    let Some(color) = color_of(pick) else {
        return;
    };
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), SWATCH_HEIGHT),
        Sense::hover(),
    );
    let ink = ink_on(cx, color);
    let radius = CornerRadius::same(SWATCH_RADIUS);
    let painter = ui.painter();
    if color.a() < 1.0 {
        shade_ui_kit::widgets::checker::paint_checker(
            painter,
            ui.scope_id().with("shade-mini-swatch"),
            rect,
            radius,
            &t,
        );
    }
    painter.rect_filled(rect, radius, color32(color));
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, t.colors.border),
        StrokeKind::Inside,
    );
    let pad = 2.0 * t.spacing.panel - 4.0;
    let name = text_of(pick, "name")
        .or_else(|| text_of(pick, "hex"))
        .unwrap_or_default();
    painter.text(
        Pos2::new(rect.min.x + pad, rect.max.y - pad - 14.0),
        Align2::LEFT_BOTTOM,
        name,
        FontId::new(t.type_scale.title, fonts::bold()),
        ink,
    );
    painter.text(
        Pos2::new(rect.min.x + pad, rect.max.y - pad),
        Align2::LEFT_BOTTOM,
        "nearest name",
        FontId::proportional(t.type_scale.caption),
        ink.gamma_multiply(0.8),
    );

    let center = Pos2::new(
        rect.max.x - pad / 2.0 - DROPPER / 2.0,
        rect.min.y + pad / 2.0 + DROPPER / 2.0,
    );
    let dropper = Rect::from_center_size(center, Vec2::splat(DROPPER));
    let response = ui.interact(
        dropper,
        ui.scope_id().with("shade-mini-dropper"),
        Sense::click(),
    );
    let fill = if response.hovered() { 70 } else { 45 };
    ui.painter()
        .circle_filled(center, DROPPER / 2.0, Color32::from_black_alpha(fill));
    paint_eyedropper(ui, center, ink);
    focus_ring(ui, cx, &response, dropper, DROPPER as u8);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, EYEDROPPER_NAME));
    if response.on_hover_text(EYEDROPPER_NAME).clicked() {
        let _ = cx.run("pick.loupe.open", json!({}));
    }

    was(ui, cx, pick, rect, pad, ink);
}

/// The "Was" chip in the swatch's corner: the previous color behind a back arrow.
fn was(ui: &mut Ui, cx: &mut Cx, pick: &Value, swatch: Rect, pad: f32, ink: Color32) {
    let t = cx.tokens;
    let Some(previous) = pick.get("was").and_then(color_of) else {
        return;
    };
    let on = enabled(cx, "pick.revert");
    let size = Vec2::new(62.0, 24.0);
    let rect = Rect::from_min_size(swatch.max - Vec2::new(pad / 2.0, pad / 2.0) - size, size);
    let response = ui.interact(
        rect,
        ui.scope_id().with("shade-mini-was"),
        if on { Sense::click() } else { Sense::hover() },
    );
    let radius = CornerRadius::same((size.y / 2.0) as u8);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, color32(previous));
    let alpha = if on { 1.0 } else { 0.4 };
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.5, ink.gamma_multiply(0.8 * alpha)),
        StrokeKind::Inside,
    );
    let text_ink = ink_on(cx, previous).gamma_multiply(alpha);
    let arrow = rect.left_center() + Vec2::new(14.0, 0.0);
    let stroke = Stroke::new(1.4, text_ink);
    ui.painter().line_segment(
        [arrow - Vec2::new(4.0, 0.0), arrow + Vec2::new(4.0, 0.0)],
        stroke,
    );
    ui.painter().line_segment(
        [arrow - Vec2::new(4.0, 0.0), arrow + Vec2::new(-1.0, -3.0)],
        stroke,
    );
    ui.painter().line_segment(
        [arrow - Vec2::new(4.0, 0.0), arrow + Vec2::new(-1.0, 3.0)],
        stroke,
    );
    ui.painter().text(
        rect.right_center() - Vec2::new(10.0, 0.0),
        Align2::RIGHT_CENTER,
        "Was",
        FontId::new(t.type_scale.caption, fonts::bold()),
        text_ink,
    );
    if response.hovered() && on {
        ui.painter()
            .rect_filled(rect, radius, Color32::from_white_alpha(20));
    }
    focus_ring(ui, cx, &response, rect, radius.nw);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, on, WAS_NAME));
    let hex = text_of(pick.get("was").unwrap_or(&Value::Null), "hex")
        .unwrap_or_default()
        .to_string();
    if response.on_hover_text(format!("Revert to {hex}")).clicked() {
        let _ = cx.run("pick.revert", json!({}));
    }
}

fn focus_ring(ui: &Ui, cx: &Cx, response: &egui::Response, rect: Rect, radius: u8) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(radius),
            Stroke::new(2.0, cx.tokens.colors.accent_fg.gamma_multiply(0.5)),
            StrokeKind::Outside,
        );
    }
}

/// The value row: the entry, the copy button and the model dropdown. Returns the index into
/// [`MODELS`] to show.
fn value_row(ui: &mut Ui, cx: &mut Cx, pick: &Value, state: &mut MiniState) -> usize {
    let t = cx.tokens;
    let hex = text_of(pick, "hex").unwrap_or_default().to_string();
    let shown = cx
        .query("pick.format", json!({ "format": state.format }))
        .ok()
        .and_then(|v| text_of(&v, "text").map(str::to_owned))
        .unwrap_or_else(|| hex.clone());
    // Pinned on first show: a Shift-drag edits in HSV and must not switch the shown model.
    let mut model = *state.model.get_or_insert_with(|| {
        let current = cx.session().pick().current().model();
        MODELS
            .iter()
            .position(|(_, m, _)| *m == current)
            .unwrap_or(0)
    });
    let labels: Vec<&str> = MODELS.iter().map(|(label, _, _)| *label).collect();
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), t.spacing.control),
        Layout::right_to_left(Align::Center),
        |ui| {
            if ui
                .add(Dropdown::new(&t, MODEL_NAME, &mut model, &labels))
                .changed()
            {
                state.model = Some(model);
            }
            formats::copy_button(ui, cx);
            let width = ui.available_width();
            let mut text = state.draft.clone().unwrap_or_else(|| shown.clone());
            let response = ui
                .push_id("shade-mini-value", |ui| {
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
                if enter && text.trim() != shown {
                    let _ = cx.run("pick.set", json!({ "value": text.trim() }));
                }
            } else if response.has_focus() {
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    state.draft = None;
                    response.surrender_focus();
                } else if text != shown || state.draft.is_some() {
                    state.draft = Some(text);
                }
            } else {
                state.draft = None;
            }
        },
    );
    model
}

/// The model's sliders, plus alpha with Show Opacity.
fn sliders(ui: &mut Ui, cx: &mut Cx, index: usize, state: &mut MiniState) {
    let t = cx.tokens;
    let (_, model, model_id) = MODELS.get(index).copied().unwrap_or(MODELS[0]);
    let color = cx.session().pick().current().to_model(model);
    for channel in SliderChannel::all(model) {
        if channel == SliderChannel::Alpha && !state.show_opacity {
            continue;
        }
        let out = ColorSlider::new(&t, color, channel)
            .id_salt(("shade-mini-slider", model_id))
            .show(ui);
        ui.add_space(cx.tokens.spacing.grid * 1.5);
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
                        .then(|| format!("mini-adjust-{}", state.drags));
                    send(cx, model, model_id, channel, value, locked, coalesce);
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
) {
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
    let _ = cx.run(id, params);
}

/// The active palette: its dropdown and count, then its colors and "+".
fn palette_strip(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState, pick: &Value) {
    let t = cx.tokens;
    let list = super::palette_list(cx, "");
    let names: Vec<String> = list
        .get("palettes")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter_map(|p| p.get("name").and_then(Value::as_str))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let Some(active) = super::active_name(&list) else {
        ui.label(
            egui::RichText::new("No active palette. Make one on the Palettes tab.")
                .size(t.type_scale.caption)
                .color(t.colors.fg_dim),
        );
        return;
    };
    let palette = cx
        .query("palette.get", json!({ "name": active }))
        .unwrap_or_default();
    let colors = palette_colors(&palette);

    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), t.spacing.control),
        Layout::left_to_right(Align::Center),
        |ui| {
            let (icon, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
            paint_palette(ui, icon.center(), t.colors.fg);
            let labels: Vec<&str> = names.iter().map(String::as_str).collect();
            let mut chosen = names.iter().position(|n| *n == active).unwrap_or(0);
            if ui
                .add(Dropdown::new(&t, PALETTE_NAME, &mut chosen, &labels))
                .changed()
                && let Some(name) = names.get(chosen)
            {
                let _ = cx.run("palette.activate", json!({ "name": name }));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!("{} colors", colors.len()))
                        .size(t.type_scale.caption)
                        .color(t.colors.fg_dim),
                );
            });
        },
    );
    ui.add_space(t.spacing.grid);

    let current = text_of(pick, "hex").unwrap_or_default().to_string();
    let cell = STRIP_SWATCH + 2.0 * RING_OUTSET;
    let room = ((ui.available_width() - cell) / cell).floor().max(0.0) as usize;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (index, (color, hex, name)) in colors.iter().take(room).enumerate() {
            let color = *color;
            let out = ui
                .push_id(("shade-mini-strip", index), |ui| {
                    Swatch::new(&t, color)
                        .name(name.as_deref())
                        .size(STRIP_SWATCH)
                        .selected(*hex == current)
                        .show(ui)
                })
                .inner;
            if out.response.clicked() {
                let _ = cx.run("pick.set", json!({ "value": hex }));
            }
            let target = SwatchTarget {
                palette: active.clone(),
                index,
                hex: hex.clone(),
            };
            let _ = kit_menu::context(&t, &out.response, |m| menu::swatch(m, cx, state, &target));
        }
        let add = ui.add(Button::icon(&t, Icon::Plus, ADD_NAME));
        if add.clicked() {
            let _ = cx.run(
                "palette.color.add",
                json!({ "palette": active, "color": current }),
            );
        }
    });
}

/// A palette's colors (`palette.get`) as color, hex and name.
pub(crate) fn palette_colors(palette: &Value) -> Vec<(Color, String, Option<String>)> {
    palette
        .get("colors")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter_map(|c| {
                    let color = c.get("color")?;
                    Some((
                        color_of(color)?,
                        text_of(color, "hex")?.to_string(),
                        text_of(c, "name").map(str::to_owned),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}
