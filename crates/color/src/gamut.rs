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

/// Even steps along the chroma ray when looking for gamut edges.
const SAMPLES: u32 = 512;

/// Bisection steps per edge. Each halves the interval, so 60 steps reach f64 resolution.
const STEPS: u32 = 60;

/// An sRGB color produced from an OKLCH value, and whether that value fit without change.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mapped {
    /// The sRGB color, always valid.
    pub color: Color,
    /// True when the input was inside the sRGB gamut (within [`GAMUT_EPS`] of the largest
    /// channel).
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
    let ray = Ray(Oklch { l, ..lch });
    if c <= MAX_CHROMA && ray.fits(c) {
        return Ok(Mapped {
            color: ray.at(c).to_color(alpha)?,
            in_gamut: light_ok,
        });
    }
    let best = ray.max_fitting(c.min(MAX_CHROMA));
    Ok(Mapped {
        color: ray.at(best).to_color(alpha)?,
        in_gamut: false,
    })
}

/// The colors with one lightness and hue, by chroma.
struct Ray(Oklch);

impl Ray {
    fn channels(&self, c: f64) -> [f64; 3] {
        let lin = self.at(c);
        [lin.r, lin.g, lin.b]
    }

    fn at(&self, c: f64) -> crate::convert::LinearRgb {
        Oklab::from(Oklch { c, ..self.0 }).to_linear()
    }

    fn fits(&self, c: f64) -> bool {
        self.at(c).in_gamut(GAMUT_EPS)
    }

    /// The largest chroma in `0..=top` that fits.
    ///
    /// Each linear channel is a cubic in chroma, so the in-gamut part of the ray is not
    /// always one interval: on the hue of a primary it leaves sRGB and touches back at the
    /// primary itself (pure blue's red channel dips to about -7e-4 just below it). So this
    /// finds every point where a channel crosses 0 or 1 and keeps the largest that fits,
    /// rather than bisecting once from zero. Chroma zero is a gray, which always fits.
    fn max_fitting(&self, top: f64) -> f64 {
        let mut best = 0.0_f64;
        let mut prev = (0.0, self.channels(0.0));
        for i in 1..=SAMPLES {
            let c = top * f64::from(i) / f64::from(SAMPLES);
            let cur = self.channels(c);
            for ch in 0..3 {
                for edge in [0.0, 1.0] {
                    let side = |v: [f64; 3]| v[ch] > edge;
                    if side(prev.1) != side(cur) {
                        let root = self.crossing(prev.0, c, |v| side(v) == side(prev.1));
                        if self.fits(root) {
                            best = best.max(root);
                        }
                    }
                }
            }
            if self.fits(c) {
                best = best.max(c);
            }
            prev = (c, cur);
        }
        best
    }

    /// Bisects `lo..hi` for where `same_as_lo` turns false, returning the side that fits
    /// best: whichever end lies within the gamut tolerance.
    fn crossing(&self, mut lo: f64, mut hi: f64, same_as_lo: impl Fn([f64; 3]) -> bool) -> f64 {
        for _ in 0..STEPS {
            let mid = (lo + hi) / 2.0;
            if same_as_lo(self.channels(mid)) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        if self.fits(hi) { hi } else { lo }
    }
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
