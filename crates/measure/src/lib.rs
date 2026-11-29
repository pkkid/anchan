//! Ruler math: tick layout, scale factors and snapping on images.
//!
//! Everything here is a pure function of a [`Ruler`]: its orientation, its length and thickness
//! in logical pixels, and the display [`ScaleFactor`]. The ruler counts logical pixels (what
//! GNOME and the toolkit call px), and every mark is placed on the physical pixel grid so it
//! stays sharp at 1x, 1.5x or 2x.
//!
//! - [`Ruler`]: the checked geometry, with logical to physical conversion and snapping.
//! - [`ticks`]: the tick marks on both long edges and the value labels.
//! - [`readout`]: the cursor line and its value box, flipping near the ends.
//!
//! All output is in ruler-local physical pixels with the origin at the top-left corner of the
//! ruler. Values grow left to right on a horizontal ruler and top to bottom on a vertical one.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod readout;
pub mod ticks;

pub use readout::{Readout, Side, readout};
pub use ticks::{Edge, Label, Tick, TickKind, TickLayout, layout};

use shade_core::{PixelRect, ScaleFactor, ValueError};

/// Shortest ruler accepted, in logical pixels.
pub const MIN_LENGTH: f64 = 20.0;
/// Longest ruler accepted, in logical pixels. This bounds the tick count, so a hostile length
/// can never allocate a huge layout.
pub const MAX_LENGTH: f64 = 16_384.0;
/// Thinnest ruler accepted, in logical pixels.
pub const MIN_THICKNESS: f64 = 16.0;
/// Thickest ruler accepted, in logical pixels.
pub const MAX_THICKNESS: f64 = 200.0;
/// The default thickness, in logical pixels (docs/product.md §4).
pub const DEFAULT_THICKNESS: f64 = 40.0;
/// Smallest label font size accepted, in logical pixels.
pub const MIN_FONT_SIZE: f64 = 6.0;
/// Largest label font size accepted, in logical pixels.
pub const MAX_FONT_SIZE: f64 = 72.0;

/// Which way the ruler's length runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Orientation {
    /// Length runs left to right.
    #[default]
    Horizontal,
    /// Length runs top to bottom.
    Vertical,
}

impl Orientation {
    /// The other orientation, for rotate.
    pub fn rotated(self) -> Orientation {
        match self {
            Orientation::Horizontal => Orientation::Vertical,
            Orientation::Vertical => Orientation::Horizontal,
        }
    }
}

/// A ruler's checked geometry.
///
/// Length and thickness are logical pixels. Build it with [`Ruler::new`], which refuses NaN,
/// infinities and values outside [`MIN_LENGTH`]..=[`MAX_LENGTH`] and
/// [`MIN_THICKNESS`]..=[`MAX_THICKNESS`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ruler {
    orientation: Orientation,
    length: f64,
    thickness: f64,
    scale: ScaleFactor,
}

/// Checks that `v` is finite and in `min..=max`.
pub(crate) fn bounded(v: f64, min: f64, max: f64) -> Result<f64, ValueError> {
    if !v.is_finite() {
        Err(ValueError::NotFinite)
    } else if !(min..=max).contains(&v) {
        Err(ValueError::OutOfRange)
    } else {
        Ok(v)
    }
}

/// Converts a physical size that the bounds keep small to `u32`.
///
/// Every caller passes a value bounded by `MAX_LENGTH * ScaleFactor::MAX` (2^18) or less, so
/// the clamp never bites; it only keeps the cast well defined.
pub(crate) fn to_u32(v: f64) -> u32 {
    if v.is_finite() {
        v.clamp(0.0, f64::from(u32::MAX)) as u32
    } else {
        0
    }
}

impl Ruler {
    /// A ruler, if its length and thickness are finite and in range.
    pub fn new(
        orientation: Orientation,
        length: f64,
        thickness: f64,
        scale: ScaleFactor,
    ) -> Result<Ruler, ValueError> {
        Ok(Ruler {
            orientation,
            length: bounded(length, MIN_LENGTH, MAX_LENGTH)?,
            thickness: bounded(thickness, MIN_THICKNESS, MAX_THICKNESS)?,
            scale,
        })
    }

