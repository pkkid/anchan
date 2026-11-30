//! The Frame tab: background (none, solid, gradient or image, with the gradient's type, stops,
//! angle and presets), padding, corner radius, shadow, border, aspect ratio and auto balance,
//! under the Looks (docs/product.md §2 Frame).
//!
//! It reads the frame from `snap.inspect` and changes it only through the `snap.frame.*`
//! commands. Every slider, stop and angle drag sends one `coalesce` key per drag, so the stage
//! previews it live and the whole drag is one undo step. Custom colors are parsed by the engine
//! (`pick.parse`), and an image background goes through `app.choose_file`.

use egui::epaint::{Mesh, Vertex};
use egui::{
    Align, Color32, CornerRadius, FontId, Id, Key, Layout, Pos2, Rect, RichText, Role, Sense,
    Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo,
};
use serde_json::{Value, json};
use shade_core::Color;
use shade_ui_kit::Tokens;
use shade_ui_kit::widgets::menu::Dropdown;
use shade_ui_kit::widgets::segmented;
use shade_ui_kit::widgets::swatch::{Swatch, SwatchShape};
use shade_ui_kit::widgets::{Button, Card, Entry, Icon, Row, Segmented, on_fill};

use crate::dispatch::{Cx, Run, Ticket};

use super::style::PRESETS;

/// The background kinds, as the segmented control shows them.
const KINDS: [(&str, &str); 4] = [
    ("None", "none"),
    ("Solid", "solid"),
    ("Gradient", "gradient"),
    ("Image", "image"),
];

/// The gradient types.
const TYPES: [(&str, &str); 3] = [
    ("Linear", "linear"),
    ("Radial", "radial"),
    ("Conic", "conic"),
];

/// The aspect ratios of the dropdown, with their labels.
pub const ASPECTS: [(&str, &str); 8] = [
    ("Auto", "auto"),
    ("1:1", "1:1"),
    ("4:3", "4:3"),
    ("3:2", "3:2"),
    ("16:10", "16:10"),
    ("16:9", "16:9"),
    ("21:9", "21:9"),
    ("9:16", "9:16"),
];

/// A gradient preset: a name and its stops as `(offset, rgb)`. Content, not chrome.
pub struct Preset {
    /// The name, for assistive technology.
    pub name: &'static str,
    /// Linear at this angle.
    pub angle: f64,
    /// The stops.
    pub stops: &'static [(f64, [u8; 3])],
}

/// The gradient presets, as in the mockup.
pub const GRADIENTS: [Preset; 4] = [
    Preset {
        name: "Sunset",
        angle: 135.0,
        stops: &[
            (0.0, [255, 122, 89]),
            (0.5, [198, 79, 224]),
            (1.0, [84, 104, 255]),
        ],
    },
    Preset {
        name: "Lagoon",
        angle: 135.0,
        stops: &[(0.0, [38, 162, 105]), (1.0, [28, 113, 216])],
    },
    Preset {
        name: "Amber",
        angle: 135.0,
        stops: &[(0.0, [246, 211, 45]), (1.0, [255, 120, 0])],
    },
    Preset {
        name: "Violet",
        angle: 135.0,
        stops: &[(0.0, [192, 97, 203]), (1.0, [97, 53, 131])],
    },
];

impl Preset {
    /// The preset as `snap.frame.background.set` gradient params.
    pub fn gradient(&self) -> Value {
        let stops: Vec<Value> = self
            .stops
            .iter()
            .map(|(offset, rgb)| {
                json!({ "offset": offset, "color": Color::from_rgba8(rgb[0], rgb[1], rgb[2], 255) })
            })
            .collect();
        json!({ "type": "linear", "angle": self.angle, "stops": stops })
    }
}

/// The open document's frame, from `snap.inspect`.
pub fn read(cx: &mut Cx) -> Option<Value> {
    let state = cx.query("snap.inspect", json!({})).ok()?;
    state.get("frame").filter(|f| f.is_object()).cloned()
}

/// A color in a frame value, for drawing.
pub fn color32(value: Option<&Value>) -> Option<Color32> {
    let color: Color = serde_json::from_value(value?.clone()).ok()?;
    let [r, g, b, a] = color.to_rgba8();
    Some(Color32::from_rgba_unmultiplied(r, g, b, a))
}

/// A gradient's stops for drawing: `(offset, color)`.
pub fn stops32(gradient: Option<&Value>) -> Vec<(f32, Color32)> {
    gradient
        .and_then(|g| g.get("stops"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let offset = s.get("offset").and_then(Value::as_f64)? as f32;
            Some((offset, color32(s.get("color"))?))
        })
        .collect()
}

