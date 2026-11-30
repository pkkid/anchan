//! The Layers tab: the annotations top first, each with its kind and a short summary, over the
//! screenshot itself. Click selects (Ctrl-click adds or removes), dragging a row reorders
//! (`snap.annot.reorder` with an index), and the buttons under the list bring the selection
//! forward, send it back or delete it.
//!
//! Everything goes through commands: `snap.annot.select`, `snap.annot.reorder` and
//! `snap.annot.delete`. Delete asks nothing: it is one undo step.

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align, Align2, CornerRadius, FontId, Layout, Pos2, Rect, Response, RichText, Role, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use serde_json::{Value, json};
use shade_ui_kit::Tokens;
use shade_ui_kit::widgets::Button;

use super::RAIL;
use super::style::kind;
use crate::dispatch::Cx;

/// Height of a layer row.
const ROW: f32 = 48.0;

/// One row of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    /// The annotation id, as `snap.inspect` gives it.
    pub id: Value,
    /// The kind id (`arrow`, `text`, ...).
    pub kind: String,
    /// The row title: the text of a text, "Step 2" for a badge, the kind otherwise.
    pub title: String,
    /// The summary under it: "Curved · 5 px", "Strength 12".
    pub subtitle: String,
    /// The glyph in its icon tile (the tool's key on the rail).
    pub glyph: &'static str,
}

impl Layer {
    /// The accessible name of its row: title and summary.
    pub fn label(&self) -> String {
        format!("{}, {}", self.title, self.subtitle)
    }
}

