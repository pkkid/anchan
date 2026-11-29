//! Text annotations and number badges.
//!
//! A stub until M3.8 (#85) adds the variants. [`Text`] has none yet, so no text annotation can
//! be built and [`draw`] has nothing to do.
//!
//! The contract for the filled module: geometry is in source pixels and goes through
//! [`DrawCtx::to_output`]; font sizes scale by [`DrawCtx::scale`]. Text is laid out and drawn
//! with the shared [`DrawCtx::text`] engine ([`crate::text`]).

use shade_core::Error;
use tiny_skia::PixmapMut;

use crate::pipeline::DrawCtx;

/// A text annotation or number badge.
#[derive(Debug, Clone, PartialEq)]
pub enum Text {}

/// Draws `text` onto `out`.
pub fn draw(out: &mut PixmapMut<'_>, text: &Text, ctx: &mut DrawCtx<'_>) -> Result<(), Error> {
    let _ = (out, ctx);
    match *text {}
}
