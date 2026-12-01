//! The Snap stage with an image (docs/ux-guidelines.md §2 Stage, §7 Snap): the `snap.render`
//! preview at screen resolution, fit on open, Ctrl+wheel zoom around the pointer, a middle-drag
//! pan, and the OSD pill (zoom, undo, redo, delete, and Apply / Reset while cropping).
//!
//! The preview is a texture of `snap.render` at the zoom times the screen's pixel density
//! (capped at [`MAX_TEXTURE_SIDE`]), rendered again only when the document or that scale
//! changes. It asks for the render with `preview`, so the pixels stay on the session
//! (`Session::snap_preview`, no PNG round trip), and uploads only the box that changed. The
//! shape being drawn goes in as the render's `draft` ([`super::overlay::Canvas::draft`]), so it
//! looks exactly as it will once added: caps, arrow heads, highlighter blending and hides. The render's `transform` maps source pixels onto it, and [`StageView::map`] carries
//! that on to the screen, so [`super::overlay`] can place handles and turn pointer positions
//! into document coordinates, whatever the crop, rotation and frame.
//!
//! While cropping, the OSD also switches the crop between the screenshot and the whole export
//! (the canvas's crop options, [`super::overlay::CropSetup`]); [`export_area`] places the
//! uncropped export in document coordinates for the image target.
//!
//! [`drop_files`] opens a file dropped anywhere on the Snap screen with `snap.open`; Ctrl+V is
//! the keymap's `snap.paste` (crates/ui/src/keys.rs).

use egui::{
    Align2, ColorImage, Context, Event, Order, PointerButton, Pos2, Rect, Sense, TextureHandle,
    TextureOptions, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};
use shade_canvas::Pos;
use shade_core::Point;
use shade_core::geometry::PixelRect;
use shade_doc::{CropTarget, Document, Op, Shape as DocShape};
use shade_engine::preview::Preview as Shown;
use shade_ui_kit::widgets::Icon;
use shade_ui_kit::widgets::pill::{OsdButton, OsdPill, ValuePill};

use super::overlay::Canvas;
use crate::dispatch::Cx;

/// The accessible name of the image on the stage.
pub const IMAGE_LABEL: &str = "Snap image";
/// The smallest zoom, in points per image pixel.
pub const MIN_ZOOM: f32 = 1.0 / 32.0;
/// The largest zoom, in points per image pixel.
pub const MAX_ZOOM: f32 = 32.0;
/// One Ctrl+wheel notch or OSD step zooms by this factor.
pub const ZOOM_STEP: f32 = 1.25;
/// The preview texture is at most this many pixels a side; past it egui scales it up.
pub const MAX_TEXTURE_SIDE: f64 = 4096.0;
/// Room kept under the image for the OSD pill, in points.
const OSD_SPACE: f32 = 56.0;
/// A render within this ratio of the wanted scale is kept.
const SCALE_SLACK: f64 = 1.02;
/// The render scale limits of `snap.render`.
const MIN_SCALE: f64 = 1.0 / 256.0;
const MAX_SCALE: f64 = 16.0;

/// The map from source pixels (document coordinates) to screen points:
/// `x' = a*x + c*y + e`, `y' = b*x + d*y + f`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DocMap(pub [f64; 6]);

impl DocMap {
    /// The screen position of document point `p`.
    pub fn to_screen(&self, p: Point) -> Pos2 {
        let [a, b, c, d, e, f] = self.0;
        let (x, y) = (p.x(), p.y());
        pos2((a * x + c * y + e) as f32, (b * x + d * y + f) as f32)
    }

    /// The document position under screen point `p`, unchecked (the canvas checks it). A map
    /// that cannot be inverted gives a non-finite position, which the canvas drops.
    pub fn to_doc(&self, p: Pos2) -> Pos {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        let (x, y) = (f64::from(p.x) - e, f64::from(p.y) - f);
        Pos::new((d * x - c * y) / det, (a * y - b * x) / det)
    }

    /// Screen points per document pixel (the same on both axes: the map only scales, turns by
    /// quarter turns and moves).
    pub fn zoom(&self) -> f64 {
        let [a, b, ..] = self.0;
        a.hypot(b)
    }

    /// The screen rectangle covering document rectangle `r` (exact, since quarter turns keep
    /// rectangles axis aligned).
    pub fn rect(&self, r: shade_core::Rect) -> Rect {
        let corners = [
            (r.x(), r.y()),
            (r.x() + r.width(), r.y()),
            (r.x(), r.y() + r.height()),
            (r.x() + r.width(), r.y() + r.height()),
        ];
        let mut out = Rect::NOTHING;
        for (x, y) in corners {
            if let Ok(p) = Point::new(x, y) {
                out.extend_with(self.to_screen(p));
            }
        }
        out
    }
}

