//! The Pick stage (docs/ux-guidelines.md §7 Pick): the hero swatch, tints and shades, and the
//! harmonies.
//!
//! Everything shown comes from queries: the color from `pick.get`, its rgb text from
//! `pick.format`, the strip from `pick.tints` and the cards from `pick.harmony`. Clicking a
//! tint or a harmony runs `pick.set`; "Add to palette" runs `palette.color.add`. The harmony
//! kind is view state, kept in egui memory.

use egui::epaint::Shadow;
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Rect, Response, Role, ScrollArea,
    Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use serde_json::{Value, json};
use shade_core::Color;
use shade_ui_kit::fonts;
use shade_ui_kit::widgets::checker::{color32, paint_checker};
use shade_ui_kit::widgets::{Button, Icon, Model, ModelColor, Segmented, on_fill};

use crate::dispatch::Cx;

/// Height of the hero swatch.
pub const HERO_HEIGHT: f32 = 220.0;
/// Room kept on the left for the floating rail.
const RAIL_CLEARANCE: f32 = 56.0;
/// Corner radius of the hero swatch.
const HERO_RADIUS: u8 = 24;
/// Steps in the tints and shades strip.
pub const TINT_STEPS: usize = 11;
/// Height of the tints and shades strip.
const STRIP_HEIGHT: f32 = 56.0;
/// Height of a harmony card.
const HARMONY_HEIGHT: f32 = 92.0;
/// The harmony kinds: segment labels and their `pick.harmony` ids.
pub const HARMONIES: &[(&str, &str)] = &[
    ("Complement", "complement"),
    ("Analogous", "analogous"),
    ("Triadic", "triadic"),
    ("Split", "split"),
];
/// The harmony shown first.
const DEFAULT_HARMONY: usize = 2;
/// OKLCH lightness above which text on a color is drawn dark.
const LIGHT_ABOVE: f64 = 0.72;

/// Draws the Pick editor stage.
pub fn show(ui: &mut Ui, cx: &mut Cx) {
    let Ok(state) = cx.query("pick.get", json!({})) else {
        return;
    };
    ScrollArea::vertical()
        .id_salt("shade-pick-stage")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let inner = ui.available_rect_before_wrap();
            let inner = Rect::from_min_max(inner.min + Vec2::new(RAIL_CLEARANCE, 0.0), inner.max);
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                content(ui, cx, &state);
            });
        });
}

/// The hero, the strip and the harmonies, top to bottom.
fn content(ui: &mut Ui, cx: &mut Cx, state: &Value) {
    hero(ui, cx, state);
    ui.add_space(1.5 * cx.tokens.spacing.panel);
    tints(ui, cx, state);
    ui.add_space(cx.tokens.spacing.panel);
    harmonies(ui, cx);
}

/// A color from a command result (`{ r, g, b, a }` in `0..=1`).
pub fn color_of(value: &Value) -> Option<Color> {
    let ch = |k: &str| value.get(k).and_then(Value::as_f64);
    Color::new(ch("r")?, ch("g")?, ch("b")?, ch("a").unwrap_or(1.0)).ok()
}

/// A string field of a command result.
pub fn text_of<'v>(value: &'v Value, key: &str) -> Option<&'v str> {
    value.get(key).and_then(Value::as_str)
}

/// The text color to draw on `color`: dark on light colors, white otherwise.
pub fn ink_on(cx: &Cx, color: Color) -> Color32 {
    let lightness = ModelColor::from_color(Model::Oklch, color)
        .values()
        .first()
        .copied()
        .unwrap_or(0.0);
    if lightness > LIGHT_ABOVE {
        Color32::from_rgb(0x1e, 0x1e, 0x1e)
    } else {
        on_fill(&cx.tokens)
    }
}

/// A section caption: a bold title on the left and, optionally, a dim note on the right.
fn caption(ui: &mut Ui, cx: &Cx, title: &str, note: Option<&str>) {
    let t = cx.tokens;
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(title)
                .font(FontId::new(t.type_scale.body, fonts::bold()))
                .color(t.colors.fg),
        );
        if let Some(note) = note {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(note)
                        .size(t.type_scale.caption)
                        .color(t.colors.fg_dim),
                );
            });
        }
    });
    ui.add_space(t.spacing.grid);
}