    /// Which way the length runs.
    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// The length in logical pixels.
    pub fn length(&self) -> f64 {
        self.length
    }

    /// The thickness in logical pixels.
    pub fn thickness(&self) -> f64 {
        self.thickness
    }

    /// The display scale factor.
    pub fn scale(&self) -> ScaleFactor {
        self.scale
    }

    /// The largest whole value on the ruler: the length rounded down.
    pub fn max_value(&self) -> u32 {
        to_u32(self.length.floor())
    }

    /// The length in physical pixels, rounded to the nearest pixel (at least 1).
    pub fn physical_length(&self) -> u32 {
        to_u32((self.length * self.scale.get()).round()).max(1)
    }

    /// The thickness in physical pixels, rounded to the nearest pixel (at least 1).
    pub fn physical_thickness(&self) -> u32 {
        to_u32((self.thickness * self.scale.get()).round()).max(1)
    }

    /// The ruler's size in physical pixels as `(width, height)`.
    pub fn physical_size(&self) -> (u32, u32) {
        match self.orientation {
            Orientation::Horizontal => (self.physical_length(), self.physical_thickness()),
            Orientation::Vertical => (self.physical_thickness(), self.physical_length()),
        }
    }

    /// The width of a one logical pixel line in physical pixels: the scale rounded down, at
    /// least 1, so lines never blur across two pixels.
    pub fn line_width(&self) -> u32 {
        to_u32(self.scale.get().floor()).max(1)
    }

    /// A logical size in physical pixels, rounded to the nearest pixel (at least 1).
    pub fn physical_size_of(&self, logical: f64) -> u32 {
        to_u32((logical * self.scale.get()).round()).max(1)
    }

    /// The physical pixel along the length where a mark for logical `value` starts.
    ///
    /// This is the physical pixel holding the logical position, kept inside the ruler so a
    /// line of [`Self::line_width`] still fits at the far end. The small epsilon keeps exact
    /// products such as `100 * 1.1` from rounding down a pixel.
    pub fn snap(&self, value: f64) -> u32 {
        let last = self.physical_length().saturating_sub(self.line_width());
        if !value.is_finite() {
            return 0;
        }
        let px = (value * self.scale.get() + 1e-6).floor();
        to_u32(px).min(last)
    }

    /// The pointer position along the length, in logical pixels, from a ruler-local logical
    /// point.
    pub fn along(&self, x: f64, y: f64) -> f64 {
        match self.orientation {
            Orientation::Horizontal => x,
            Orientation::Vertical => y,
        }
    }

    /// A rectangle given in along/across physical pixels, turned to x/y for this orientation.
    pub(crate) fn pixel_rect(
        &self,
        along: u32,
        across: u32,
        along_len: u32,
        across_len: u32,
    ) -> PixelRect {
        let (x, y, width, height) = match self.orientation {
            Orientation::Horizontal => (along, across, along_len, across_len),
            Orientation::Vertical => (across, along, across_len, along_len),
        };
        // Every coordinate is below 2^18 (MAX_LENGTH or MAX_THICKNESS times ScaleFactor::MAX).
        PixelRect {
            x: i32::try_from(x).unwrap_or(i32::MAX),
            y: i32::try_from(y).unwrap_or(i32::MAX),
            width,
            height,
        }
    }

    /// An along/across box in f64 physical pixels, turned to `(x, y, width, height)`.
    pub(crate) fn turn(
        &self,
        along: f64,
        across: f64,
        along_len: f64,
        across_len: f64,
    ) -> (f64, f64, f64, f64) {
        match self.orientation {
            Orientation::Horizontal => (along, across, along_len, across_len),
            Orientation::Vertical => (across, along, across_len, along_len),
        }
    }
}