/// Fills `rect` with `stops` from left to right (a gradient strip, any type).
pub fn paint_strip(ui: &Ui, rect: Rect, stops: &[(f32, Color32)]) {
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
        return;
    };
    let mut points = Vec::with_capacity(stops.len() + 2);
    if first.0 > 0.0 {
        points.push((0.0, first.1));
    }
    points.extend_from_slice(stops);
    if last.0 < 1.0 {
        points.push((1.0, last.1));
    }
    let mut mesh = Mesh::default();
    for (i, (offset, color)) in points.iter().enumerate() {
        let x = rect.min.x + offset.clamp(0.0, 1.0) * rect.width();
        let base = mesh.vertices.len() as u32;
        for y in [rect.min.y, rect.max.y] {
            mesh.vertices.push(Vertex {
                pos: Pos2::new(x, y),
                uv: egui::epaint::WHITE_UV,
                color: *color,
            });
        }
        if i > 0 {
            mesh.add_triangle(base - 2, base - 1, base);
            mesh.add_triangle(base - 1, base, base + 1);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
}

/// Draws the frame settings of the Frame tab.
pub fn show(ui: &mut Ui, cx: &mut Cx) {
    let t = cx.tokens;
    let region = ui.interact(
        ui.max_rect(),
        ui.scope_id().with("shade-frame-tab"),
        Sense::hover(),
    );
    region.widget_info(|| WidgetInfo::labeled(Role::Group, true, "Frame tab"));
    poll_image(ui, cx);
    let Some(frame) = read(cx) else {
        ui.label(
            RichText::new("Open a screenshot to frame it.")
                .size(t.type_scale.caption)
                .color(t.colors.fg_dim),
        );
        return;
    };
    background(ui, cx, &frame);
    sliders(ui, cx, &frame);
    aspect_and_balance(ui, cx, &frame);
}

/// A small caps section label.
pub fn caption(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .size(t.type_scale.caption)
            .color(t.colors.fg_dim),
    );
}

/// A section label with a value at the end (`PADDING ... 6%`).
fn caption_value(ui: &mut Ui, t: &Tokens, text: &str, value: &str) {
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

/// A fresh coalesce key for one drag of `what`.
fn drag_key(ui: &Ui, what: &str) -> String {
    let counter = Id::unique("shade-frame-drag-counter");
    let n = ui.data_mut(|d| {
        let n = d.get_temp::<u64>(counter).unwrap_or(0) + 1;
        d.insert_temp(counter, n);
        n
    });
    format!("frame.{what}.{n}")
}

/// Sends a `snap.frame.*` command, with `coalesce` while a drag runs.
fn set(cx: &mut Cx, id: &str, mut params: Value, coalesce: Option<&str>) {
    if let Some(key) = coalesce {
        params["coalesce"] = json!(key);
    }
    let _ = cx.run(id, params);
}

// ----- Background -----

/// The background kind, its card and, for a gradient, the stop's color.
fn background(ui: &mut Ui, cx: &mut Cx, frame: &Value) {
    let t = cx.tokens;
    let bg = frame.get("background").cloned().unwrap_or(Value::Null);
    let kind = bg.get("kind").and_then(Value::as_str).unwrap_or("none");
    caption(ui, &t, "Background");
    let before = KINDS.iter().position(|(_, k)| *k == kind).unwrap_or(0);
    let index = kind_picker(ui, &t, before);
    if index != before {
        match KINDS.get(index).map(|(_, k)| *k) {
            Some("none") => set(
                cx,
                "snap.frame.background.set",
                json!({ "kind": "none" }),
                None,
            ),
            Some("solid") => set(
                cx,
                "snap.frame.background.set",
                json!({ "kind": "solid", "color": Color::WHITE }),
                None,
            ),
            Some("gradient") => set(
                cx,
                "snap.frame.background.set",
                json!({ "kind": "gradient", "gradient": GRADIENTS[0].gradient() }),
                None,
            ),
            Some("image") => choose_image(ui, cx),
            _ => {}
        }
    }
    ui.add_space(2.0 * t.spacing.grid);
    match kind {
        "solid" => {
            let current = color32(bg.get("color"));
            card(ui, &t, |ui| {
                if let Some(color) = color_row(ui, cx, "Background color", current) {
                    set(
                        cx,
                        "snap.frame.background.set",
                        json!({ "kind": "solid", "color": color }),
                        None,
                    );
                }
            });
        }
        "gradient" => {
            let gradient = bg.get("gradient").cloned().unwrap_or(Value::Null);
            card(ui, &t, |ui| gradient_card(ui, cx, &gradient));
        }
        "image" => {
            card(ui, &t, |ui| {
                ui.label(
                    RichText::new("The image covers the canvas behind the screenshot.")
                        .size(t.type_scale.caption)
                        .color(t.colors.fg_dim),
                );
                ui.add_space(t.spacing.grid);
                if ui.add(Button::new(&t, "Choose image…")).clicked() {
                    choose_image(ui, cx);
                }
            });
        }
        _ => {}
    }
    ui.add_space(2.0 * t.spacing.grid);
}

/// The background kinds as a segmented row of icons (four text labels do not fit the
/// inspector): none, solid, gradient and image, named for assistive technology. Returns the
/// index chosen.
fn kind_picker(ui: &mut Ui, t: &Tokens, selected: usize) -> usize {
    let m = segmented::metrics(t);
    let c = &t.colors;
    let (track, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), m.height), Sense::hover());
    let w = (track.width() - 2.0 * m.inset) / KINDS.len() as f32;
    let painter = ui.painter().clone();
    painter.rect_filled(
        track,
        CornerRadius::same(m.track_radius()),
        c.fg.gamma_multiply(0.08),
    );
    let radius = CornerRadius::same(m.radius);
    let mut chosen = selected;
    for (i, (label, kind)) in KINDS.iter().enumerate() {
        let rect = Rect::from_min_size(
            Pos2::new(track.min.x + m.inset + w * i as f32, track.min.y + m.inset),
            Vec2::new(w, m.height - 2.0 * m.inset),
        );
        let r = ui.interact(
            rect,
            ui.scope_id().with(("shade-frame-kind", i)),
            Sense::click(),
        );
        let on = i == selected;
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, *label));
        if r.clicked() {
            chosen = i;
        }
        if on {
            painter.add(t.shadows.small.as_shape(rect, radius));
            painter.rect_filled(rect, radius, c.popover_bg);
        } else if r.hovered() {
            painter.rect_filled(rect, radius, c.fg.gamma_multiply(0.08));
        }
        if r.has_focus() {
            painter.rect_stroke(
                rect.expand(1.0),
                radius,
                Stroke::new(2.0, c.accent_fg.gamma_multiply(0.5)),
                StrokeKind::Outside,
            );
        }
        kind_icon(&painter, rect.center(), kind, c.fg);
    }
    chosen
}