/// The layers of `state` (`snap.inspect`), top first.
pub fn layers(state: &Value) -> Vec<Layer> {
    let annotations = state
        .get("annotations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut step = 0;
    let mut out: Vec<Layer> = annotations
        .iter()
        .map(|a| {
            let shape = a.get("shape").cloned().unwrap_or_default();
            let kind_id = shape
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            if kind_id == "number" {
                step += 1;
            }
            let (title, subtitle) = describe(&kind_id, &shape, step);
            let glyph = RAIL.iter().find(|t| t.id == kind_id).map_or("?", |t| t.key);
            Layer {
                id: a.get("id").cloned().unwrap_or_default(),
                kind: kind_id,
                title,
                subtitle,
                glyph,
            }
        })
        .collect();
    out.reverse();
    out
}

/// A width for a summary: `5 px`, `0.5 px`.
fn px(v: Option<f64>) -> String {
    let v = v.unwrap_or(0.0);
    if (v - v.round()).abs() < 0.05 {
        format!("{v:.0} px")
    } else {
        format!("{v:.1} px")
    }
}

/// Capitalizes a style value: `curved` to `Curved`.
fn word(v: Option<&str>) -> String {
    let v = v.unwrap_or_default();
    let mut chars = v.chars();
    chars.next().map_or_else(String::new, |c| {
        c.to_uppercase().chain(chars).collect::<String>()
    })
}

/// The title and summary of one annotation. `step` is its badge number.
fn describe(kind_id: &str, shape: &Value, step: usize) -> (String, String) {
    let style = shape.get("style").cloned().unwrap_or_default();
    let name = kind(kind_id).map_or("Annotation", |k| k.name).to_owned();
    let num = |v: &Value, key: &str| v.get(key).and_then(Value::as_f64);
    match kind_id {
        "arrow" => {
            let line = style.get("line").cloned().unwrap_or_default();
            let path = word(style.get("path").and_then(Value::as_str));
            (name, format!("{path} · {}", px(num(&line, "width"))))
        }
        "rect" | "oval" => {
            let mut sub = px(num(&style, "width"));
            if style.get("fill").is_some_and(|f| !f.is_null()) {
                sub.push_str(" · filled");
            }
            (name, sub)
        }
        "text" => {
            let text = shape
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let line = text.lines().next().unwrap_or_default().trim();
            let title = if line.is_empty() {
                name.clone()
            } else if line.chars().count() > 40 {
                format!("{}…", line.chars().take(39).collect::<String>())
            } else {
                line.to_owned()
            };
            (title, "Text".into())
        }
        "number" => (format!("Step {step}"), "Badge".into()),
        "hide" => {
            let mode = style.get("mode").and_then(Value::as_str).unwrap_or("blur");
            let strength = num(&style, "strength").unwrap_or(0.0).round();
            match mode {
                "redact" => ("Redact".into(), "Solid box".into()),
                "pixelate" => ("Pixelate".into(), format!("Strength {strength:.0}")),
                _ => ("Blur".into(), format!("Strength {strength:.0}")),
            }
        }
        _ => (name, px(num(&style, "width"))),
    }
}

/// Where a drag over the list would drop, as `snap.annot.reorder` wants it: the index among
/// the annotations that stay put (0 is the bottom). `rows` are the row rects top first,
/// `moving` marks the dragged rows, `y` is the pointer.
pub fn drop_index(rows: &[Rect], moving: &[bool], y: f32) -> usize {
    let others = rows
        .iter()
        .zip(moving)
        .filter(|(_, m)| !**m)
        .map(|(r, _)| r)
        .collect::<Vec<_>>();
    let above = others.iter().filter(|r| r.center().y < y).count();
    others.len() - above
}

/// The drag in progress: the ids being moved (bottom first, as reorder keeps their order).
#[derive(Debug, Clone, PartialEq)]
struct Drag {
    ids: Vec<Value>,
}

/// Draws the Layers tab.
pub fn show(ui: &mut Ui, cx: &mut Cx) {
    let t = cx.tokens;
    let g = t.spacing.grid;
    let region = ui.interact(
        ui.max_rect(),
        ui.scope_id().with("shade-layers-tab"),
        Sense::hover(),
    );
    region.widget_info(|| WidgetInfo::labeled(Role::Group, true, "Layers tab"));

    let state = cx.query("snap.inspect", json!({})).unwrap_or_default();
    let list = layers(&state);
    let selection: Vec<Value> = state
        .get("selection")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    ui.label(
        RichText::new(
            "Top of the list draws on top. Drag to reorder. Ctrl-click to select several.",
        )
        .size(t.type_scale.caption)
        .color(t.colors.fg_dim),
    );
    ui.add_space(2.0 * g);

    let drag_id = ui.scope_id().with("shade-layers-drag");
    let mut drag: Option<Drag> = ui.data(|d| d.get_temp(drag_id));
    let mut rects = Vec::with_capacity(list.len());
    let mut responses = Vec::with_capacity(list.len());
    ui.spacing_mut().item_spacing.y = g;
    for layer in &list {
        let selected = selection.contains(&layer.id);
        let moving = drag.as_ref().is_some_and(|d| d.ids.contains(&layer.id));
        let response = row(ui, &t, layer, selected, moving);
        rects.push(response.rect);
        responses.push(response);
    }
    if list.is_empty() {
        ui.label(
            RichText::new("No annotations yet. Draw on the image with a tool from the rail.")
                .size(t.type_scale.caption)
                .color(t.colors.fg_dim),
        );
    }
    let size = match (
        state.get("width").and_then(Value::as_u64),
        state.get("height").and_then(Value::as_u64),
    ) {
        (Some(w), Some(h)) => format!("{w} × {h}"),
        _ => String::new(),
    };
    screenshot_row(ui, &t, &size);

    // Clicks select; a drag moves the row (or the selection it belongs to).
    let ctrl = ui.input(|i| i.modifiers.command);
    let mut select: Option<Vec<Value>> = None;
    let mut reorder: Option<(Vec<Value>, usize)> = None;
    for (layer, response) in list.iter().zip(&responses) {
        if response.clicked() {
            let mut ids = if ctrl { selection.clone() } else { Vec::new() };
            if let Some(at) = ids.iter().position(|id| *id == layer.id) {
                ids.remove(at);
            } else {
                ids.push(layer.id.clone());
            }
            select = Some(ids);
        }
        if response.drag_started() {
            let ids: Vec<Value> = if selection.contains(&layer.id) {
                // The selection, bottom first.
                list.iter()
                    .rev()
                    .filter(|l| selection.contains(&l.id))
                    .map(|l| l.id.clone())
                    .collect()
            } else {
                vec![layer.id.clone()]
            };
            drag = Some(Drag { ids });
        }
        if response.drag_stopped()
            && let Some(d) = drag.take()
            && let Some(pos) = response.interact_pointer_pos()
        {
            let moving: Vec<bool> = list.iter().map(|l| d.ids.contains(&l.id)).collect();
            reorder = Some((d.ids, drop_index(&rects, &moving, pos.y)));
        }
    }
    if let Some(d) = &drag
        && let Some(pos) = ui.ctx().pointer_latest_pos()
    {
        insertion_mark(ui, &t, &list, &rects, d, pos.y);
    }
    match &drag {
        Some(d) => ui.data_mut(|m| {
            m.insert_temp(drag_id, d.clone());
        }),
        None => ui.data_mut(|m| {
            m.remove::<Drag>(drag_id);
        }),
    }

    ui.add_space(2.0 * g);
    ui.separator();
    ui.add_space(2.0 * g);
    let has_selection = !selection.is_empty();
    let mut action = None;
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 40.0 - 2.0 * g) / 2.0;
        ui.add_enabled_ui(has_selection, |ui| {
            if ui
                .add(Button::new(&t, "Bring forward").raised().min_width(w))
                .clicked()
            {
                action = Some("forward");
            }
            if ui
                .add(Button::new(&t, "Send back").raised().min_width(w))
                .clicked()
            {
                action = Some("backward");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if trash_button(ui, &t).clicked() {
                    action = Some("delete");
                }
            });
        });
    });

    if let Some(ids) = select {
        let _ = cx.run("snap.annot.select", json!({ "ids": ids }));
    }
    if let Some((ids, to)) = reorder {
        let _ = cx.run("snap.annot.reorder", json!({ "ids": ids, "to": to }));
    }
    match action {
        Some("delete") => {
            let _ = cx.run("snap.annot.delete", json!({ "ids": selection }));
        }
        Some(to) => {
            let _ = cx.run("snap.annot.reorder", json!({ "ids": selection, "to": to }));
        }
        None => {}
    }
}