/// The hero swatch: name, hex and rgb, the palette chip and "Add to palette".
fn hero(ui: &mut Ui, cx: &mut Cx, state: &Value) {
    let t = cx.tokens;
    let Some(color) = color_of(state) else {
        return;
    };
    let hex = text_of(state, "hex").unwrap_or_default().to_string();
    let name = text_of(state, "name").unwrap_or_default().to_string();
    let rgb = cx
        .query("pick.format", json!({ "format": "rgb" }))
        .ok()
        .and_then(|v| text_of(&v, "text").map(str::to_owned))
        .unwrap_or_default();

    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), HERO_HEIGHT), Sense::hover());
    let radius = CornerRadius::same(HERO_RADIUS);
    let fill = color32(color);
    let painter = ui.painter();
    let shadow = Shadow {
        offset: [0, 12],
        blur: 40,
        spread: 0,
        color: fill.gamma_multiply(0.35),
    };
    painter.add(shadow.as_shape(rect, radius));
    if color.a() < 1.0 {
        paint_checker(painter, Id::unique("shade-pick-hero"), rect, radius, &t);
    }
    painter.rect_filled(rect, radius, fill);

    let ink = ink_on(cx, color);
    let pad = 2.0 * t.spacing.panel + 8.0;
    let title_pos = rect.min + Vec2::new(pad, pad);
    let title = if name.is_empty() { &hex } else { &name };
    let title_rect = painter.text(
        title_pos,
        Align2::LEFT_TOP,
        title,
        FontId::new(t.type_scale.title_large, fonts::bold()),
        ink,
    );
    painter.text(
        title_rect.left_bottom() + Vec2::new(0.0, t.spacing.grid),
        Align2::LEFT_TOP,
        format!("{hex}  ·  {rgb}"),
        FontId::monospace(t.type_scale.body),
        ink.gamma_multiply(0.8),
    );

    // The chips along the bottom.
    let chips = Rect::from_min_max(
        rect.left_bottom() + Vec2::new(pad, -pad - t.spacing.control),
        rect.right_bottom() - Vec2::new(pad, pad),
    );
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(chips)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let palette = active_palette(cx);
    let in_palette = palette
        .as_ref()
        .is_some_and(|(_, colors)| colors.iter().any(|c| c.eq_ignore_ascii_case(&hex)));
    if let (Some((palette, _)), true) = (&palette, in_palette) {
        chip(&mut row, cx, ink, &format!("In {palette}"));
    }
    let contrast = cx.query("pick.contrast", json!({ "fg": "#FFFFFF", "bg": hex }));
    if let Some(ratio) = contrast
        .ok()
        .and_then(|c| c.get("ratio").and_then(Value::as_f64))
    {
        chip(&mut row, cx, ink, &format!("White text {ratio:.1} : 1"));
    }
    if palette.is_some() && !in_palette {
        row.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let add = ui.add(
                Button::new(&t, "Add to palette")
                    .with_icon(Icon::Plus)
                    .flat(),
            );
            if add.clicked() {
                let _ = cx.run("palette.color.add", json!({ "color": hex }));
            }
        });
    }
}

/// The active palette's name and its colors' hex values.
fn active_palette(cx: &mut Cx) -> Option<(String, Vec<String>)> {
    let list = cx.query("palette.list", json!({})).ok()?;
    let palettes = list.get("palettes")?.as_array()?;
    let active = palettes
        .iter()
        .find(|p| p.get("active").and_then(Value::as_bool) == Some(true))?;
    let name = text_of(active, "name")?.to_string();
    let colors = active
        .get("colors")
        .and_then(Value::as_array)
        .map(|c| {
            c.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Some((name, colors))
}

/// A translucent label chip on the hero.
fn chip(ui: &mut Ui, cx: &Cx, ink: Color32, text: &str) -> Response {
    let t = cx.tokens;
    let font = FontId::proportional(t.type_scale.body);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, ink);
    let size = Vec2::new(galley.size().x + 2.0 * t.spacing.panel, t.spacing.control);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(255), ink.gamma_multiply(0.14));
    painter.galley(rect.center() - galley.size() / 2.0, galley, ink);
    let label = text.to_string();
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, label.clone()));
    response
}

/// One clickable color cell: paints `color`, names itself "`prefix` `hex`" and runs `pick.set`
/// when clicked.
fn color_cell(
    ui: &mut Ui,
    cx: &mut Cx,
    prefix: &str,
    rect: Rect,
    color: &Value,
    radius: CornerRadius,
) {
    let Some(c) = color_of(color) else {
        return;
    };
    let hex = text_of(color, "hex").unwrap_or_default().to_string();
    let id = ui
        .scope_id()
        .with(("shade-pick-cell", rect.min.x as i32, rect.min.y as i32));
    let response = ui.interact(rect, id, Sense::click());
    if c.a() < 1.0 {
        paint_checker(ui.painter(), id, rect, radius, &cx.tokens);
    }
    ui.painter().rect_filled(rect, radius, color32(c));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, radius, Color32::from_white_alpha(20));
    }
    let label = format!("{prefix} {hex}");
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label.clone()));
    let response = response.on_hover_text(&hex);
    if response.clicked() {
        let _ = cx.run("pick.set", json!({ "value": hex }));
    }
}