/// The 16 px icon of a background kind.
fn kind_icon(painter: &egui::Painter, center: Pos2, kind: &str, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let square = Rect::from_center_size(center, Vec2::splat(12.0));
    let r = CornerRadius::same(2);
    match kind {
        "none" => {
            painter.circle_stroke(center, 6.0, stroke);
            painter.line_segment(
                [center + Vec2::new(-4.2, 4.2), center + Vec2::new(4.2, -4.2)],
                stroke,
            );
        }
        "solid" => {
            painter.rect_filled(square.shrink(1.0), r, color);
        }
        "gradient" => {
            painter.rect_stroke(square, r, stroke, StrokeKind::Inside);
            // Fading bands, left to right.
            let inner = square.shrink(2.5);
            let band = inner.width() / 3.0;
            for (k, alpha) in [1.0, 0.55, 0.2].into_iter().enumerate() {
                let x = inner.min.x + band * k as f32;
                let rect =
                    Rect::from_min_max(Pos2::new(x, inner.min.y), Pos2::new(x + band, inner.max.y));
                painter.rect_filled(rect, 0.0, color.gamma_multiply(alpha));
            }
        }
        _ => {
            painter.rect_stroke(square, r, stroke, StrokeKind::Inside);
            painter.add(Shape::convex_polygon(
                vec![
                    Pos2::new(square.min.x + 2.0, square.max.y - 2.0),
                    Pos2::new(square.min.x + 5.5, square.center().y),
                    Pos2::new(square.min.x + 8.0, square.max.y - 4.0),
                    Pos2::new(square.max.x - 2.0, square.max.y - 2.0),
                ],
                color,
                Stroke::NONE,
            ));
            painter.circle_filled(
                Pos2::new(square.max.x - 3.5, square.min.y + 3.5),
                1.3,
                color,
            );
        }
    }
}

/// A rounded `card_bg` panel around `add`.
fn card(ui: &mut Ui, t: &Tokens, add: impl FnOnce(&mut Ui)) {
    let margin = 2.0 * t.spacing.grid;
    // Set before the frame adds its margins, so the card is exactly as wide as the tab.
    let width = (ui.available_width() - 2.0 * margin).max(0.0);
    egui::Frame::new()
        .fill(t.colors.card_bg)
        .corner_radius(CornerRadius::same(t.radii.card))
        .inner_margin(egui::Margin::same(margin as i8))
        .show(ui, |ui| {
            ui.set_width(width);
            add(ui);
        });
}

/// The id of the `app.choose_file` in flight for an image background.
fn image_ticket_id() -> Id {
    Id::unique("shade-frame-image-ticket")
}

/// Opens the file chooser for an image background.
fn choose_image(ui: &Ui, cx: &mut Cx) {
    let params = json!({
        "mode": "open",
        "title": "Choose background image",
        "filters": [{ "name": "Images", "patterns": ["*.png", "*.jpg", "*.jpeg", "*.webp"] }],
    });
    match cx.run("app.choose_file", params) {
        Run::Started(ticket) => {
            ui.data_mut(|d| d.insert_temp(image_ticket_id(), ticket));
        }
        Run::Done(v) => use_image(cx, &v),
        Run::Failed(_) => {}
    }
}

/// Collects the chosen background image.
fn poll_image(ui: &Ui, cx: &mut Cx) {
    let Some(ticket) = ui.data(|d| d.get_temp::<Ticket>(image_ticket_id())) else {
        return;
    };
    if let Some(result) = cx.finished(ticket) {
        ui.data_mut(|d| d.remove::<Ticket>(image_ticket_id()));
        if let Ok(v) = result {
            use_image(cx, &v);
        }
    }
}

/// Sets the background to the image file an `app.choose_file` result names.
fn use_image(cx: &mut Cx, chosen: &Value) {
    if let Some(path) = chosen.get("path").and_then(Value::as_str) {
        set(
            cx,
            "snap.frame.background.set",
            json!({ "kind": "image", "path": path }),
            None,
        );
    }
}

/// The gradient's id for its view state (the selected stop).
fn stop_id() -> Id {
    Id::unique("shade-frame-stop")
}

/// Sends a whole gradient.
fn send_gradient(cx: &mut Cx, gradient: &Value, coalesce: Option<&str>) {
    set(
        cx,
        "snap.frame.background.set",
        json!({ "kind": "gradient", "gradient": gradient }),
        coalesce,
    );
}

