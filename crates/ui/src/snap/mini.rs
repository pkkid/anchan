//! Snap's mini window (docs/ux-guidelines.md §3): the screenshot as it will export, its name
//! and size, and Copy, Save and New capture. With no screenshot it offers New capture and
//! Open instead.
//!
//! It shares [`SnapScreen`]'s state with the full editor, so a copy here counts for the close
//! dialog and a capture started here lands in the editor too. The header's expand button and
//! a double-click on the preview go back to the full window (`app.mode`).

use anchan_doc::Document;
use anchan_engine::Tool;
use anchan_ui_kit::tokens::label_style;
use anchan_ui_kit::widgets::{Button, ButtonLayout, HeaderBar, Icon, headerbar, window};
use egui::{
    Align, Align2, ColorImage, CornerRadius, Layout, Rect, Sense, TextureHandle, TextureOptions,
    Ui, UiBuilder, Vec2, WidgetInfo, vec2,
};
use serde_json::json;

use super::{SnapScreen, close, export, stage, start};
use crate::dispatch::Cx;
use crate::mode;
use crate::shell::ShellOutput;

/// The window's size in points: room for the close dialog.
pub const SIZE: Vec2 = Vec2::new(400.0, 380.0);

/// The accessible name of the preview.
pub const PREVIEW_LABEL: &str = "Screenshot preview";
/// The text shown with no screenshot.
pub const EMPTY: &str = "No screenshot yet";
/// The capture button with no screenshot, and beside Copy and Save.
pub const NEW: &str = "New capture";
pub const NEW_SHORT: &str = "New";

/// A render scale within this ratio of the wanted one is kept.
const SCALE_SLACK: f64 = 1.05;

/// The preview's texture and what it was rendered from.
#[derive(Default)]
pub struct Thumb {
    shown: Option<Shown>,
}

struct Shown {
    /// The document it shows (cheap to clone: the pixels sit behind an `Arc`).
    doc: Document,
    scale: f64,
    /// The framed image's size at 1x, in image pixels.
    base: Vec2,
    texture: TextureHandle,
}

impl std::fmt::Debug for Thumb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Thumb")
            .field("shown", &self.shown.is_some())
            .finish()
    }
}

/// Draws Snap's mini window over `rect` and reports what the user did to the window.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    cx: &mut Cx,
    snap: &mut SnapScreen,
    layout: &ButtonLayout,
) -> ShellOutput {
    let t = cx.tokens;
    snap.poll(ui, cx);
    export::poll(ui, cx, &mut snap.export);
    let rounded = window::is_rounded(ui.ctx());
    window::background(ui.painter(), rect, &t, t.colors.window_bg, rounded);
    let header_h = headerbar::metrics(&t).height;
    let header = Rect::from_min_size(rect.min, vec2(rect.width(), header_h));
    let grab = mode::header_grab(ui, header, "anchan-snap-mini-header");
    let mut header_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(header)
            .layout(Layout::top_down(Align::Min)),
    );
    let bar = HeaderBar::new(&t, "Snap")
        .button_layout(layout.clone())
        .top_radius(window::radius(&t, rounded))
        .show(
            &mut header_ui,
            |ui| {
                let _ = mode::button(ui, cx, Tool::Snap);
            },
            |_| {},
        );

    // Laid out from the bottom: the buttons, the name and size over them, and the preview
    // (or the empty note) takes what is left.
    let body = Rect::from_min_max(rect.min + vec2(0.0, header_h), rect.max).shrink(t.spacing.panel);
    let g = t.spacing.grid;
    let row = |bottom: f32, height: f32| {
        Rect::from_min_max(
            egui::pos2(body.min.x, bottom - height),
            egui::pos2(body.max.x, bottom),
        )
    };
    let actions_rect = row(body.max.y, t.spacing.control);
    let editing = cx.session().snap().document().is_some();
    let mut top = actions_rect.min.y - 3.0 * g;
    if editing {
        let meta_rect = row(top, t.type_scale.body + g);
        meta(&mut child(ui, meta_rect), cx);
        top = meta_rect.min.y - 3.0 * g;
    }
    let area = Rect::from_min_max(body.min, egui::pos2(body.max.x, top.max(body.min.y)));
    if editing {
        preview(&mut child(ui, area), cx, &mut snap.thumb, area.size());
    } else {
        snap.thumb.shown = None;
        let empty = ui.interact(
            area,
            ui.scope_id().with("anchan-snap-mini-empty"),
            Sense::hover(),
        );
        empty.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, EMPTY));
        let painter = ui.painter();
        painter.rect_filled(area, CornerRadius::same(t.radii.card), t.colors.view_bg);
        let font = label_style().resolve(ui.style());
        painter.text(
            area.center(),
            Align2::CENTER_CENTER,
            EMPTY,
            font,
            t.colors.fg_dim,
        );
    }
    actions(&mut child(ui, actions_rect), cx, snap, editing);
    stage::drop_files(ui, cx);
    close::show(ui, cx, &mut snap.close);
    window::border(ui.painter(), rect, &t, rounded);
    ShellOutput {
        window: bar.window,
        drag: grab.drag_started(),
        toggle_maximize: false,
        resize: None,
    }
}

