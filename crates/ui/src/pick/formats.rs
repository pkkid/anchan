//! Copying the color: the Formats inspector tab, the "Copy as" menu on the Adjust tab's copy
//! button, and the "Copy as" list under the Adjust sliders.
//!
//! - Every format comes from `pick.format.list`, which writes the current color in each one,
//!   so every row and menu entry shows the live value.
//! - Copy buttons and menu entries run `pick.copy { format }`; `pick.copy` asks the window for
//!   the "Copied" toast itself, so Ctrl+1..3 (bound in the keymap) get one too.
//! - Stars edit `pick.starred_formats` through `settings.set`. The setting's own `max` (three)
//!   is checked first, so starring a fourth format shows why it cannot, instead of the
//!   setting's type error.

use std::sync::Arc;

use anchan_ui_kit::fonts;
use anchan_ui_kit::widgets::{Button, Icon, menu};
use egui::epaint::{Mesh, Shape};
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, CornerRadius, FontId, Galley, Pos2, Rect, Role, Sense, Stroke, TextFormat, Ui, Vec2,
    WidgetInfo,
};
use serde_json::{Value, json};

use super::stage::text_of;
use crate::dispatch::Cx;

/// The setting that holds the starred formats, in slot order (Ctrl+1..3).
pub const STARRED_KEY: &str = "pick.starred_formats";
/// The formats of the Adjust tab's "Copy as" list.
pub const QUICK: &[&str] = &["hex", "rgb", "hsl", "hsv"];
/// The accessible name of the copy button that opens the "Copy as" menu.
pub const COPY_NAME: &str = "Copy color";
/// The heading of the copy menu and of the Adjust tab's list.
pub const COPY_AS: &str = "Copy as";
/// How many formats can be starred when the setting does not say.
const DEFAULT_MAX_STARRED: usize = 3;
/// Height of a format row.
const ROW_HEIGHT: f32 = 42.0;
/// Width of a row's format label column.
const LABEL_WIDTH: f32 = 60.0;
/// Size of a row's star and copy buttons.
const BUTTON_SIZE: f32 = 28.0;

/// One format as `pick.format.list` gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Format {
    /// The format id (`hex`, `rgb_percent`).
    pub id: String,
    /// The short label (`HEX`, `RGB %`).
    pub label: String,
    /// The current color written in this format.
    pub text: String,
}