/// The gradient card: type, the stop bar, angle and presets, and the selected stop's color.
fn gradient_card(ui: &mut Ui, cx: &mut Cx, gradient: &Value) {
    let t = cx.tokens;
    let kind = gradient
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("linear");
    let labels: Vec<&str> = TYPES.iter().map(|(l, _)| *l).collect();
    let before = TYPES.iter().position(|(_, k)| *k == kind).unwrap_or(0);
    let mut index = before;
    let changed = ui
        .add(Segmented::new(&t, "shade-frame-type", &mut index, &labels).expand())
        .changed();
    if changed
        && index != before
        && let Some((_, k)) = TYPES.get(index)
    {
        let mut g = gradient.clone();
        g["type"] = json!(k);
        send_gradient(cx, &g, None);
    }
    ui.add_space(2.0 * t.spacing.grid);
    stop_bar(ui, cx, gradient);
    ui.add_space(2.0 * t.spacing.grid);
    ui.horizontal(|ui| {
        if kind != "radial" {
            angle_dial(ui, cx, gradient);
            angle_entry(ui, cx, gradient);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = t.spacing.grid;
            for preset in GRADIENTS.iter().rev() {
                if preset_button(ui, &t, preset).clicked() {
                    ui.data_mut(|d| d.insert_temp(stop_id(), 0usize));
                    send_gradient(cx, &preset.gradient(), None);
                }
            }
        });
    });
    ui.add_space(2.0 * t.spacing.grid);
    stop_color(ui, cx, gradient);
}

/// A round gradient preset button.
fn preset_button(ui: &mut Ui, t: &Tokens, preset: &Preset) -> egui::Response {
    let size = 28.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let name = format!("{} gradient", preset.name);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
    let stops: Vec<(f32, Color32)> = preset
        .stops
        .iter()
        .map(|(o, rgb)| (*o as f32, Color32::from_rgb(rgb[0], rgb[1], rgb[2])))
        .collect();
    // A disc: the strip clipped to a circle, drawn as a fan of thin slices.
    let center = rect.center();
    let r = size / 2.0;
    let mut mesh = Mesh::default();
    let n = 24;
    for i in 0..=n {
        let f = i as f32 / n as f32;
        let x = rect.min.x + f * size;
        let dy = (r * r - (x - center.x).powi(2)).max(0.0).sqrt();
        let color = sample(&stops, f);
        for y in [center.y - dy, center.y + dy] {
            mesh.vertices.push(Vertex {
                pos: Pos2::new(x, y),
                uv: egui::epaint::WHITE_UV,
                color,
            });
        }
        if i > 0 {
            let b = (2 * i) as u32;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    let painter = ui.painter();
    painter.add(Shape::mesh(mesh));
    if response.hovered() {
        painter.circle_stroke(center, r, Stroke::new(2.0, t.colors.fg.gamma_multiply(0.4)));
    }
    response
}

/// The stop color nearest below `f` (drawing only; the renderer blends the real gradient).
fn sample(stops: &[(f32, Color32)], f: f32) -> Color32 {
    let mut color = stops.first().map_or(Color32::TRANSPARENT, |s| s.1);
    for w in stops.windows(2) {
        let (a, b) = (w[0], w[1]);
        if f >= a.0 && f <= b.0 {
            let k = if b.0 > a.0 {
                (f - a.0) / (b.0 - a.0)
            } else {
                0.0
            };
            return a.1.lerp_to_gamma(b.1, k);
        }
        if f > b.0 {
            color = b.1;
        }
    }
    color
}

/// The stop bar: the gradient as a pill with a knob per stop. Dragging a knob moves its stop
/// (kept between its neighbours) as one undo step; clicking the bar adds a stop there.
fn stop_bar(ui: &mut Ui, cx: &mut Cx, gradient: &Value) {
    let t = cx.tokens;
    let stops = gradient
        .get("stops")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let shown = stops32(Some(gradient));
    let knob = 18.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), knob), Sense::hover());
    let x0 = rect.min.x + knob / 2.0;
    let x1 = rect.max.x - knob / 2.0;
    let offset_at = |x: f32| f64::from(((x - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0));
    let mut selected = ui.data(|d| d.get_temp::<usize>(stop_id())).unwrap_or(0);
    if selected >= stops.len() {
        selected = 0;
    }

    // The bar itself: a click adds a stop.
    let bar_id = ui.scope_id().with("shade-frame-stop-bar");
    let bar = ui.interact(rect, bar_id, Sense::click());
    bar.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Gradient stops"));
    let track = Rect::from_min_max(
        Pos2::new(x0, rect.center().y - 7.0),
        Pos2::new(x1, rect.center().y + 7.0),
    );
    if let (Some(first), Some(last)) = (shown.first(), shown.last()) {
        let painter = ui.painter();
        painter.circle_filled(Pos2::new(x0, track.center().y), 7.0, first.1);
        painter.circle_filled(Pos2::new(x1, track.center().y), 7.0, last.1);
    }
    paint_strip(ui, track, &shown);
    if bar.clicked()
        && stops.len() < 5
        && let Some(pos) = bar.interact_pointer_pos()
    {
        let offset = offset_at(pos.x);
        let at = stops
            .iter()
            .position(|s| s.get("offset").and_then(Value::as_f64).unwrap_or(0.0) > offset)
            .unwrap_or(stops.len());
        let neighbour = stops.get(at.saturating_sub(1)).or(stops.get(at));
        let color = neighbour
            .and_then(|s| s.get("color"))
            .cloned()
            .unwrap_or(json!(Color::WHITE));
        let mut next = stops.clone();
        next.insert(at, json!({ "offset": offset, "color": color }));
        let mut g = gradient.clone();
        g["stops"] = json!(next);
        selected = at;
        send_gradient(cx, &g, None);
    }

    // The knobs.
    let drag_id = ui.scope_id().with("shade-frame-stop-drag");
    let mut drag: Option<(usize, String)> = ui.data(|d| d.get_temp(drag_id));
    for (i, stop) in stops.iter().enumerate() {
        let offset = stop.get("offset").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let center = Pos2::new(x0 + offset * (x1 - x0), rect.center().y);
        let knob_rect = Rect::from_center_size(center, Vec2::splat(knob));
        let response = ui.interact(knob_rect, bar_id.with(i), Sense::click_and_drag());
        let name = format!("Stop {}", i + 1);
        let is_selected = i == selected;
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_selected, &name));
        if response.clicked() || response.drag_started() {
            selected = i;
        }
        if response.drag_started() {
            drag = Some((i, drag_key(ui, "stop")));
        }
        if response.dragged()
            && let (Some(pos), Some((di, key))) = (response.interact_pointer_pos(), drag.as_ref())
            && *di == i
        {
            let lo = i
                .checked_sub(1)
                .and_then(|j| stops.get(j))
                .and_then(|s| s.get("offset").and_then(Value::as_f64))
                .unwrap_or(0.0);
            let hi = stops
                .get(i + 1)
                .and_then(|s| s.get("offset").and_then(Value::as_f64))
                .unwrap_or(1.0);
            let v = (offset_at(pos.x) * 100.0).round() / 100.0;
            let v = v.clamp(lo, hi);
            if (v - f64::from(offset)).abs() > f64::EPSILON {
                let mut g = gradient.clone();
                g["stops"][i]["offset"] = json!(v);
                let key = key.clone();
                send_gradient(cx, &g, Some(&key));
            }
        }
        if response.drag_stopped() {
            drag = None;
        }
        let color = shown.get(i).map_or(Color32::TRANSPARENT, |s| s.1);
        let painter = ui.painter();
        painter.add(t.shadows.small.as_shape(
            knob_rect.shrink(1.0),
            CornerRadius::same((knob / 2.0) as u8),
        ));
        painter.circle_filled(center, knob / 2.0, on_fill(&t));
        painter.circle_filled(center, knob / 2.0 - 3.0, color);
        if is_selected {
            painter.circle_stroke(
                center,
                knob / 2.0 + 1.0,
                Stroke::new(2.0, t.colors.accent_bg),
            );
        }
    }
    match drag {
        Some(d) => ui.data_mut(|m| {
            m.insert_temp(drag_id, d);
        }),
        None => ui.data_mut(|m| {
            m.remove::<(usize, String)>(drag_id);
        }),
    }
    ui.data_mut(|d| d.insert_temp(stop_id(), selected));
}

