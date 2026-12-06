//! Shared ids, geometry (f64, physical px plus scale factor), arrow paths, the color and RGBA
//! image types, a testable clock and errors.
//!
//! This is the vocabulary every other Anchan crate builds on. It has no I/O and no platform
//! code; [`RgbaImage`] decodes and encodes PNG in memory only. Every value type checks its
//! input when built or deserialized, so NaN, infinities and absurd magnitudes are rejected (or,
//! for color channels, clamped) at the edge.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod app;
pub mod arrow;
pub mod clock;
pub mod color;
pub mod error;
pub mod geometry;
pub mod ids;
pub mod image;
pub mod testing;

pub use clock::{Clock, ManualClock, SystemClock};
pub use color::Color;
pub use error::{Error, ErrorCode, Result, ValueError};
pub use geometry::{PixelRect, Point, Rect, ScaleFactor, Size};
pub use ids::{AnnotationId, ColorEntryId, PaletteId};
pub use image::RgbaImage;