/// The tints and shades strip, lightest first. The step that is the current color is ringed.
fn tints(ui: &mut Ui, cx: &mut Cx, state: &Value) {
    let t = cx.tokens;
    caption(
        ui,
        cx,
        "Tints and shades",
        Some("Click to use, drag to the tray to save"),
    );
    let Ok(result) = cx.query("pick.tints", json!({ "steps": TINT_STEPS })) else {
        return;
    };
    let colors = result
        .get("colors")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if colors.is_empty() {
        return;
    }
    let hex = text_of(state, "hex").unwrap_or_default();
    let (strip, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), STRIP_HEIGHT),
        Sense::hover(),
    );
    let radius = t.radii.card;
    let width = strip.width() / colors.len() as f32;
    let last = colors.len() - 1;
    let mut ring = None;
    for (i, color) in colors.iter().enumerate() {
        let x0 = strip.min.x + width * i as f32;
        let cell = Rect::from_min_max(
            egui::pos2(x0.round(), strip.min.y),
            egui::pos2((x0 + width).round(), strip.max.y),
        );
        let corners = CornerRadius {
            nw: if i == 0 { radius } else { 0 },
            sw: if i == 0 { radius } else { 0 },
            ne: if i == last { radius } else { 0 },
            se: if i == last { radius } else { 0 },
        };
        color_cell(ui, cx, "Tint", cell, color, corners);
        if ring.is_none() && text_of(color, "hex").is_some_and(|h| h.eq_ignore_ascii_case(hex)) {
            ring = Some(cell);
        }
    }
    if let Some(cell) = ring {
        ui.painter().rect_stroke(
            cell.shrink(4.0),
            CornerRadius::same(t.radii.button),
            Stroke::new(2.0, on_fill(&t)),
            StrokeKind::Inside,
        );
    }
}

/// The harmonies: a kind switcher and one card per color.
fn harmonies(ui: &mut Ui, cx: &mut Cx) {
    let t = cx.tokens;
    let kind_id = Id::unique("shade-pick-harmony-kind");
    let mut kind = ui
        .data(|d| d.get_temp::<usize>(kind_id))
        .unwrap_or(DEFAULT_HARMONY)
        .min(HARMONIES.len() - 1);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Harmonies")
                .font(FontId::new(t.type_scale.body, fonts::bold()))
                .color(t.colors.fg),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let labels: Vec<&str> = HARMONIES.iter().map(|(label, _)| *label).collect();
            if ui
                .add(Segmented::new(
                    &t,
                    "shade-pick-harmonies",
                    &mut kind,
                    &labels,
                ))
                .changed()
            {
                ui.data_mut(|d| d.insert_temp(kind_id, kind));
            }
        });
    });
    ui.add_space(t.spacing.grid);

    let id = HARMONIES.get(kind).map_or("triadic", |(_, id)| *id);
    let Ok(result) = cx.query("pick.harmony", json!({ "kind": id })) else {
        return;
    };
    let colors = result
        .get("colors")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if colors.is_empty() {
        return;
    }
    let gap = t.spacing.panel;
    let (row, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), HARMONY_HEIGHT),
        Sense::hover(),
    );
    let n = colors.len() as f32;
    let width = (row.width() - gap * (n - 1.0)) / n;
    let radius = CornerRadius::same(t.radii.card);
    for (i, color) in colors.iter().enumerate() {
        let x0 = row.min.x + (width + gap) * i as f32;
        let card = Rect::from_min_size(egui::pos2(x0, row.min.y), Vec2::new(width, row.height()));
        color_cell(ui, cx, "Harmony", card, color, radius);
        if let (Some(c), Some(hex)) = (color_of(color), text_of(color, "hex")) {
            ui.painter().text(
                card.left_bottom() + Vec2::new(t.spacing.panel + 4.0, -t.spacing.panel - 6.0),
                Align2::LEFT_BOTTOM,
                hex,
                FontId::monospace(t.type_scale.caption),
                ink_on(cx, c),
            );
        }
    }
}