/// The angle dial: a knob whose line points the gradient's way (CSS: 0 is up, clockwise).
/// Dragging it turns the gradient as one undo step.
fn angle_dial(ui: &mut Ui, cx: &mut Cx, gradient: &Value) {
    let t = cx.tokens;
    let angle = gradient.get("angle").and_then(Value::as_f64).unwrap_or(0.0);
    let size = 40.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click_and_drag());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Slider, true, "Angle");
        info.value = Some(angle);
        info
    });
    let key_id = response.id.with("coalesce");
    if response.drag_started() {
        let key = drag_key(ui, "angle");
        ui.data_mut(|d| d.insert_temp(key_id, key));
    }
    if (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let d = pos - rect.center();
        if d.length() > 2.0 {
            let deg = f64::from(d.x.atan2(-d.y).to_degrees())
                .rem_euclid(360.0)
                .round();
            if (deg - angle).abs() > f64::EPSILON {
                let key: Option<String> = ui.data(|m| m.get_temp(key_id));
                let mut g = gradient.clone();
                g["angle"] = json!(deg);
                send_gradient(cx, &g, key.as_deref().filter(|_| response.dragged()));
            }
        }
    }
    if response.drag_stopped() {
        ui.data_mut(|d| d.remove::<String>(key_id));
    }
    let painter = ui.painter();
    let center = rect.center();
    let r = size / 2.0 - 1.0;
    painter.circle_stroke(center, r, Stroke::new(1.5, t.colors.fg.gamma_multiply(0.4)));
    let a = (angle as f32).to_radians();
    let dir = Vec2::new(a.sin(), -a.cos());
    painter.line_segment(
        [center, center + dir * (r - 5.0)],
        Stroke::new(2.0, t.colors.fg),
    );
    painter.circle_filled(center, 2.0, t.colors.fg);
}

