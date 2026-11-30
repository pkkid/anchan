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

use crate::tool::{Context, Tool, ToolId};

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
    let scaled = (size * draw::WHEEL_FACTOR.powf(dy)).round();
    let s = if scaled == size {
        size + dy.signum()
    } else {
        scaled
    };
    if s.is_nan() {
        return size;
    }
    s.clamp(min, max)
}

/// The value the wheel's `dy` makes of `current`, or `None` when it does not change.
pub(crate) fn wheel_change(current: f64, dy: f64, min: f64, max: f64) -> Option<f64> {
    if dy == 0.0 || !dy.is_finite() {
        return None;
    }
    let next = wheel_size(current, dy, min, max);
    (next != current).then_some(next)
}
