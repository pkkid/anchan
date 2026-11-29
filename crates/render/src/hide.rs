//! Hides: blur, pixelate and redact.
//!
//! A stub until M3.9 (#86) adds the variants. [`Hide`] has none yet, so no hide can be built
//! and [`draw`] has nothing to do.
//!
//! The contract for the filled module: geometry is in source pixels and goes through
//! [`DrawCtx::to_output`]. A hide samples the source pixels under it at render time from
//! [`DrawCtx::source`] (the whole source, premultiplied), so it is always live and never
//! reveals what a redact covers.

use shade_core::Error;
use tiny_skia::PixmapMut;

use crate::pipeline::DrawCtx;

/// A blur, pixelate or redact annotation.
#[derive(Debug, Clone, PartialEq)]
pub enum Hide {}

/// Draws `hide` onto `out`.
pub fn draw(out: &mut PixmapMut<'_>, hide: &Hide, ctx: &mut DrawCtx<'_>) -> Result<(), Error> {
    let _ = (out, ctx);
    match *hide {}
}
