//! The mini picker's Adjust tab.
//!
//! - The swatch (100 px): the color with its name (on the line of "Was"), a round copy button
//!   (`pick.copy` in the value entry's format) and a round eyedropper button
//!   (`pick.eyedropper`: the magnifier or the desktop's picker, per `pick.magnifier`), and the
//!   "Was" chip (`pick.revert`, disabled while the color already is "Was").
//! - The value row: the entry writes the color in the chosen format; its chevron opens the
//!   format dropdown (every format with the current color in it, `pick.format.list`). Enter
//!   sends the typed text to `pick.set`, Esc or leaving the field drops it. The model dropdown
//!   picks the sliders' model.
//! - The sliders: each sends `pick.adjust` (alpha: `pick.alpha.set`, hidden without Show
//!   Opacity), one coalesce key per drag. Shift while dragging changes only the brightness.
//! - The palette strip: the dropdown lists "Recent colors" and the palettes. Choosing a palette
//!   makes it active (`palette.activate`); choosing Recent colors only shows it here
//!   ([`MiniState::strip_recent`]), as it is never the active palette. A click on a color runs
//!   `pick.set` and selects it, right-click opens the swatch menu, and "+" adds the current
//!   color (`palette.color.add`). In a palette (not Recent colors), dragging a color reorders it
//!   (`palette.color.move`) and Delete removes the selected one, as on the Palettes tab.

use anchan_ui_kit::fonts;
use anchan_ui_kit::widgets::checker::color32;
use anchan_ui_kit::widgets::slider::{ColorSlider, SliderChannel, SliderEvent};
use anchan_ui_kit::widgets::swatch::{RING_OUTSET, Swatch};
use anchan_ui_kit::widgets::{Button, Dropdown, Entry, Icon, menu as kit_menu};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Key, Layout, Pos2, Rect, Role, Sense, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo,
};
use serde_json::{Value, json};

use super::{MiniState, SwatchTarget, menu, palettes};
use crate::dispatch::Cx;
use crate::palette_tray::{self, PaletteColor};
use crate::pick::adjust::{ENTRY_NAME, MODEL_NAME, MODELS, WAS_NAME, send};
use crate::pick::formats;
use crate::pick::stage::{color_of, ink_on, text_of};

/// Height of the swatch.
pub const SWATCH_HEIGHT: f32 = 100.0;
/// The accessible name of the eyedropper button.
pub const EYEDROPPER_NAME: &str = "Pick color";
/// The accessible name of the value entry's format dropdown.
pub const FORMAT_NAME: &str = "Color format";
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
/// Size of the eyedropper button's icon.
const DROPPER_ICON: f32 = 20.0;
/// Size of the copy button's icon.
const COPY_ICON: f32 = 18.0;
/// Size of the "Was" chip.
const WAS_SIZE: Vec2 = Vec2::new(62.0, 24.0);
/// The accessible name of the swatch's copy button.
pub const COPY_NAME: &str = "Copy color";

/// Draws the Adjust tab.
pub fn show(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState) {
    let Ok(pick) = cx.query("pick.get", json!({})) else {
        return;
    };
    let gap = cx.tokens.spacing.panel;
    // The window is a fixed 556 pt: spacing is explicit so everything fits.
    ui.spacing_mut().item_spacing.y = 0.0;
    swatch(ui, cx, state, &pick);
    ui.add_space(gap);
    let model = value_row(ui, cx, &pick, state);
    ui.add_space(gap);
    sliders(ui, cx, model, state);
    ui.add_space(gap);
    let t = cx.tokens;
    let (line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        line.x_range(),
        line.center().y,
        Stroke::new(1.0, t.colors.border),
    );
    ui.add_space(gap);
    palette_strip(ui, cx, state, &pick);
}