/// The rendered preview on the GPU, and what it was rendered from.
struct Preview {
    /// The document it shows. Documents share their pixels behind `Arc`, so this is cheap.
    doc: Document,
    /// The shape being drawn that it shows on top (`snap.render`'s `draft`).
    draft: Option<DocShape>,
    /// The `snap.render` scale.
    scale: f64,
    texture: TextureHandle,
    /// The render's `transform` (source pixels to render pixels).
    transform: [f64; 6],
    /// The framed image's size at 1x, in image pixels.
    base: Vec2,
    /// The `Session::snap_preview` serial the texture shows.
    serial: u64,
}

/// The stage's view state (not a command: docs/architecture.md §3).
#[derive(Default)]
pub struct StageView {
    /// Where the framed image was drawn this frame, in points.
    pub image_rect: Option<Rect>,
    /// Points per image pixel; `None` is Fit.
    pub zoom: Option<f32>,
    /// How far the image is moved from the center of the stage, in points.
    pub pan: Vec2,
    /// Source pixels to screen points this frame, while an image shows.
    pub map: Option<DocMap>,
    /// The zoom Fit gave this frame, so a zoom step starts from what is on screen.
    pub fit: f32,
    /// Where the pointer was in a middle drag that started on the stage (it pans until the
    /// release, wherever the pointer goes).
    pan_from: Option<Pos2>,
    /// The canvas controller and its input state, used by [`super::overlay`].
    pub canvas: Canvas,
    preview: Option<Preview>,
}

impl std::fmt::Debug for StageView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StageView")
            .field("image_rect", &self.image_rect)
            .field("zoom", &self.zoom)
            .field("pan", &self.pan)
            .field("map", &self.map)
            .finish_non_exhaustive()
    }
}

impl StageView {
    /// The zoom on screen: the chosen one, or Fit's.
    pub fn current_zoom(&self) -> f32 {
        self.zoom.unwrap_or(self.fit)
    }

    /// Sets the zoom (clamped), keeping the image point under `anchor` in place. `None` goes
    /// back to Fit and centers the image.
    pub fn set_zoom(&mut self, zoom: Option<f32>, stage: Rect, anchor: Pos2) {
        let Some(z) = zoom else {
            self.zoom = None;
            self.pan = Vec2::ZERO;
            return;
        };
        let old = self.current_zoom().max(MIN_ZOOM);
        let new = z.clamp(MIN_ZOOM, MAX_ZOOM);
        let center = image_center(stage) + self.pan;
        let moved = anchor - (anchor - center) * (new / old);
        self.pan = moved - image_center(stage);
        self.zoom = Some(new);
    }
}

/// Where an unpanned image is centered: the stage minus the room for the OSD.
fn image_center(stage: Rect) -> Pos2 {
    pos2(
        stage.center().x,
        stage.top() + (stage.height() - OSD_SPACE) / 2.0,
    )
}

/// The export's box in document coordinates (one unit per export pixel), without its image
/// crop: what the crop tool's image target crops. Only while the crop tool is active, and not
/// on a rotated document: the crop tool measures the image crop along the source's axes, which
/// a quarter turn swaps, so there the image target does nothing.
pub fn export_area(cx: &Cx) -> Option<shade_core::Rect> {
    let session = cx.session();
    let cropping = session.settings().get("snap.tool").ok()? == "crop";
    let doc = session.snap().document()?;
    if !cropping || doc.rotation().quarter_turns() != 0 {
        return None;
    }
    let mut doc = doc.clone();
    doc.apply(Op::Crop {
        target: CropTarget::Image,
        rect: None,
    })
    .ok()?;
    let place = shade_engine::output::placement(&doc, 1.0).ok()?;
    let map = DocMap(place.source_to_output);
    let (w, h) = (place.size.0 as f32, place.size.1 as f32);
    let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for corner in [pos2(0.0, 0.0), pos2(w, 0.0), pos2(0.0, h), pos2(w, h)] {
        let p = map.to_doc(corner);
        lo = (lo.0.min(p.x), lo.1.min(p.y));
        hi = (hi.0.max(p.x), hi.1.max(p.y));
    }
    shade_core::Rect::new(lo.0, lo.1, hi.0 - lo.0, hi.1 - lo.1).ok()
}

