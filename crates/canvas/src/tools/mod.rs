//! The Snap tools themselves, and [`factory`], which builds them for the
//! [`Controller`](crate::Controller).
//!
//! - [`select`]: click, Ctrl-click, drag box, move, resize from handles.
//! - [`draw`]: pen, highlighter, line, arrow, rectangle and oval.
//!
//! Tools that are not built yet (text, number, hide, crop, eyedropper) are
//! [`Idle`](crate::tool::Idle).

pub mod draw;
pub mod select;

use crate::tool::{Tool, ToolId, idle};

pub use draw::{Draw, DrawKind};
pub use select::Select;

/// Builds the tool for `id`: pass it to [`Controller::new`](crate::Controller::new).
pub fn factory(id: ToolId) -> Box<dyn Tool> {
    if id == ToolId::Select {
        return Box::new(Select::default());
    }
    match DrawKind::of(id) {
        Some(kind) => Box::new(Draw::new(kind)),
        None => idle(id),
    }
}
