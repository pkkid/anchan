//! The eyedropper: a click picks a color from the source image into the selection or a tool.
//!
//! The tool draws nothing, so [`Context::style`] carries its options instead
//! ([`EyedropperOptions`]): the tool to pick for (the one active before the eyedropper, as
//! `snap.tool.set` returns in `previous`) and that tool's style.
//!
//! On release over the image, the pixel under the pointer is read from the source image
//! (never the rendered canvas, so annotations and hides do not tint it):
//!
//! - With a selection, each selected annotation gets the color through `snap.annot.update
//!   { ids: [id], style: { color } }`, all under one coalesce key so the pick is one undo step.
//!   Each keeps its own alpha, so a highlighter stays translucent.
//! - Otherwise the target tool's default changes through `snap.tool.style.set { tool, style:
//!   { color } }`, keeping that style's alpha.
//!
//! Then it switches back to the target tool (`snap.tool.set`), so a pick is one click. A
//! release off the image picks nothing; Esc or a tool switch before the release also picks
//! nothing.

use std::sync::atomic::{AtomicU64, Ordering};

use anchan_core::{AnnotationId, Color, Point};
use anchan_doc::{AnnotationKind, Shape};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::input::Modifiers;
use crate::tool::{Command, Context, Tool, ToolCx, ToolId};
use crate::tools::parse_style;

/// Counts picks for their coalesce keys, across tool instances.
static PICKS: AtomicU64 = AtomicU64::new(0);

/// What the eyedropper picks for, from [`Context::style`].
#[derive(Debug, Clone, Default, Deserialize)]
pub struct EyedropperOptions {
    /// The tool to pick for and return to, by name (`"pen"`, `"select"`, ...).
    #[serde(default)]
    pub tool: Option<String>,
    /// That tool's style, for the alpha to keep.
    #[serde(default)]
    pub style: Option<Value>,
}

impl EyedropperOptions {
    fn target(&self) -> Option<ToolId> {
        self.tool
            .as_deref()
            .and_then(ToolId::from_name)
            .filter(|t| *t != ToolId::Eyedropper)
    }
}

/// The eyedropper tool.
#[derive(Debug, Clone, Default)]
pub struct Eyedropper {
    pressed: bool,
}

/// The source pixel under `p`, if `p` is over the image.
pub fn sample(ctx: &Context<'_>, p: Point) -> Option<Color> {
    let (x, y) = (p.x().floor(), p.y().floor());
    if x < 0.0 || y < 0.0 || x > f64::from(u32::MAX) || y > f64::from(u32::MAX) {
        return None;
    }
    // Whole and within u32, checked above.
    let (x, y) = (x as u32, y as u32);
    ctx.doc.source().image().pixel(x, y)
}

/// The main color of a shape: its stroke, text or fill.
fn main_color(shape: &Shape) -> Color {
    match shape {
        Shape::Pen { style, .. } | Shape::Highlighter { style, .. } => style.color,
        Shape::Line { style, .. } => style.color,
        Shape::Arrow { style, .. } => style.line.color,
        Shape::Rect { style, .. } | Shape::Oval { style, .. } => style.color,
        Shape::Text { style, .. } => style.color,
        Shape::Number { style, .. } => style.color,
        Shape::Hide { style, .. } => style.color,
    }
}

/// The alpha of a style value's color (`color`, or an arrow's `line.color`), if it has one.
fn style_alpha(style: &Value) -> Option<f64> {
    let color = style
        .get("color")
        .or_else(|| style.get("line").and_then(|l| l.get("color")))?;
    serde_json::from_value::<Color>(color.clone())
        .ok()
        .map(Color::a)
}

/// The alpha a tool's built-in style gives its color.
fn default_alpha(tool: ToolId) -> f64 {
    if tool == ToolId::Highlighter {
        anchan_doc::style::StrokeStyle::highlighter().color.a()
    } else {
        1.0
    }
}

fn color_json(c: Color) -> Value {
    serde_json::to_value(c).unwrap_or(Value::Null)
}

impl Eyedropper {
    fn pick(cx: &mut ToolCx<'_, '_>, color: Color) {
        let opts: EyedropperOptions = parse_style(cx.ctx).unwrap_or_default();
        let target = opts.target();
        let selected: Vec<(AnnotationId, Color)> = cx
            .ctx
            .doc
            .annotations()
            .iter()
            .filter(|a| cx.ctx.is_selected(a.id))
            .map(|a| (a.id, main_color(&a.shape)))
            .collect();
        if selected.is_empty() {
            // Only a tool that draws an annotation kind has a color to set.
            let draws = |t: ToolId| {
                serde_json::from_value::<AnnotationKind>(Value::from(t.as_str())).is_ok()
            };
            if let Some(tool) = target.filter(|&t| draws(t)) {
                let alpha = opts
                    .style
                    .as_ref()
                    .and_then(style_alpha)
                    .unwrap_or_else(|| default_alpha(tool));
                let c = color.with_alpha(alpha).unwrap_or(color);
                cx.emit(Command::new(
                    "snap.tool.style.set",
                    json!({ "tool": tool.as_str(), "style": { "color": color_json(c) } }),
                ));
            }
        } else {
            let n = PICKS.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
            let key = format!("canvas-pick-{n}");
            for (id, old) in selected {
                let c = color.with_alpha(old.a()).unwrap_or(color);
                cx.emit(Command::new(
                    "snap.annot.update",
                    json!({ "ids": [id], "style": { "color": color_json(c) }, "coalesce": key }),
                ));
            }
        }
        if let Some(tool) = target {
            cx.emit(Command::set_tool(tool));
        }
    }
}

impl Tool for Eyedropper {
    fn id(&self) -> ToolId {
        ToolId::Eyedropper
    }

    fn pointer_down(&mut self, _: &mut ToolCx<'_, '_>, _: Point, _: Modifiers) {
        self.pressed = true;
    }

    fn pointer_up(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, _: Modifiers) {
        if !std::mem::take(&mut self.pressed) {
            return;
        }
        if let Some(color) = sample(cx.ctx, p) {
            Eyedropper::pick(cx, color);
        }
    }

    fn cancel(&mut self, _: &mut ToolCx<'_, '_>) {
        self.pressed = false;
    }
}