/// Draws the image and the OSD.
pub fn show(ui: &mut Ui, cx: &mut Cx, view: &mut StageView) {
    let draft = view.map.and_then(|m| view.canvas.draft(cx, m.zoom()));
    view.image_rect = None;
    view.map = None;
    let stage = ui.max_rect();
    let ctx = ui.ctx().clone();

    zoom_input(&ctx, ui, stage, view);
    refresh(&ctx, cx, view, stage, draft);

    if let Some(p) = &view.preview {
        let zoom = view.current_zoom();
        let size = p.base * zoom;
        let rect = Rect::from_center_size(image_center(stage) + view.pan, size);
        let painter = ui.painter_at(stage);
        painter.image(
            p.texture.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        // Render pixels to points: the texture spans `rect`.
        let k = f64::from(zoom) / p.scale;
        let [a, b, c, d, e, f] = p.transform;
        let (ox, oy) = (f64::from(rect.left()), f64::from(rect.top()));
        view.map = Some(DocMap([a * k, b * k, c * k, d * k, e * k + ox, f * k + oy]));
        view.image_rect = Some(rect);
        // The image as one accessible node, named as the header names an unsaved document.
        let response = ui.interact(rect, ui.scope_id().with("shade-snap-image"), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, IMAGE_LABEL));
    }

    osd(&ctx, cx, view, stage);
}

/// Ctrl+wheel (egui's zoom delta) zooms around the pointer; a middle drag that starts on the
/// stage pans until the button is released, wherever the pointer goes.
fn zoom_input(ctx: &Context, ui: &Ui, stage: Rect, view: &mut StageView) {
    let on_stage = |p: Pos2| stage.contains(p) && ctx.layer_id_at(p) == Some(ui.layer_id());
    let (events, zoom, pointer) =
        ctx.input(|i| (i.events.clone(), i.zoom_delta(), i.pointer.hover_pos()));
    // Events in order, so a press, moves and the release in one frame all count.
    for event in events {
        match event {
            Event::PointerButton {
                pos,
                button: PointerButton::Middle,
                pressed,
                ..
            } => {
                if pressed {
                    view.pan_from = on_stage(pos).then_some(pos);
                } else if let Some(from) = view.pan_from.take() {
                    view.pan += pos - from;
                }
            }
            Event::PointerMoved(pos) => {
                if let Some(from) = view.pan_from {
                    view.pan += pos - from;
                    view.pan_from = Some(pos);
                }
            }
            _ => {}
        }
    }
    if let Some(pointer) = pointer.filter(|p| on_stage(*p))
        && (zoom - 1.0).abs() > f32::EPSILON
    {
        let z = view.current_zoom() * zoom;
        view.set_zoom(Some(z), stage, pointer);
    }
}

/// Renders the preview again when the document, the shape being drawn (`draft`) or the
/// wanted scale changed.
fn refresh(ctx: &Context, cx: &mut Cx, view: &mut StageView, stage: Rect, draft: Option<DocShape>) {
    let Some(doc) = cx.session().snap().document() else {
        view.preview = None;
        return;
    };
    // A new document (not an edit of the one shown) opens at Fit. Edits clone the document
    // and share its source pixels behind an `Arc`; an open, paste or capture makes new ones,
    // even of the same image (whose documents then compare equal).
    let replaced = view
        .preview
        .as_ref()
        .is_none_or(|p| !std::ptr::eq(p.doc.source().image(), doc.source().image()));
    if replaced {
        view.set_zoom(None, stage, stage.center());
    }
    let same_doc = !replaced
        && view
            .preview
            .as_ref()
            .is_some_and(|p| p.doc == *doc && p.draft == draft);
    let doc = doc.clone();
    // The framed size at 1x: from the last render, or the source size for a first guess.
    let base = view.preview.as_ref().map_or_else(
        || {
            let img = doc.source().image();
            vec2(img.width() as f32, img.height() as f32)
        },
        |p| p.base,
    );
    view.fit = fit(stage, base);
    let want = scale_for(view.current_zoom(), ctx.pixels_per_point(), base);
    let scale_ok = view
        .preview
        .as_ref()
        .is_some_and(|p| p.scale / want < SCALE_SLACK && want / p.scale < SCALE_SLACK);
    if same_doc && scale_ok {
        return;
    }
    let mut params = json!({ "scale": want, "preview": true });
    if let Some(shape) = &draft {
        params["draft"] = json!(shape);
    }
    if cx.query("snap.render", params).is_err() {
        return;
    }
    let Some(shown) = cx.session().snap_preview() else {
        return;
    };
    let (scale, transform, serial) = (shown.scale(), shown.transform(), shown.serial());
    let (w, h) = (shown.width() as usize, shown.height() as usize);
    let base = vec2((w as f64 / scale) as f32, (h as f64 / scale) as f32);
    let texture = match view.preview.take() {
        Some(mut p) if p.texture.size() == [w, h] && serial == p.serial.wrapping_add(1) => {
            // Only the box that changed; nothing when the pixels are the same.
            let changed = shown.changed().unwrap_or(PixelRect {
                x: 0,
                y: 0,
                width: w as u32,
                height: h as u32,
            });
            if changed.width > 0 && changed.height > 0 {
                let (x, y) = (changed.x.max(0) as usize, changed.y.max(0) as usize);
                let region = region(shown.pixels(), w, changed);
                p.texture
                    .set_partial([x, y], region, TextureOptions::LINEAR);
            }
            p.texture
        }
        Some(mut p) => {
            p.texture.set(whole(shown, w, h), TextureOptions::LINEAR);
            p.texture
        }
        None => ctx.load_texture(
            "shade-snap-stage",
            whole(shown, w, h),
            TextureOptions::LINEAR,
        ),
    };
    view.fit = fit(stage, base);
    view.preview = Some(Preview {
        doc,
        draft,
        scale,
        texture,
        transform,
        base,
        serial,
    });
    ctx.request_repaint();
}

