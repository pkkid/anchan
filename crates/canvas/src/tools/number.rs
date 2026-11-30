//! The number tool: a click places the next step badge.
//!
//! The release sends one `snap.annot.add { kind: number, geometry: { center } }` at the
//! release point, so the badge can be steered before letting go. The document numbers badges
//! by their order, so the new one is always the next number. Esc or a tool switch before the
//! release adds nothing. The wheel changes the badge size through `snap.tool.style.set`.

use serde_json::json;
use shade_core::Point;
use shade_doc::style::{FontSize, NumberStyle};

use crate::input::Modifiers;
use crate::tool::{Command, Tool, ToolCx, ToolId};
use crate::tools::{parse_style, wheel_change};

/// The number tool.
#[derive(Debug, Clone, Default)]
pub struct Number {
    pressed: bool,
}

impl Tool for Number {
    fn id(&self) -> ToolId {
        ToolId::Number
    }

    fn pointer_down(&mut self, _: &mut ToolCx<'_, '_>, _: Point, _: Modifiers) {
        self.pressed = true;
    }

    fn pointer_up(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, _: Modifiers) {
        if !std::mem::take(&mut self.pressed) {
            return;
        }
        cx.emit(Command::new(
            "snap.annot.add",
            json!({ "kind": "number", "geometry": { "center": p } }),
        ));
    }

    fn cancel(&mut self, _: &mut ToolCx<'_, '_>) {
        self.pressed = false;
    }

    fn wheel(&mut self, cx: &mut ToolCx<'_, '_>, _: Point, _: f64, dy: f64, _: Modifiers) -> bool {
        if dy == 0.0 {
            return false;
        }
        let style: NumberStyle = parse_style(cx.ctx).unwrap_or_default();
        if let Some(size) = wheel_change(style.size.get(), dy, FontSize::MIN, FontSize::MAX) {
            cx.emit(Command::new(
                "snap.tool.style.set",
                json!({ "tool": "number", "style": { "size": size } }),
            ));
        }
        true
    }
}
