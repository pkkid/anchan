//! The hide tool: drag a blur, pixelate or redact region.
//!
//! A drag previews the region ([`DisplayItem::Preview`]) in the tool's style
//! ([`Context::style`], or the built-in pixelate) and the release sends one `snap.annot.add
//! { kind: hide, geometry: { rect } }`, so a hide is one undo step. Shift makes it square and
//! Alt draws it from the center, as with the rectangle. A drag shorter than
//! [`DRAG_THRESHOLD_PX`] adds nothing, and so do Esc and a tool switch.
//!
//! The rounded shape has no radius of its own yet, so it is hit and handled as a rectangle.

use serde_json::json;
use shade_core::{Point, Rect};
use shade_doc::Shape;
use shade_doc::style::HideStyle;

use crate::display::{DisplayItem, DisplayList};
use crate::hit::distance;
use crate::input::{DRAG_THRESHOLD_PX, Modifiers};
use crate::snapping::drag_rect;
use crate::tool::{Command, Context, Tool, ToolCx, ToolId};
use crate::tools::parse_style;

#[derive(Debug, Clone, Copy)]
struct Region {
    anchor: Point,
    current: Point,
    mods: Modifiers,
    moved: bool,
}

/// The hide tool.
#[derive(Debug, Clone, Default)]
pub struct Hide {
    region: Option<Region>,
}

impl Hide {
    fn rect(&self) -> Option<Rect> {
        let r = self.region?;
        if !r.moved {
            return None;
        }
        let rect = drag_rect(r.anchor, r.current, r.mods.shift, r.mods.alt);
        (rect.width() > 0.0 && rect.height() > 0.0).then_some(rect)
    }

    fn update(&mut self, ctx: &Context<'_>, p: Point, mods: Modifiers) {
        if let Some(r) = self.region.as_mut() {
            if distance(r.anchor, p) > ctx.view.doc_len(DRAG_THRESHOLD_PX) {
                r.moved = true;
            }
            r.current = p;
            r.mods = mods;
        }
    }
}

impl Tool for Hide {
    fn id(&self) -> ToolId {
        ToolId::Hide
    }

    fn pointer_down(&mut self, _: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
        self.region = Some(Region {
            anchor: p,
            current: p,
            mods,
            moved: false,
        });
    }

    fn drag(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
        self.update(cx.ctx, p, mods);
    }

    fn pointer_up(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
        self.update(cx.ctx, p, mods);
        let rect = self.rect();
        self.region = None;
        if let Some(rect) = rect {
            cx.emit(Command::new(
                "snap.annot.add",
                json!({ "kind": "hide", "geometry": { "rect": rect } }),
            ));
        }
    }

    fn cancel(&mut self, _: &mut ToolCx<'_, '_>) {
        self.region = None;
    }

    fn display(&self, ctx: &Context<'_>, out: &mut DisplayList) {
        if let Some(rect) = self.rect() {
            let style: HideStyle = parse_style(ctx).unwrap_or_default();
            out.push(DisplayItem::Preview(Box::new(Shape::Hide { rect, style })));
        }
    }
}