/// The zoom that fits `base` in the stage (above the OSD), never above 1:1.
fn fit(stage: Rect, base: Vec2) -> f32 {
    let room = vec2(stage.width(), (stage.height() - OSD_SPACE).max(1.0));
    let z = (room.x / base.x.max(1.0)).min(room.y / base.y.max(1.0));
    z.clamp(MIN_ZOOM, 1.0)
}

/// The render scale for `zoom` points per image pixel on a `ppp` screen, capped so the
/// texture stays under [`MAX_TEXTURE_SIDE`].
fn scale_for(zoom: f32, ppp: f32, base: Vec2) -> f64 {
    let side = f64::from(base.x.max(base.y).max(1.0));
    let s = f64::from(zoom) * f64::from(ppp);
    s.min(MAX_TEXTURE_SIDE / side).clamp(MIN_SCALE, MAX_SCALE)
}

/// All of a preview's pixels as an image.
fn whole(shown: &Shown, w: usize, h: usize) -> ColorImage {
    ColorImage::from_rgba_premultiplied([w, h], shown.pixels())
}

/// The box `r` of premultiplied `pixels` (`w` wide) as an image.
fn region(pixels: &[u8], w: usize, r: PixelRect) -> ColorImage {
    let (x, y) = (r.x.max(0) as usize, r.y.max(0) as usize);
    let (rw, rh) = (r.width as usize, r.height as usize);
    let mut bytes = Vec::with_capacity(rw * rh * 4);
    for row in pixels.chunks_exact(w * 4).skip(y).take(rh) {
        if let Some(px) = row.get(x * 4..(x + rw) * 4) {
            bytes.extend_from_slice(px);
        }
    }
    ColorImage::from_rgba_premultiplied([rw, rh], &bytes)
}

/// The OSD buttons, by id.
mod osd_id {
    pub const ZOOM_OUT: &str = "zoom-out";
    pub const FIT: &str = "fit";
    pub const ACTUAL: &str = "actual";
    pub const ZOOM_IN: &str = "zoom-in";
    pub const UNDO: &str = "undo";
    pub const REDO: &str = "redo";
    pub const DELETE: &str = "delete";
    pub const APPLY: &str = "apply";
    pub const RESET: &str = "reset";
    pub const EXPORT: &str = "crop-export";
}

