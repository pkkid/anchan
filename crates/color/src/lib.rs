//! Color conversions, parsing, formatting, names, contrast and palette file formats.
//!
//! Colors are stored as [`shade_core::Color`] (f64 sRGB plus alpha) and converted to other
//! models on demand:
//!
//! - [`convert`]: sRGB to and from linear sRGB, HSL, HSV, CMYK, OKLab and OKLCH.
//! - [`edit`]: [`ModelColor`], which keeps one model's own values so edits never drift and
//!   a hue survives zero saturation.
//! - [`gamut`]: OKLCH to sRGB gamut mapping with an in-gamut flag.
#![forbid(unsafe_code)]

pub mod convert;
pub mod edit;
pub mod gamut;

pub use convert::{Cmyk, Hsl, Hsv, LinearRgb, Oklab, Oklch};
pub use edit::{Channel, Model, ModelColor};
pub use gamut::{Mapped, map_oklch};
