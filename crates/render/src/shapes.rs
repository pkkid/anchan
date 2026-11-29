//! Strokes and shapes: pen, highlighter, line, arrow, rectangle and oval.
//!
//! A stub until M3.7 (#84) adds the variants. [`Shape`] has none yet, so no shape can be built
//! and [`draw`] has nothing to do.
//!
//! The contract for the filled module: geometry is in source pixels and goes through
//! [`DrawCtx::to_output`]; widths scale by [`DrawCtx::scale`]. The arrow must follow the same
//! path the editor hit-tests (`shade_canvas::hit::arrow_path`). `render` sits below `canvas`,
//! so that path function moves down into `render` (or `core`) and `canvas` calls it from there.

use shade_core::Error;
use tiny_skia::PixmapMut;

use crate::pipeline::DrawCtx;

/// A stroke or shape annotation.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {}

/// Draws `shape` onto `out`.
pub fn draw(out: &mut PixmapMut<'_>, shape: &Shape, ctx: &mut DrawCtx<'_>) -> Result<(), Error> {
    let _ = (out, ctx);
    match *shape {}
}