/// The angle as text: Enter applies it, Esc drops the draft.
fn angle_entry(ui: &mut Ui, cx: &mut Cx, gradient: &Value) {
    let t = cx.tokens;
    let angle = gradient.get("angle").and_then(Value::as_f64).unwrap_or(0.0);
    let id = ui.scope_id().with("shade-frame-angle");
    let mut text = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| format!("{angle:.0}°"));
    let response = ui.add(Entry::new(&t, &mut text, "Angle degrees").width(64.0));
    if response.lost_focus() {
        if ui.input(|i| i.key_pressed(Key::Enter))
            && let Ok(v) = text.trim().trim_end_matches('°').trim().parse::<f64>()
            && v.is_finite()
        {
            let mut g = gradient.clone();
            g["angle"] = json!(v.rem_euclid(360.0));
            send_gradient(cx, &g, None);
        }
        ui.data_mut(|d| d.remove::<String>(id));
    } else if response.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    }
}

/// The selected stop's color row and "Remove stop".
fn stop_color(ui: &mut Ui, cx: &mut Cx, gradient: &Value) {
    let t = cx.tokens;
    let stops = gradient
        .get("stops")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let selected = ui
        .data(|d| d.get_temp::<usize>(stop_id()))
        .unwrap_or(0)
        .min(stops.len().saturating_sub(1));
    let current = color32(stops.get(selected).and_then(|s| s.get("color")));
    let label = format!("Stop {} color", selected + 1);
    let chosen = color_row(ui, cx, &label, current);
    if let Some(color) = chosen
        && stops.get(selected).is_some()
    {
        let mut g = gradient.clone();
        g["stops"][selected]["color"] = json!(color);
        send_gradient(cx, &g, None);
    }
    if stops.len() > 2 && ui.add(Button::new(&t, "Remove stop")).clicked() {
        let mut next = stops;
        next.remove(selected);
        let mut g = gradient.clone();
        g["stops"] = json!(next);
        ui.data_mut(|d| d.insert_temp(stop_id(), selected.saturating_sub(1)));
        send_gradient(cx, &g, None);
    }
}

/// A labelled row of preset swatches and "+" (a custom color, parsed by `pick.parse`).
/// Returns the color chosen this frame.
fn color_row(ui: &mut Ui, cx: &mut Cx, label: &str, current: Option<Color32>) -> Option<Color> {
    let t = cx.tokens;
    caption(ui, &t, label);
    let custom_id = ui.scope_id().with(("shade-frame-custom", label));
    let mut chosen = None;
    let mut open = ui.data(|d| d.get_temp::<bool>(custom_id)).unwrap_or(false);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (name, rgb) in PRESETS {
            let color = Color::from_rgba8(rgb[0], rgb[1], rgb[2], 255);
            let selected = current.is_some_and(|c| c.to_array()[..3] == rgb);
            let swatch_name = format!("{label} {name}");
            let out = Swatch::new(&t, color)
                .name(Some(&swatch_name))
                .size(24.0)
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
            .add(Button::icon(
                &t,
                Icon::Plus,
                format!("Custom {}", label.to_lowercase()),
            ))
            .clicked()
        {
            open = !open;
        }
    });
    if open {
        let text_id = custom_id.with("text");
        let mut text = ui
            .data(|d| d.get_temp::<String>(text_id))
            .unwrap_or_default();
        let response = ui.add(
            Entry::new(&t, &mut text, format!("{} hex", label.to_lowercase()))
                .hint("#3584e4")
                .monospace(),
        );
        let entered = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if entered && !text.trim().is_empty() {
            match parse_color(cx, text.trim()) {
                Some(color) => {
                    chosen = Some(color);
                    open = false;
                    text.clear();
                }
                None => cx.toast(format!("“{}” is not a color", text.trim())),
            }
        }
        ui.data_mut(|d| d.insert_temp(text_id, text));
    }
    ui.data_mut(|d| d.insert_temp(custom_id, open));
    ui.add_space(t.spacing.grid);
    chosen
}

/// A color the engine parses from `text` (`pick.parse`: hex, rgb() and the rest).
fn parse_color(cx: &mut Cx, text: &str) -> Option<Color> {
    let v = cx.query("pick.parse", json!({ "text": text })).ok()?;
    let f = |k: &str| v.get(k).and_then(Value::as_f64);
    Color::new(f("r")?, f("g")?, f("b")?, f("a")?).ok()
}

// ----- Sliders -----

/// One numeric frame setting on a slider.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Spec {
    /// The label and accessible name.
    name: &'static str,
    /// The command it sends.
    command: &'static str,
    /// The param it sets.
    param: &'static str,
    /// The slider's range.
    min: f64,
    max: f64,
}

const PADDING: Spec = Spec {
    name: "Padding",
    command: "snap.frame.padding.set",
    param: "percent",
    min: 0.0,
    max: 50.0,
};
const RADIUS: Spec = Spec {
    name: "Corner radius",
    command: "snap.frame.radius.set",
    param: "px",
    min: 0.0,
    max: 48.0,
};
const SHADOW: Spec = Spec {
    name: "Shadow",
    command: "snap.frame.shadow.set",
    param: "size",
    min: 0.0,
    max: 48.0,
};
const BORDER: Spec = Spec {
    name: "Border",
    command: "snap.frame.border.set",
    param: "width",
    min: 0.0,
    max: 16.0,
};