/// A layer row: grip, icon tile, title and summary, visibility mark.
fn row(ui: &mut Ui, t: &Tokens, layer: &Layer, selected: bool, moving: bool) -> Response {
    let c = &t.colors;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::hover());
    let id = ui.scope_id().with(("shade-layer", layer.id.to_string()));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let label = layer.label();
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &label));
    let radius = CornerRadius::same(t.radii.button);
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, radius, c.accent_bg.gamma_multiply(0.3));
    } else if response.hovered() {
        painter.rect_filled(rect, radius, c.fg.gamma_multiply(0.07));
    }
    if moving {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, c.accent_fg),
            StrokeKind::Inside,
        );
    }
    grip(ui, t, Pos2::new(rect.min.x + 14.0, rect.center().y));
    let tile = Rect::from_center_size(
        Pos2::new(rect.min.x + 44.0, rect.center().y),
        Vec2::splat(32.0),
    );
    tile_icon(ui, t, tile, layer.glyph);
    let text_x = tile.max.x + 12.0;
    let painter = ui.painter();
    // One line, cut with an ellipsis before the visibility mark.
    let mut job = LayoutJob::simple_singleline(
        layer.title.clone(),
        FontId::proportional(t.type_scale.body),
        c.fg,
    );
    job.wrap = TextWrapping::truncate_at_width((rect.max.x - 40.0 - text_x).max(0.0));
    let title = painter.layout_job(job);
    let at = Pos2::new(text_x, rect.center().y - 1.0 - title.size().y);
    painter.galley(at, title, c.fg);
    painter.text(
        Pos2::new(text_x, rect.center().y + 1.0),
        Align2::LEFT_TOP,
        &layer.subtitle,
        FontId::proportional(t.type_scale.caption),
        c.fg_dim,
    );
    eye(ui, t, Pos2::new(rect.max.x - 22.0, rect.center().y));
    response
}

/// The fixed bottom row: the screenshot itself, locked.
fn screenshot_row(ui: &mut Ui, t: &Tokens, size: &str) {
    let c = &t.colors;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::hover());
    let label = format!("Screenshot, {size}");
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &label));
    grip(ui, t, Pos2::new(rect.min.x + 14.0, rect.center().y));
    let tile = Rect::from_center_size(
        Pos2::new(rect.min.x + 44.0, rect.center().y),
        Vec2::splat(32.0),
    );
    tile_icon(ui, t, tile, "");
    // A small picture: a frame with a mountain.
    let painter = ui.painter();
    let pic = tile.shrink(9.0);
    let stroke = Stroke::new(1.5, c.fg);
    painter.rect_stroke(pic, CornerRadius::same(2), stroke, StrokeKind::Middle);
    painter.add(Shape::line(
        vec![
            Pos2::new(pic.min.x + 1.0, pic.max.y - 2.0),
            Pos2::new(pic.center().x - 1.0, pic.center().y + 1.0),
            Pos2::new(pic.max.x - 1.0, pic.max.y - 2.0),
        ],
        stroke,
    ));
    let text_x = tile.max.x + 12.0;
    painter.text(
        Pos2::new(text_x, rect.center().y - 1.0),
        Align2::LEFT_BOTTOM,
        "Screenshot",
        FontId::proportional(t.type_scale.body),
        c.fg,
    );
    painter.text(
        Pos2::new(text_x, rect.center().y + 1.0),
        Align2::LEFT_TOP,
        size,
        FontId::proportional(t.type_scale.caption),
        c.fg_dim,
    );
    // The lock.
    let at = Pos2::new(rect.max.x - 22.0, rect.center().y);
    let body = Rect::from_center_size(at + Vec2::new(0.0, 2.0), Vec2::new(10.0, 7.0));
    painter.rect_stroke(
        body,
        CornerRadius::same(1),
        Stroke::new(1.3, c.fg_dim),
        StrokeKind::Middle,
    );
    painter.add(Shape::line(
        vec![
            Pos2::new(body.min.x + 2.0, body.min.y),
            Pos2::new(body.min.x + 2.0, body.min.y - 2.5),
            Pos2::new(at.x, body.min.y - 4.5),
            Pos2::new(body.max.x - 2.0, body.min.y - 2.5),
            Pos2::new(body.max.x - 2.0, body.min.y),
        ],
        Stroke::new(1.3, c.fg_dim),
    ));
}