/// The swatch: the color, its name, the copy and eyedropper buttons and "Was".
fn swatch(ui: &mut Ui, cx: &mut Cx, state: &MiniState, pick: &Value) {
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
        anchan_ui_kit::widgets::checker::paint_checker(
            painter,
            ui.scope_id().with("anchan-mini-swatch"),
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
    // On the line of the "Was" chip in the other bottom corner.
    painter.text(
        Pos2::new(rect.min.x + pad, rect.max.y - pad / 2.0 - WAS_SIZE.y / 2.0),
        Align2::LEFT_CENTER,
        name,
        FontId::new(t.type_scale.title, fonts::bold()),
        ink,
    );

    let center = Pos2::new(
        rect.max.x - pad / 2.0 - DROPPER / 2.0,
        rect.min.y + pad / 2.0 + DROPPER / 2.0,
    );
    let dropper = Rect::from_center_size(center, Vec2::splat(DROPPER));
    let response = ui.interact(
        dropper,
        ui.scope_id().with("anchan-mini-dropper"),
        Sense::click(),
    );
    let fill = if response.hovered() { 70 } else { 45 };
    ui.painter()
        .circle_filled(center, DROPPER / 2.0, Color32::from_black_alpha(fill));
    if let Some(symbol) = Icon::Eyedropper.symbol() {
        ui.painter().text(
            center,
            Align2::CENTER_CENTER,
            symbol,
            FontId::new(DROPPER_ICON, egui::FontFamily::Name(fonts::ICONS.into())),
            ink,
        );
    }
    focus_ring(ui, cx, &response, dropper, DROPPER as u8);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, EYEDROPPER_NAME));
    if response.on_hover_text(EYEDROPPER_NAME).clicked() {
        let _ = cx.run("pick.eyedropper", json!({}));
    }

    // Copy, beside the eyedropper: the value in the entry's format (`pick.copy`).
    let copy_center = center - Vec2::new(DROPPER + 2.0 * t.spacing.grid, 0.0);
    let copy = Rect::from_center_size(copy_center, Vec2::splat(DROPPER));
    let response = ui.interact(copy, ui.scope_id().with("anchan-mini-copy"), Sense::click());
    let fill = if response.hovered() { 70 } else { 45 };
    ui.painter()
        .circle_filled(copy_center, DROPPER / 2.0, Color32::from_black_alpha(fill));
    if let Some(symbol) = Icon::Copy.symbol() {
        ui.painter().text(
            copy_center,
            Align2::CENTER_CENTER,
            symbol,
            FontId::new(COPY_ICON, egui::FontFamily::Name(fonts::ICONS.into())),
            ink,
        );
    }
    focus_ring(ui, cx, &response, copy, DROPPER as u8);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, COPY_NAME));
    if response.on_hover_text(COPY_NAME).clicked() {
        formats::copy(cx, &state.format);
    }

    was(ui, cx, pick, rect, pad, ink);
}

