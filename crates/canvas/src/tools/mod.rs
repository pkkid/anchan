//! The Snap tools themselves, and [`factory`], which builds them for the
//! [`Controller`](crate::Controller).
//!
//! - [`select`]: click, Ctrl-click, drag box, move, resize from handles.
//! - [`draw`]: pen, highlighter, line, arrow, rectangle and oval.
//! - [`text`]: place text and edit it in place.
//! - [`number`]: click to place the next step badge.
//! - [`hide`]: drag a blur, pixelate or redact region.
//! - [`crop`]: drag, move and resize a crop of the screenshot or the export; Enter applies.
//! - [`eyedropper`]: pick a color from the source image into a tool or the selection.

pub mod crop;
pub mod draw;
pub mod eyedropper;
pub mod hide;
pub mod number;
pub mod select;
pub mod text;

use serde::de::DeserializeOwned;
use serde_json::json;

use crate::tool::{Command, Context, Tool, ToolCx, ToolId};

pub use crop::{Crop, CropOptions};
pub use draw::{Draw, DrawKind};
pub use eyedropper::{Eyedropper, EyedropperOptions};
pub use hide::Hide;
pub use number::Number;
pub use select::Select;
pub use text::TextTool;

/// Builds the tool for `id`: pass it to [`Controller::new`](crate::Controller::new).
pub fn factory(id: ToolId) -> Box<dyn Tool> {
    match id {
        ToolId::Select => Box::new(Select::default()),
        ToolId::Text => Box::new(TextTool::default()),
        ToolId::Number => Box::new(Number::default()),
        ToolId::Hide => Box::new(Hide::default()),
        ToolId::Crop => Box::new(Crop::default()),
        ToolId::Eyedropper => Box::new(Eyedropper::default()),
        _ => match DrawKind::of(id) {
            Some(kind) => Box::new(Draw::new(kind)),
            None => crate::tool::idle(id),
        },
    }
}

/// The context's style (or a tool's options) parsed as `T`, if it parses.
pub(crate) fn parse_style<T: DeserializeOwned>(ctx: &Context<'_>) -> Option<T> {
    ctx.style
        .and_then(|v| serde_json::from_value(v.clone()).ok())
}

/// The size one wheel turn of `dy` steps makes from `size`: scaled by
/// [`draw::WHEEL_FACTOR`] per step (positive `dy` grows it), rounded to whole pixels, at
/// least one pixel of change, and kept within `min..=max`.
pub fn wheel_size(size: f64, dy: f64, min: f64, max: f64) -> f64 {
    wheel_step(size, dy, 1.0, (min, max))
}

/// `value` scaled by [`draw::WHEEL_FACTOR`] per wheel step in `dy`, rounded to multiples of
/// `unit` (a power of two), moved at least one `unit`, and kept within `min..=max`.
pub(crate) fn wheel_step(value: f64, dy: f64, unit: f64, (min, max): (f64, f64)) -> f64 {
    let scaled = (value * draw::WHEEL_FACTOR.powf(dy) / unit).round() * unit;
    let v = if scaled == value {
        value + unit * dy.signum()
    } else {
        scaled
    };
    if v.is_nan() {
        return value;
    }
    v.clamp(min, max)
}

/// A wheel turn of `dy` on a tool whose style's `field` is `current`: sends
/// `snap.tool.style.set` with the [`wheel_step`] value when it changes. False only for a turn
/// of zero, which the tool leaves alone.
pub(crate) fn wheel_style(
    cx: &mut ToolCx<'_, '_>,
    tool: ToolId,
    field: &str,
    current: f64,
    dy: f64,
    unit: f64,
    range: (f64, f64),
) -> bool {
    if dy == 0.0 {
        return false;
    }
    let next = wheel_step(current, dy, unit, range);
    if dy.is_finite() && next != current {
        cx.emit(Command::new(
            "snap.tool.style.set",
            json!({ "tool": tool.as_str(), "style": { field: next } }),
        ));
    }
    true
}
