//! The cursor readout: a line across the ruler at the pointer and a value box beside it.
//!
//! The value is the pointer position along the length in whole logical pixels, rounded down
//! and kept within `0..=`[`Ruler::max_value`]. The line spans the full thickness on the pixel
//! that [`Ruler::snap`] picks for that value, so it lines up with the ticks.
//!
//! The box holds `"<value> px"`. It sits [`GAP`] after the line ([`Side::After`]), and flips
//! before it ([`Side::Before`]) when it would cross the far end. On a ruler too short for
//! either it goes on the roomier side and hangs past that end, never over the line. Across the thickness it is centered.

use shade_core::{PixelRect, Rect, ValueError};

use crate::ticks::text_box;
use crate::{MAX_FONT_SIZE, MIN_FONT_SIZE, Orientation, Ruler, bounded};

/// The gap between the line and the box, in logical pixels.
pub const GAP: f64 = 6.0;
/// Padding inside the box on each end of the text, as a share of the font size.
pub const PADDING: f64 = 0.7;
/// The box height as a share of the font size.
pub const BOX_HEIGHT: f64 = 1.8;

/// Which side of the line the box sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// Toward the far end (right or down): the usual place.
    After,
    /// Toward the start (left or up): used near the far end.
    Before,
}

/// What to draw for the pointer.
#[derive(Debug, Clone, PartialEq)]
pub struct Readout {
    /// The value shown, in logical pixels.
    pub value: u32,
    /// The text in the box.
    pub text: String,
    /// The line across the ruler, in ruler-local physical pixels.
    pub line: PixelRect,
    /// The box, in ruler-local physical pixels; draw the text centered in it.
    pub rect: Rect,
    /// Which side of the line the box went.
    pub side: Side,
    /// The font size in physical pixels.
    pub font_size: f64,
}

/// The readout for a pointer at ruler-local logical `(x, y)`, with text at `font_size`
/// logical pixels.
///
/// A pointer past either end shows the nearest end. Fails with [`ValueError::NotFinite`] for
/// a NaN or infinite pointer, and with [`ValueError`] for a font size outside
/// [`MIN_FONT_SIZE`]..=[`MAX_FONT_SIZE`].
pub fn readout(ruler: &Ruler, x: f64, y: f64, font_size: f64) -> Result<Readout, ValueError> {
    if !x.is_finite() || !y.is_finite() {
        return Err(ValueError::NotFinite);
    }
    let font_size = bounded(font_size, MIN_FONT_SIZE, MAX_FONT_SIZE)?;
    let scale = ruler.scale().get();
    let max = ruler.max_value();
    let along = ruler.along(x, y).floor().clamp(0.0, f64::from(max));
    let value = crate::to_u32(along).min(max);

    let at = ruler.snap(f64::from(value));
    let width = ruler.line_width();
    let thickness = ruler.physical_thickness();
    let line = ruler.pixel_rect(at, 0, width, thickness);

    let text = format!("{value} px");
    let (text_w, _) = text_box(ruler, &text, font_size);
    let box_w = text_w + 2.0 * PADDING * font_size * scale;
    let box_h = BOX_HEIGHT * font_size * scale;
    let (along_len, across_len) = match ruler.orientation() {
        Orientation::Horizontal => (box_w, box_h),
        Orientation::Vertical => (box_h, box_w),
    };
    let length = f64::from(ruler.physical_length());
    let gap = GAP * scale;
    let after = f64::from(at + width) + gap;
    let before = f64::from(at) - gap - along_len;
    // Never over the line: on a ruler too short for either side, take the roomier side and
    // let the box hang past that end.
    let (start, side) = if after + along_len <= length {
        (after, Side::After)
    } else if before >= 0.0 || f64::from(at) > length - f64::from(at + width) {
        (before, Side::Before)
    } else {
        (after, Side::After)
    };
    let across = (f64::from(thickness) - across_len) / 2.0;
    let (bx, by, bw, bh) = ruler.turn(start, across, along_len, across_len);
    let rect = Rect::new(bx, by, bw, bh)?;

    Ok(Readout {
        value,
        text,
        line,
        rect,
        side,
        font_size: font_size * scale,
    })
}