/// A child `Ui` over `rect`, laid out left to right.
fn child(ui: &mut Ui, rect: Rect) -> Ui {
    ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    )
}

/// The file name, or "Screenshot" for an unsaved capture.
fn file_name(cx: &Cx) -> String {
    cx.session()
        .snap()
        .path()
        .and_then(|p| p.file_name())
        .map_or_else(|| "Screenshot".into(), |n| n.to_string_lossy().into_owned())
}

/// The rendered screenshot, fit into `area` on the view background. A double-click opens the
/// full editor.
fn preview(ui: &mut Ui, cx: &mut Cx, thumb: &mut Thumb, area: Vec2) {
    let t = cx.tokens;
    let (rect, response) = ui.allocate_exact_size(area, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, PREVIEW_LABEL));
    ui.painter()
        .rect_filled(rect, CornerRadius::same(t.radii.card), t.colors.view_bg);
    let room = rect.shrink(2.0 * t.spacing.grid);
    refresh(ui.ctx(), cx, thumb, room.size());
    if let Some(shown) = &thumb.shown {
        let zoom = fit(room.size(), shown.base);
        let image = Rect::from_center_size(room.center(), shown.base * zoom);
        ui.painter().image(
            shown.texture.id(),
            image,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }
    if response.double_clicked() {
        let _ = cx.run("app.mode", json!({ "tool": "snap", "mode": "full" }));
    }
}

/// Points per image pixel that fit `base` into `room`, never above 1:1.
fn fit(room: Vec2, base: Vec2) -> f32 {
    (room.x / base.x.max(1.0))
        .min(room.y / base.y.max(1.0))
        .min(1.0)
}

/// Renders the preview again when the document or the scale it needs changed.
fn refresh(ctx: &egui::Context, cx: &mut Cx, thumb: &mut Thumb, room: Vec2) {
    let Some(doc) = cx.session().snap().document().cloned() else {
        thumb.shown = None;
        return;
    };
    let base = thumb.shown.as_ref().map_or_else(
        || {
            let img = doc.source().image();
            vec2(img.width() as f32, img.height() as f32)
        },
        |s| s.base,
    );
    let want = f64::from(fit(room, base) * ctx.pixels_per_point());
    let current = thumb.shown.as_ref().is_some_and(|s| {
        s.doc == doc && s.scale / want < SCALE_SLACK && want / s.scale < SCALE_SLACK
    });
    if current {
        return;
    }
    if cx
        .query("snap.render", json!({ "scale": want, "preview": true }))
        .is_err()
    {
        return;
    }
    let Some(rendered) = cx.session().snap_preview() else {
        return;
    };
    let (w, h) = (rendered.width() as usize, rendered.height() as usize);
    let scale = rendered.scale();
    let image = ColorImage::from_rgba_premultiplied([w, h], rendered.pixels());
    let base = vec2((w as f64 / scale) as f32, (h as f64 / scale) as f32);
    let texture = match thumb.shown.take() {
        Some(mut s) => {
            s.texture.set(image, TextureOptions::LINEAR);
            s.texture
        }
        None => ctx.load_texture("anchan-snap-mini", image, TextureOptions::LINEAR),
    };
    thumb.shown = Some(Shown {
        doc,
        scale,
        base,
        texture,
    });
    ctx.request_repaint();
}

/// The screenshot's name and size, on one line.
fn meta(ui: &mut Ui, cx: &mut Cx) {
    let t = cx.tokens;
    let size = cx
        .query("snap.inspect", json!({}))
        .ok()
        .and_then(|v| Some(format!("{} × {}", v.get("width")?, v.get("height")?)));
    ui.label(
        egui::RichText::new(file_name(cx))
            .color(t.colors.fg)
            .strong(),
    );
    if let Some(size) = size {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(egui::RichText::new(size).color(t.colors.fg_dim));
        });
    }
}

/// The button row: Copy, Save and New capture with a screenshot; New capture and Open
/// without one. The buttons share the width.
fn actions(ui: &mut Ui, cx: &mut Cx, snap: &mut SnapScreen, editing: bool) {
    let t = cx.tokens;
    let count = if editing { 3.0 } else { 2.0 };
    let gap = 2.0 * t.spacing.grid;
    let each = ((ui.available_width() - gap * (count - 1.0)) / count).floor();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        if editing {
            let copy = Button::new(&t, "Copy").with_icon(Icon::Copy).accent();
            if ui.add(copy.min_width(each)).clicked() {
                export::start_copy(cx, &mut snap.export, false);
            }
            let save = Button::new(&t, "Save").with_icon(Icon::Save);
            if ui.add(save.min_width(each)).clicked() {
                export::save(cx);
            }
        }
        // Short beside Copy and Save, where three buttons share the row.
        let new = if editing {
            Button::new(&t, NEW_SHORT).with_icon(Icon::Camera)
        } else {
            Button::new(&t, NEW).with_icon(Icon::Camera).accent()
        };
        if ui.add(new.min_width(each)).clicked() {
            snap.start.capture(ui, cx, start::Mode::Area);
        }
        if !editing && ui.add(Button::new(&t, "Open").min_width(each)).clicked() {
            snap.open(cx);
        }
    });
}
