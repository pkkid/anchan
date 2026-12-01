//! The CPU renderer that turns a Snap document into RGBA for export, clipboard, CLI and thumbnails.
#![forbid(unsafe_code)]

pub mod annot_text;
pub mod codec;
pub mod fonts;
pub mod frame;
pub mod hide;
pub mod pipeline;
mod raster;
pub mod shapes;
pub mod text;

pub use codec::Format;
pub use pipeline::{Item, Renderer, Scene};
/// The premultiplied pixmap renders draw into.
pub use tiny_skia::Pixmap;