/// The "Was" chip in the swatch's corner: the previous color behind a back arrow.
fn was(ui: &mut Ui, cx: &mut Cx, pick: &Value, swatch: Rect, pad: f32, ink: Color32) {
    let t = cx.tokens;
    let Some(previous) = pick.get("was").and_then(color_of) else {
        return;
    };
    let on = cx.enabled("pick.revert");
    let size = WAS_SIZE;
    let rect = Rect::from_min_size(swatch.max - Vec2::new(pad / 2.0, pad / 2.0) - size, size);
    let response = ui.interact(
        rect,
        ui.scope_id().with("anchan-mini-was"),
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
            let width = ui.available_width();
            let mut text = state.draft.clone().unwrap_or_else(|| shown.clone());
            let button = t.spacing.control;
            let response = ui
                .push_id("anchan-mini-value", |ui| {
                    ui.add(
                        Entry::new(&t, &mut text, ENTRY_NAME)
                            .monospace()
                            .width(width)
                            .trailing(button - 2.0 * t.spacing.grid),
                    )
                })
                .inner;
            format_dropdown(ui, cx, state, response.rect, button);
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

/// The chevron at the right end of the value entry: a popover of every color format with the
/// current color written in it (`pick.format.list`); choosing one sets the format the entry
/// writes the color in.
fn format_dropdown(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState, entry: Rect, size: f32) {
    let t = cx.tokens;
    let rect = Rect::from_min_max(Pos2::new(entry.max.x - size, entry.min.y), entry.max);
    let mut slot = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let chevron = slot.add(Button::icon(&t, Icon::ChevronDown, FORMAT_NAME).flat());
    let all = formats::formats(cx);
    let chosen = kit_menu::popover(&t, &chevron, |m| {
        let mut chosen = None;
        for f in &all {
            if m.radio(&f.text, f.id == state.format, None).clicked() {
                chosen = Some(f.id.clone());
            }
        }
        chosen
    })
    .flatten();
    if let Some(id) = chosen {
        state.format = id;
        state.draft = None;
    }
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
            .id_salt(("anchan-mini-slider", model_id))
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

/// The active palette: its dropdown and count, then its colors and "+".
fn palette_strip(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState, pick: &Value) {
    let t = cx.tokens;
    let palettes = palette_tray::list(cx, None);
    let recent = palettes.iter().find(|p| p.auto).map(|p| p.name.clone());
    let active = palettes.iter().find(|p| p.active).map(|p| p.name.clone());
    if recent.is_none() {
        state.strip_recent = false;
    }
    // Recent colors only shows here; the others become active when chosen.
    let shown = match (&recent, &active) {
        (Some(r), _) if state.strip_recent => r.clone(),
        (_, Some(a)) => a.clone(),
        (Some(r), None) => r.clone(),
        (None, None) => {
            ui.label(
                egui::RichText::new("No active palette. Make one on the Palettes tab.")
                    .size(t.type_scale.caption)
                    .color(t.colors.fg_dim),
            );
            return;
        }
    };
    let showing_recent = recent.as_deref() == Some(shown.as_str());
    let names: Vec<&str> = palettes.iter().map(|p| p.name.as_str()).collect();
    let colors = palette_tray::get(cx, &shown)
        .map(|p| p.colors)
        .unwrap_or_default();

    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), t.spacing.control),
        Layout::left_to_right(Align::Center),
        |ui| {
            let mut chosen = names.iter().position(|n| *n == shown).unwrap_or(0);
            if ui
                .add(Dropdown::new(&t, PALETTE_NAME, &mut chosen, &names))
                .changed()
                && let Some(name) = names.get(chosen)
            {
                state.strip_recent = recent.as_deref() == Some(*name);
                state.selected = None;
                if !state.strip_recent {
                    let _ = cx.run("palette.activate", json!({ "name": name }));
                }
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

    // Delete removes the strip's selected color, and dragging one reorders it, as on the
    // Palettes tab; not in Recent colors, which only changes there.
    let mine = state
        .selected
        .as_ref()
        .is_some_and(|s| s.palette.eq_ignore_ascii_case(&shown) && !s.recent);
    if mine && !showing_recent {
        palettes::delete_selected(ui, cx, state);
    }

    let current = text_of(pick, "hex").unwrap_or_default().to_string();
    let cell = STRIP_SWATCH + 2.0 * RING_OUTSET;
    let room = ((ui.available_width() - cell) / cell).floor().max(0.0) as usize;
    let mut zones = Vec::new();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (index, PaletteColor { color, hex, name }) in colors.iter().take(room).enumerate() {
            let color = *color;
            let target = SwatchTarget {
                recent: showing_recent,
                palette: shown.clone(),
                index,
                hex: hex.clone(),
            };
            let selected = match &state.selected {
                Some(sel) if sel.palette.eq_ignore_ascii_case(&shown) => *sel == target,
                _ => *hex == current,
            };
            let out = ui
                .push_id(("anchan-mini-strip", index), |ui| {
                    Swatch::new(&t, color)
                        .name(Some(name))
                        .size(STRIP_SWATCH)
                        .selected(selected)
                        .no_drop()
                        .show(ui)
                })
                .inner;
            if out.response.clicked() {
                let _ = cx.run("pick.set", json!({ "value": hex }));
                state.selected = Some(target.clone());
            }
            if out.response.drag_started() && !showing_recent {
                state.color_drag = Some(target.clone());
            }
            zones.push(palettes::Zone {
                rect: out.response.rect,
                palette: shown.clone(),
                index,
                recent: showing_recent,
                card: false,
            });
            let _ = kit_menu::context(&t, &out.response, |m| menu::swatch(m, cx, state, &target));
        }
        if !showing_recent {
            let add = ui.add(Button::icon(&t, Icon::Plus, ADD_NAME));
            // Dropped on +: the end of the palette.
            zones.push(palettes::Zone {
                rect: add.rect,
                palette: shown.clone(),
                index: colors.len(),
                recent: false,
                card: false,
            });
            if add.clicked() {
                let _ = cx.run(
                    "palette.color.add",
                    json!({ "palette": shown, "color": current }),
                );
            }
        }
    });
    palettes::drop_color(ui, cx, state, &zones);
}