/// Every format with the current color written in it, in `pick.format.list` order.
pub fn formats(cx: &mut Cx) -> Vec<Format> {
    let Ok(list) = cx.query("pick.format.list", json!({})) else {
        return Vec::new();
    };
    list.get("formats")
        .and_then(Value::as_array)
        .map(|formats| {
            formats
                .iter()
                .filter_map(|f| {
                    Some(Format {
                        id: text_of(f, "id")?.to_string(),
                        label: text_of(f, "label")?.to_string(),
                        text: text_of(f, "example")?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The starred format ids in slot order, and how many the setting allows.
pub fn starred(cx: &mut Cx) -> (Vec<String>, usize) {
    let Ok(setting) = cx.query("settings.get", json!({ "key": STARRED_KEY })) else {
        return (Vec::new(), DEFAULT_MAX_STARRED);
    };
    let ids = setting
        .get("value")
        .and_then(Value::as_array)
        .map(|v| {
            v.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let max = setting
        .get("accepts")
        .and_then(|a| a.get("max"))
        .and_then(Value::as_u64)
        .and_then(|m| usize::try_from(m).ok())
        .unwrap_or(DEFAULT_MAX_STARRED);
    (ids, max)
}

/// The shortcut that copies starred slot `index` (0-based).
fn slot_accel(index: usize) -> String {
    format!("Ctrl+{}", index + 1)
}

/// Copies the color in format `id`.
fn copy(cx: &mut Cx, id: &str) {
    let _ = cx.run("pick.copy", json!({ "format": id }));
}

/// Stars or unstars format `id`. Starring past the limit is refused with a toast saying why.
fn toggle_star(cx: &mut Cx, format: &Format, starred: &[String], max: usize) {
    let mut next = starred.to_vec();
    if let Some(i) = next.iter().position(|s| *s == format.id) {
        next.remove(i);
    } else if next.len() >= max {
        cx.toast(format!(
            "Only {max} formats can be starred. Unstar one to star {}.",
            format.label
        ));
        return;
    } else {
        next.push(format.id.clone());
    }
    let _ = cx.run("settings.set", json!({ "key": STARRED_KEY, "value": next }));
}

/// The Formats tab: every format with its live value, a star and a copy button.
pub fn show(ui: &mut Ui, cx: &mut Cx) {
    let t = cx.tokens;
    let all = formats(cx);
    let (stars, max) = starred(cx);
    let note = format!(
        "Star up to {max} formats to copy them with {}.",
        (0..max).map(slot_accel).collect::<Vec<_>>().join(", ")
    );
    ui.label(
        egui::RichText::new(note)
            .size(t.type_scale.caption)
            .color(t.colors.fg_dim),
    );
    ui.add_space(t.spacing.panel);
    rows(ui, cx, &all, &stars, Some(max));
}

/// The "Copy as" list under the Adjust sliders: the [`QUICK`] formats.
pub fn copy_as(ui: &mut Ui, cx: &mut Cx) {
    let t = cx.tokens;
    let quick: Vec<Format> = formats(cx)
        .into_iter()
        .filter(|f| QUICK.contains(&f.id.as_str()))
        .collect();
    if quick.is_empty() {
        return;
    }
    let (stars, _) = starred(cx);
    ui.add_space(t.spacing.panel);
    ui.label(
        egui::RichText::new(COPY_AS.to_uppercase())
            .font(FontId::new(t.type_scale.caption, fonts::medium()))
            .color(t.colors.fg_dim),
    );
    ui.add_space(t.spacing.grid);
    rows(ui, cx, &quick, &stars, None);
}

/// The copy button: an icon button (accent when `accent`) that opens the "Copy as" menu, one
/// entry per format written in it, the default (first starred) marked and the starred ones
/// with their keys.
pub fn copy_button(ui: &mut Ui, cx: &mut Cx, accent: bool) {
    let t = cx.tokens;
    let button = Button::icon(&t, Icon::Copy, COPY_NAME);
    let button = ui.add(if accent { button.accent() } else { button });
    let all = formats(cx);
    let (stars, _) = starred(cx);
    // `pick.copy {}` uses the first starred format, or hex when none is starred.
    let default = stars.first().map_or("hex", String::as_str);
    let chosen = menu::popover(&t, &button, |m| {
        m.section(COPY_AS);
        let mut chosen = None;
        for f in &all {
            let slot = stars.iter().position(|s| *s == f.id);
            let accel = slot.map(slot_accel);
            if m.radio(&f.text, f.id == default, accel.as_deref())
                .clicked()
            {
                chosen = Some(f.id.clone());
            }
        }
        chosen
    })
    .flatten();
    if let Some(id) = chosen {
        copy(cx, &id);
    }
}

/// A card of format rows. `star_max` makes the stars toggles (the Formats tab); without it a
/// starred format only shows its star.
fn rows(ui: &mut Ui, cx: &mut Cx, list: &[Format], stars: &[String], star_max: Option<usize>) {
    let t = cx.tokens;
    if list.is_empty() {
        return;
    }
    let (card, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), ROW_HEIGHT * list.len() as f32),
        Sense::hover(),
    );
    ui.painter()
        .rect_filled(card, CornerRadius::same(t.radii.card), t.colors.card_bg);
    for (i, f) in list.iter().enumerate() {
        let rect = Rect::from_min_size(
            card.min + Vec2::new(0.0, ROW_HEIGHT * i as f32),
            Vec2::new(card.width(), ROW_HEIGHT),
        );
        if i > 0 {
            ui.painter().hline(
                rect.x_range(),
                rect.min.y,
                Stroke::new(1.0, t.colors.border),
            );
        }
        let slot = stars.iter().position(|s| *s == f.id);
        row(ui, cx, rect, f, slot, star_max, stars);
    }
}

/// One format row: the label, the value, the star and the copy button.
fn row(
    ui: &mut Ui,
    cx: &mut Cx,
    rect: Rect,
    format: &Format,
    slot: Option<usize>,
    star_max: Option<usize>,
    stars: &[String],
) {
    let t = cx.tokens;
    let pad = t.spacing.panel + 4.0;
    let cy = rect.center().y;
    ui.painter().text(
        Pos2::new(rect.min.x + pad, cy),
        Align2::LEFT_CENTER,
        &format.label,
        FontId::new(t.type_scale.caption, fonts::bold()),
        t.colors.fg_dim,
    );
    let copy_rect = Rect::from_center_size(
        Pos2::new(rect.max.x - pad / 2.0 - BUTTON_SIZE / 2.0, cy),
        Vec2::splat(BUTTON_SIZE),
    );
    let star_rect = copy_rect.translate(Vec2::new(-BUTTON_SIZE, 0.0));
    let value_x = rect.min.x + pad + LABEL_WIDTH;
    let galley = value_galley(ui, cx, &format.text, star_rect.min.x - value_x);
    ui.painter().galley(
        Pos2::new(value_x, cy - galley.size().y / 2.0),
        galley,
        t.colors.fg,
    );

    let copy_button = ui.put(
        copy_rect,
        Button::icon(&t, Icon::Copy, format!("Copy {}", format.label)).flat(),
    );
    let copy_button = copy_button.on_hover_text(format!("Copy {}", format.text));
    if copy_button.clicked() {
        copy(cx, &format.id);
    }

    match star_max {
        Some(max) => {
            if star(ui, cx, star_rect, format, slot).clicked() {
                toggle_star(cx, format, stars, max);
            }
        }
        None if slot.is_some() => {
            paint_star(ui, cx, star_rect, true, false);
        }
        None => {}
    }
}

/// A row's value in monospace: at body size when it fits in `width`, else at caption size,
/// cut with an ellipsis as a last resort.
fn value_galley(ui: &Ui, cx: &Cx, text: &str, width: f32) -> Arc<Galley> {
    let t = cx.tokens;
    let fg = t.colors.fg;
    let body =
        ui.painter()
            .layout_no_wrap(text.to_string(), FontId::monospace(t.type_scale.body), fg);
    if body.size().x <= width {
        return body;
    }
    let mut job = LayoutJob::single_section(
        text.to_string(),
        TextFormat::simple(FontId::monospace(t.type_scale.caption), fg),
    );
    job.wrap = TextWrapping {
        max_width: width.max(0.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ui.painter().layout_job(job)
}

/// The star toggle of a row. Its tooltip names the shortcut of a starred format.
fn star(ui: &mut Ui, cx: &Cx, rect: Rect, format: &Format, slot: Option<usize>) -> egui::Response {
    let id = ui.scope_id().with(("anchan-pick-star", &format.id));
    let response = ui.interact(rect, id, Sense::click());
    paint_star(ui, cx, rect, slot.is_some(), response.hovered());
    if response.has_focus() {
        // The same keyboard focus ring as the ui-kit controls.
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(cx.tokens.radii.button),
            Stroke::new(2.0, cx.tokens.colors.accent_fg.gamma_multiply(0.5)),
            egui::StrokeKind::Outside,
        );
    }
    let name = format!("Star {}", format.label);
    let on = slot.is_some();
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, name.clone()));
    let tip = match slot {
        Some(i) => format!("Starred: {} copies it", slot_accel(i)),
        None => "Star to copy with Ctrl+1..3".to_string(),
    };
    response.on_hover_text(tip)
}

/// A five-pointed star in `rect`: filled with the accent when `on`, an outline otherwise.
fn paint_star(ui: &Ui, cx: &Cx, rect: Rect, on: bool, hovered: bool) {
    let t = cx.tokens;
    let center = rect.center();
    let outer = 6.5;
    let inner = outer * 0.45;
    let points: Vec<Pos2> = (0..10)
        .map(|k| {
            let r = if k % 2 == 0 { outer } else { inner };
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * k as f32 / 5.0;
            center + Vec2::new(a.cos(), a.sin()) * r
        })
        .collect();
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(
            rect,
            CornerRadius::same(t.radii.button),
            t.colors.fg.gamma_multiply(0.08),
        );
    }
    let color = if on {
        t.colors.accent_bg
    } else {
        t.colors.fg_dim
    };
    if on {
        let mut mesh = Mesh::default();
        mesh.colored_vertex(center, color);
        for p in &points {
            mesh.colored_vertex(*p, color);
        }
        for k in 0..10u32 {
            mesh.add_triangle(0, 1 + k, 1 + (k + 1) % 10);
        }
        painter.add(Shape::mesh(mesh));
    }
    painter.add(Shape::closed_line(points, Stroke::new(1.2, color)));
}
