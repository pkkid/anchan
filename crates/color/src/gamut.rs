//! Bringing OKLCH colors into the sRGB gamut.
//!
//! OKLCH can describe colors sRGB cannot show (a chroma of 0.3 at lightness 0.9, say). Plain
//! clipping of each channel shifts the hue. [`map_oklch`] instead keeps lightness and hue and
//! lowers chroma until the color fits, then reports whether the input was already in gamut so
//! the UI can flag it.

use shade_core::{Color, ValueError};

use crate::convert::{Oklab, Oklch};

/// How far outside `0.0..=1.0` a linear channel may sit and still count as in gamut. It only
/// absorbs rounding, so a color converted from sRGB always reads as in gamut.
pub const GAMUT_EPS: f64 = 1e-10;

/// Chroma above this is beyond any sRGB color (the most saturated is about 0.32), so the
/// search starts here for larger or infinite inputs.
const MAX_CHROMA: f64 = 0.5;

/// Bisection steps. Each halves the chroma interval, so 60 steps reach f64 resolution.
const STEPS: u32 = 60;

/// An sRGB color produced from an OKLCH value, and whether that value fit without change.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mapped {
    /// The sRGB color, always valid.
    pub color: Color,
    /// True when the input was inside the sRGB gamut (within [`GAMUT_EPS`]).
    pub in_gamut: bool,
}

/// Maps an OKLCH color into sRGB by reducing chroma, keeping lightness and hue.
///
/// Lightness clamps to `0.0..=1.0` (counted as out of gamut when it had to move), negative
/// chroma counts as zero, and the hue may be any finite angle. NaN in any channel, and an
/// infinite hue, fail.
pub fn map_oklch(lch: Oklch, alpha: f64) -> Result<Mapped, ValueError> {
    if lch.l.is_nan() || lch.c.is_nan() || !lch.h.is_finite() {
        return Err(ValueError::NotFinite);
    }
    let fits = |c: f64| {
        let lin = Oklab::from(Oklch { c, ..lch }).to_linear();
        lin.in_gamut(GAMUT_EPS).then_some(lin)
    };
    let l = lch.l.clamp(0.0, 1.0);
    let c = lch.c.max(0.0);
    let light_ok = (-GAMUT_EPS..=1.0 + GAMUT_EPS).contains(&lch.l);
    if l <= 0.0 || l >= 1.0 {
        let color = if l <= 0.0 { Color::BLACK } else { Color::WHITE };
        return Ok(Mapped {
            color: color.with_alpha(alpha)?,
            in_gamut: light_ok && c < GAMUT_EPS,
        });
    }
    let lch = Oklch { l, ..lch };
    if let Some(lin) = fits(c).filter(|_| c <= MAX_CHROMA) {
        return Ok(Mapped {
            color: lin.to_color(alpha)?,
            in_gamut: light_ok,
        });
    }
    // Chroma zero is a gray with lightness in 0..1, which always fits.
    let (mut lo, mut hi) = (0.0, c.min(MAX_CHROMA));
    for _ in 0..STEPS {
        let mid = (lo + hi) / 2.0;
        if fits(mid).is_some() {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let lin = Oklab::from(Oklch { c: lo, ..lch }).to_linear();
    Ok(Mapped {
        color: lin.to_color(alpha)?,
        in_gamut: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_of_lightness() {
        let white = map_oklch(
            Oklch {
                l: 1.0,
                c: 0.0,
                h: 0.0,
            },
            1.0,
        )
        .unwrap();
        assert_eq!(
            white,
            Mapped {
                color: Color::WHITE,
                in_gamut: true
            }
        );
        let over = map_oklch(
            Oklch {
                l: 1.5,
                c: 0.0,
                h: 0.0,
            },
            0.5,
        )
        .unwrap();
        assert_eq!(over.color, Color::new(1.0, 1.0, 1.0, 0.5).unwrap());
        assert!(!over.in_gamut);
        let black = map_oklch(
            Oklch {
                l: -1.0,
                c: 0.2,
                h: 30.0,
            },
            1.0,
        )
        .unwrap();
        assert_eq!(black.color, Color::BLACK);
        assert!(!black.in_gamut);
    }

    #[test]
    fn bad_values_fail() {
        for lch in [
            Oklch {
                l: f64::NAN,
                c: 0.1,
                h: 0.0,
            },
            Oklch {
                l: 0.5,
                c: f64::NAN,
                h: 0.0,
            },
            Oklch {
                l: 0.5,
                c: 0.1,
                h: f64::INFINITY,
            },
        ] {
            assert_eq!(map_oklch(lch, 1.0), Err(ValueError::NotFinite));
        }
        let wild = map_oklch(
            Oklch {
                l: 0.5,
                c: f64::INFINITY,
                h: 90.0,
            },
            1.0,
        )
        .unwrap();
        assert!(!wild.in_gamut);
    }
}