/// The shadow's value text: `Off`, or its look and size (`Soft · 24`).
pub fn shadow_text(size: f64, opacity: f64) -> String {
    if size <= 0.0 {
        return "Off".into();
    }
    let look = if opacity < 0.25 {
        "Faint"
    } else if opacity < 0.5 {
        "Soft"
    } else {
        "Strong"
    };
    format!("{look} · {size:.0}")
}

/// Padding, corner radius, shadow and border (with its color).
fn sliders(ui: &mut Ui, cx: &mut Cx, frame: &Value) {
    let t = cx.tokens;
    let num = |v: Option<&Value>| v.and_then(Value::as_f64).unwrap_or(0.0);
    let padding = num(frame.get("padding"));
    let radius = num(frame.get("radius"));
    let shadow = num(frame.pointer("/shadow/size"));
    let opacity = frame
        .pointer("/shadow/opacity")
        .and_then(Value::as_f64)
        .unwrap_or(0.35);
    let border = num(frame.pointer("/border/width"));

    slider(ui, cx, PADDING, padding, |v| format!("{v:.0}%"), None);
    slider(ui, cx, RADIUS, radius, |v| format!("{v:.0} px"), None);
    slider(ui, cx, SHADOW, shadow, |v| shadow_text(v, opacity), None);
    let border_color = color32(frame.pointer("/border/color"));
    let open_id = ui.scope_id().with("shade-frame-border-color");
    let mut open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    slider(
        ui,
        cx,
        BORDER,
        border,
        |v| format!("{v:.0} px"),
        Some((&mut open, border_color.unwrap_or(Color32::WHITE))),
    );
    if open && let Some(color) = color_row(ui, cx, "Border color", border_color) {
        // A border with no width shows nothing, so picking a color gives it one.
        let width = if border > 0.0 { border } else { 2.0 };
        set(
            cx,
            BORDER.command,
            json!({ "width": width, "color": color }),
            None,
        );
    }
    ui.data_mut(|d| d.insert_temp(open_id, open));
    ui.add_space(t.spacing.grid);
}

/// A labelled value slider (docs/ux-guidelines.md §5). A drag sends one coalesce key (one
/// undo step) and previews live; a click or an arrow key is a single step. `swatch` adds a
/// color button after the track that toggles `open`.
fn slider(
    ui: &mut Ui,
    cx: &mut Cx,
    spec: Spec,
    current: f64,
    text: impl Fn(f64) -> String,
    swatch: Option<(&mut bool, Color32)>,
) {
    let t = cx.tokens;
    let c = &t.colors;
    let id = ui.scope_id().with(("shade-frame-slider", spec.name));
    let drag: Option<(f64, String)> = ui.data(|d| d.get_temp(id));
    let shown = drag.as_ref().map_or(current, |d| d.0);
    caption_value(ui, &t, spec.name, &text(shown));

    let knob = 20.0;
    let swatch_w = if swatch.is_some() { 36.0 } else { 0.0 };
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), knob), Sense::hover());
    let rect = Rect::from_min_max(row.min, Pos2::new(row.max.x - swatch_w, row.max.y));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let span = (spec.max - spec.min).max(f64::EPSILON);
    let x0 = rect.min.x + knob / 2.0;
    let x1 = rect.max.x - knob / 2.0;
    let value_at = |x: f32| {
        let f = f64::from(((x - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0));
        (spec.min + f * span).round()
    };
    let name = spec.name;
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Slider, true, name);
        info.value = Some(shown);
        info
    });

    let mut send: Option<(f64, Option<String>)> = None;
    let mut next = drag.clone();
    if response.drag_started() {
        next = Some((shown, drag_key(ui, spec.param)));
    }
    if response.dragged()
        && let (Some(pos), Some(d)) = (response.interact_pointer_pos(), next.as_mut())
    {
        let v = value_at(pos.x);
        if (v - d.0).abs() > f64::EPSILON {
            d.0 = v;
            send = Some((v, Some(d.1.clone())));
        }
    }
    if response.drag_stopped() {
        next = None;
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
            send = Some(((current + step).clamp(spec.min, spec.max), None));
        }
    }
    match &next {
        Some(d) => ui.data_mut(|m| {
            m.insert_temp(id, d.clone());
        }),
        None => ui.data_mut(|m| {
            m.remove::<(f64, String)>(id);
        }),
    }
    if let Some((v, coalesce)) = send {
        set(
            cx,
            spec.command,
            json!({ (spec.param): v }),
            coalesce.as_deref(),
        );
    }

    // Paint: track, accent fill up to the knob, knob with a soft shadow and a ring.
    let f = ((shown - spec.min) / span).clamp(0.0, 1.0) as f32;
    let knob_x = x0 + f * (x1 - x0);
    let track = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), 6.0));
    let radius = CornerRadius::same(3);
    let painter = ui.painter();
    painter.rect_filled(track, radius, c.fg.gamma_multiply(0.15));
    let filled = Rect::from_min_max(track.min, Pos2::new(knob_x, track.max.y));
    painter.rect_filled(filled, radius, c.accent_bg);
    let center = Pos2::new(knob_x, rect.center().y);
    let body = Rect::from_center_size(center, Vec2::splat(knob));
    let round = CornerRadius::same((knob / 2.0) as u8);
    painter.add(t.shadows.small.as_shape(body, round));
    painter.circle_filled(center, knob / 2.0, on_fill(&t));
    painter.circle_stroke(center, knob / 2.0, Stroke::new(1.0, c.border));
    if response.has_focus() {
        painter.rect_stroke(
            body.expand(2.0),
            round,
            Stroke::new(2.0, c.accent_fg.gamma_multiply(0.5)),
            StrokeKind::Outside,
        );
    }

    if let Some((open, color)) = swatch {
        let size = 28.0;
        let at = Rect::from_center_size(
            Pos2::new(row.max.x - size / 2.0, row.center().y),
            Vec2::splat(size),
        );
        let button = ui.interact(at, id.with("swatch"), Sense::click());
        let label = format!("{} color", spec.name);
        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        if button.clicked() {
            *open = !*open;
        }
        let painter = ui.painter();
        let r = CornerRadius::same(t.radii.button);
        painter.rect_filled(at, r, color);
        painter.rect_stroke(at, r, Stroke::new(1.0, c.border), StrokeKind::Inside);
        if *open {
            painter.rect_stroke(
                at.expand(2.0),
                r,
                Stroke::new(2.0, c.accent_bg),
                StrokeKind::Outside,
            );
        }
    }
    ui.add_space(2.0 * t.spacing.grid);
}