/// The floating OSD pill at the bottom center, with the zoom readout beside it.
fn osd(ctx: &Context, cx: &mut Cx, view: &mut StageView, stage: Rect) {
    let cropping = cx
        .session()
        .settings()
        .get("snap.tool")
        .ok()
        .is_some_and(|v| v == "crop");
    let zoom = [
        OsdButton {
            id: osd_id::ZOOM_OUT,
            icon: Icon::ZoomOut,
            label: "Zoom out",
            active: false,
        },
        OsdButton {
            id: osd_id::FIT,
            icon: Icon::ZoomFit,
            label: "Fit",
            active: view.zoom.is_none(),
        },
        OsdButton {
            id: osd_id::ACTUAL,
            icon: Icon::ZoomActual,
            label: "Actual size",
            active: false,
        },
        OsdButton {
            id: osd_id::ZOOM_IN,
            icon: Icon::ZoomIn,
            label: "Zoom in",
            active: false,
        },
    ];
    let history = [
        OsdButton {
            id: osd_id::UNDO,
            icon: Icon::Undo,
            label: "Undo",
            active: false,
        },
        OsdButton {
            id: osd_id::REDO,
            icon: Icon::Redo,
            label: "Redo",
            active: false,
        },
    ];
    let edit = [OsdButton {
        id: osd_id::DELETE,
        icon: Icon::Delete,
        label: "Delete selection",
        active: false,
    }];
    // The whole export cannot be cropped on a rotated document yet (see `export_area`), so
    // the toggle hides there and the crop falls back to the screenshot.
    let rotated = cx
        .session()
        .snap()
        .document()
        .is_some_and(|d| d.rotation().quarter_turns() != 0);
    if rotated {
        view.canvas.crop.target = None;
    }
    let whole = view.canvas.crop.target == Some(CropTarget::Image);
    let crop = [
        OsdButton {
            id: osd_id::EXPORT,
            icon: Icon::CropExport,
            label: "Crop the whole export",
            active: whole,
        },
        OsdButton {
            id: osd_id::APPLY,
            icon: Icon::Apply,
            label: "Apply",
            active: false,
        },
        OsdButton {
            id: osd_id::RESET,
            icon: Icon::Reset,
            label: "Reset",
            active: false,
        },
    ];
    let mut groups: Vec<&[OsdButton<'_>]> = vec![&zoom, &history, &edit];
    if cropping {
        groups.push(if rotated { &crop[1..] } else { &crop });
    }
    let percent = format!("{:.0}%", view.current_zoom() * 100.0);
    let t = cx.tokens;
    let clicked = egui::Area::new(egui::Id::unique("shade-snap-osd"))
        .order(Order::Middle)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(pos2(
            stage.center().x,
            stage.bottom() - t.spacing.grid * 2.0,
        ))
        .constrain_to(stage)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = t.spacing.grid * 2.0;
                let _ = ValuePill::new(&t, percent).show(ui);
                OsdPill::new(&t, &groups).show(ui)
            })
            .inner
        })
        .inner;
    let Some(id) = clicked else {
        return;
    };
    let anchor = image_center(stage) + view.pan;
    match id {
        osd_id::ZOOM_OUT => view.set_zoom(Some(view.current_zoom() / ZOOM_STEP), stage, anchor),
        osd_id::ZOOM_IN => view.set_zoom(Some(view.current_zoom() * ZOOM_STEP), stage, anchor),
        osd_id::FIT => view.set_zoom(None, stage, anchor),
        osd_id::ACTUAL => view.set_zoom(Some(1.0), stage, anchor),
        osd_id::UNDO => run_if_enabled(cx, "snap.undo", json!({})),
        osd_id::REDO => run_if_enabled(cx, "snap.redo", json!({})),
        osd_id::DELETE => {
            let ids = cx.session().snap().selection();
            if !ids.is_empty() {
                let _ = cx.run("snap.annot.delete", json!({ "ids": ids }));
            }
        }
        osd_id::APPLY => view.canvas.apply_crop(cx, view.map),
        osd_id::RESET => run_if_enabled(cx, "snap.crop.reset", json!({})),
        osd_id::EXPORT => {
            // Esc first, so a crop pending on one target does not carry to the other.
            let _ = view.canvas.send(
                cx,
                view.map,
                shade_canvas::Input::Key {
                    key: shade_canvas::Key::Escape,
                    mods: shade_canvas::Modifiers::NONE,
                },
            );
            view.canvas.crop.target = (!whole).then_some(CropTarget::Image);
        }
        _ => {}
    }
}

/// Runs `id` unless the registry says it is disabled now (nothing to undo, nothing cropped),
/// so an OSD button with nothing to do stays quiet instead of toasting.
fn run_if_enabled(cx: &mut Cx, id: &str, params: Value) {
    let enabled = cx
        .session()
        .registry()
        .get(id)
        .is_some_and(|spec| (spec.enabled)(cx.session(), &params).is_ok());
    if enabled {
        let _ = cx.run(id, params);
    }
}

/// Opens the first dropped file that has a path with `snap.open` (one image at a time). Call every frame the Snap
/// screen shows, with or without an image.
pub fn drop_files(ui: &Ui, cx: &mut Cx) {
    let dropped = ui.ctx().input(|i| {
        i.raw
            .dropped_files
            .iter()
            .map(|f| f.path())
            .find(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_string_lossy().into_owned())
    });
    if let Some(path) = dropped {
        let _ = cx.run("snap.open", json!({ "path": path }));
    }
}
