//! Tints and shades: a lightness ramp through one color, keeping its hue.
//!
//! [`tints_and_shades`] returns `steps` colors ordered lightest first. The input color sits
//! in the middle, unchanged: `steps / 2` tints above it and the rest as shades below. The
//! tints space OKLCH lightness evenly between the color and white, and the shades between the
//! color and black, with white and black themselves left out. Hue and chroma are kept and
//! each step is gamut mapped with [`map_oklch`], so chroma only drops where sRGB cannot hold
//! it (near white and black). Alpha is kept on every step.
//!
//! The Pick editor shows 11 steps ([`DEFAULT_STEPS`]): 5 tints, the color and 5 shades.

use anchan_core::{Color, ValueError};

use crate::convert::Oklch;
use crate::gamut::map_oklch;

/// The number of steps the Pick editor shows.
pub const DEFAULT_STEPS: usize = 11;

/// The most steps one ramp may have. More fails with [`ValueError::OutOfRange`] instead of
/// trying to allocate a huge list.
pub const MAX_STEPS: usize = 256;

/// `steps` colors from light to dark through `color`. See the module docs.
///
/// `steps == 0` gives an empty list and `steps == 1` gives just the color. Fails with
/// [`ValueError::OutOfRange`] above [`MAX_STEPS`].
pub fn tints_and_shades(color: Color, steps: usize) -> Result<Vec<Color>, ValueError> {
    if steps > MAX_STEPS {
        return Err(ValueError::OutOfRange);
    }
    if steps == 0 {
        return Ok(Vec::new());
    }
    let base = Oklch::from(color);
    let tints = steps / 2;
    let shades = steps - 1 - tints;
    let at = |l: f64| map_oklch(Oklch { l, ..base }, color.a()).map(|m| m.color);

    let mut out = Vec::with_capacity(steps);
    for k in (1..=tints).rev() {
        out.push(at(base.l + (1.0 - base.l) * fraction(k, tints))?);
    }
    out.push(color);
    for k in 1..=shades {
        out.push(at(base.l * (1.0 - fraction(k, shades)))?);
    }
    Ok(out)
}

/// `k / (n + 1)`, the k-th of `n` even stops strictly inside `0..1`.
fn fraction(k: usize, n: usize) -> f64 {
    k as f64 / (n as f64 + 1.0)
}