/// The six-dot drag grip.
fn grip(ui: &Ui, t: &Tokens, at: Pos2) {
    let color = t.colors.fg_dim.gamma_multiply(0.6);
    for dx in [-2.5, 2.5] {
        for dy in [-5.0, 0.0, 5.0] {
            ui.painter()
                .circle_filled(at + Vec2::new(dx, dy), 1.2, color);
        }
    }
}

/// The rounded icon tile with a glyph.
fn tile_icon(ui: &Ui, t: &Tokens, tile: Rect, glyph: &str) {
    let painter = ui.painter();
    painter.rect_filled(tile, CornerRadius::same(t.radii.button), t.colors.card_bg);
    if !glyph.is_empty() {
        painter.text(
            tile.center(),
            Align2::CENTER_CENTER,
            glyph,
            FontId::proportional(t.type_scale.body),
            t.colors.fg,
        );
    }
}

/// The visibility mark: an eye. Every annotation is drawn; there is no hide toggle yet.
fn eye(ui: &Ui, t: &Tokens, at: Pos2) {
    let color = t.colors.fg_dim;
    let stroke = Stroke::new(1.3, color);
    let painter = ui.painter();
    let (w, h) = (7.0, 4.5);
    let top: Vec<Pos2> = (0..=12)
        .map(|i| {
            let x = -w + 2.0 * w * i as f32 / 12.0;
            Pos2::new(at.x + x, at.y - h * (1.0 - (x / w).powi(2)))
        })
        .collect();
    let bottom: Vec<Pos2> = top
        .iter()
        .map(|p| Pos2::new(p.x, 2.0 * at.y - p.y))
        .collect();
    painter.add(Shape::line(top, stroke));
    painter.add(Shape::line(bottom, stroke));
    painter.circle_filled(at, 2.0, color);
}

/// The delete button: a raised square with a trash can, named "Delete".
fn trash_button(ui: &mut Ui, t: &Tokens) -> Response {
    let c = &t.colors;
    let size = Vec2::splat(t.spacing.control);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, "Delete"));
    let response = response.on_hover_text("Delete  Del");
    let radius = CornerRadius::same(t.radii.button);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, c.card_bg_raised);
    if response.hovered() && enabled {
        painter.rect_filled(rect, radius, c.fg.gamma_multiply(0.07));
    }
    let fg = if enabled {
        c.fg
    } else {
        c.fg.gamma_multiply(0.5)
    };
    let stroke = Stroke::new(1.4, fg);
    let mid = rect.center();
    let can = Rect::from_center_size(mid + Vec2::new(0.0, 1.5), Vec2::new(8.0, 9.0));
    painter.rect_stroke(can, CornerRadius::same(1), stroke, StrokeKind::Middle);
    painter.line_segment(
        [
            Pos2::new(mid.x - 6.0, can.min.y - 2.0),
            Pos2::new(mid.x + 6.0, can.min.y - 2.0),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(mid.x - 2.0, can.min.y - 4.0),
            Pos2::new(mid.x + 2.0, can.min.y - 4.0),
        ],
        stroke,
    );
    response
}

/// A mark between rows where a drag would drop.
fn insertion_mark(ui: &Ui, t: &Tokens, list: &[Layer], rects: &[Rect], drag: &Drag, y: f32) {
    let others: Vec<Rect> = list
        .iter()
        .zip(rects)
        .filter(|(l, _)| !drag.ids.contains(&l.id))
        .map(|(_, r)| *r)
        .collect();
    let Some(first) = rects.first() else {
        return;
    };
    let line_y = match others.iter().find(|r| r.center().y >= y) {
        Some(r) => r.min.y - ui.spacing().item_spacing.y / 2.0,
        None => others.last().map_or(first.min.y, |r| r.max.y + 2.0),
    };
    ui.painter().hline(
        first.x_range(),
        line_y,
        Stroke::new(2.0, t.colors.accent_fg),
    );
}