// ----- Aspect and balance -----

/// The card with the aspect ratio dropdown and the auto balance switch.
fn aspect_and_balance(ui: &mut Ui, cx: &mut Cx, frame: &Value) {
    let t = cx.tokens;
    let aspect = frame
        .get("aspect")
        .and_then(Value::as_str)
        .unwrap_or("auto");
    let mut balance = frame
        .get("balance")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut aspect_row = None;
    let mut flipped = false;
    Card::new(&t).show(ui, |card| {
        aspect_row = Some(card.row(Row::new("Aspect ratio")).rect);
        flipped = card
            .row(Row::new("Auto balance margins").switch(&mut balance))
            .changed();
    });
    if flipped {
        set(cx, "snap.frame.balance.set", json!({ "on": balance }), None);
    }
    let Some(row) = aspect_row else {
        return;
    };
    // The dropdown sits at the end of the aspect row; an unlisted ratio shows as itself.
    let mut options: Vec<&str> = ASPECTS.iter().map(|(l, _)| *l).collect();
    let mut values: Vec<&str> = ASPECTS.iter().map(|(_, v)| *v).collect();
    if !values.contains(&aspect) {
        options.push(aspect);
        values.push(aspect);
    }
    let before = values.iter().position(|v| *v == aspect).unwrap_or(0);
    let mut index = before;
    let pad = 3.0 * t.spacing.grid;
    let changed = ui
        .scope_builder(
            UiBuilder::new()
                .max_rect(row.shrink2(Vec2::new(pad / 2.0, 0.0)))
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.add(Dropdown::new(&t, "Aspect", &mut index, &options))
                    .changed()
            },
        )
        .inner;
    if changed
        && index != before
        && let Some(ratio) = values.get(index)
    {
        set(cx, "snap.frame.aspect.set", json!({ "ratio": ratio }), None);
    }
}

/// The miniature of a frame: its background with a screenshot stand-in, for a Look card.
pub fn paint_miniature(ui: &Ui, t: &Tokens, rect: Rect, frame: &Value) {
    let c = &t.colors;
    let radius = CornerRadius::same(t.radii.button);
    let painter = ui.painter();
    let bg = frame.get("background");
    match bg.and_then(|b| b.get("kind")).and_then(Value::as_str) {
        Some("solid") => {
            let color = color32(bg.and_then(|b| b.get("color"))).unwrap_or(c.card_bg);
            painter.rect_filled(rect, radius, color);
        }
        Some("gradient") => {
            painter.rect_filled(rect, radius, c.card_bg);
            let stops = stops32(bg.and_then(|b| b.get("gradient")));
            paint_strip(ui, rect.shrink(1.0), &stops);
        }
        Some("image") => {
            painter.rect_filled(rect, radius, c.fg_dim);
        }
        _ => {
            painter.rect_filled(rect, radius, c.card_bg);
        }
    }
    let inner = rect.shrink2(Vec2::new(0.22 * rect.width(), 0.25 * rect.height()));
    let r = frame.get("radius").and_then(Value::as_f64).unwrap_or(0.0);
    let corner = CornerRadius::same((r / 4.0).clamp(1.0, 4.0) as u8);
    ui.painter().rect_filled(inner, corner, c.headerbar_bg);
    let border = frame
        .pointer("/border/width")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    if border > 0.0
        && let Some(color) = color32(frame.pointer("/border/color"))
    {
        ui.painter()
            .rect_stroke(inner, corner, Stroke::new(1.0, color), StrokeKind::Outside);
    }
}

/// The dim caption under a Look card, cut to `width` with an ellipsis.
pub fn name_text(ui: &Ui, t: &Tokens, at: Pos2, width: f32, name: &str, strong: bool) {
    let color = if strong { t.colors.fg } else { t.colors.fg_dim };
    let mut job = egui::text::LayoutJob::simple_singleline(
        name.to_owned(),
        FontId::proportional(t.type_scale.caption),
        color,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let galley = ui.painter().layout_job(job);
    let pos = Pos2::new(at.x - galley.size().x / 2.0, at.y);
    ui.painter().galley(pos, galley, color);
}
