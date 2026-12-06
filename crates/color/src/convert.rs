//! Conversions between sRGB ([`Color`]) and the other color models, all in f64.
//!
//! Each model is a plain value type with public fields. `From<Color>` converts sRGB into the
//! model, and `to_color(alpha)` converts back. Converting back clamps every sRGB channel to
//! `0.0..=1.0` and fails only on NaN, like [`Color::new`]. Alpha is not part of any model, so
//! it is passed through.
//!
//! Units and ranges:
//!
//! | Model | Channels |
//! |---|---|
//! | [`LinearRgb`] | `r`, `g`, `b`, linear light, `0.0..=1.0` inside the sRGB gamut |
//! | [`Hsl`] | `h` degrees `0.0..360.0`, `s` and `l` in `0.0..=1.0` |
//! | [`Hsv`] | `h` degrees `0.0..360.0`, `s` and `v` in `0.0..=1.0` |
//! | [`Cmyk`] | `c`, `m`, `y`, `k` in `0.0..=1.0` (naive, no ICC profile) |
//! | [`Oklab`] | `l` in `0.0..=1.0`, `a` and `b` roughly `-0.4..=0.4` |
//! | [`Oklch`] | `l` in `0.0..=1.0`, `c` from `0.0` (about `0.37` at the sRGB edge), `h` degrees |
//!
//! A color without hue (gray, black, white) converts to hue `0`. Keeping a hue the user chose
//! through zero saturation is the job of [`crate::edit`], which stores the model's own values.
//!
//! [`Oklch::to_color`] clips each channel. Use [`crate::gamut::map_oklch`] to bring an
//! out-of-gamut OKLCH color into sRGB while keeping its lightness and hue.

use anchan_core::{Color, ValueError};

/// Chroma below this has no meaningful hue, so it reports hue `0`.
///
/// Grays come out of the OKLab matrices with chroma around 1e-16, which would give a random
/// hue. The threshold sits far below anything visible.
pub const ACHROMATIC: f64 = 1e-10;

/// Brings any finite angle in degrees into `0.0..360.0`.
pub fn wrap_hue(h: f64) -> f64 {
    let h = h.rem_euclid(360.0);
    // rem_euclid can round a tiny negative angle up to exactly 360.
    if h >= 360.0 { 0.0 } else { h + 0.0 }
}

/// A hue wrapped into `0.0..360.0`; an infinite hue has no angle and reads as `0`.
fn finite_hue(h: f64) -> f64 {
    if h.is_finite() { wrap_hue(h) } else { 0.0 }
}

/// Fails on NaN so a model value never turns silently into a clamped channel.
fn check(values: &[f64]) -> Result<(), ValueError> {
    if values.iter().any(|v| v.is_nan()) {
        Err(ValueError::NotFinite)
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Linear sRGB
// ---------------------------------------------------------------------------------------------

/// Where the sRGB transfer curve switches from the linear piece to the power piece.
///
/// The standard quotes 0.04045, but at that point the two pieces miss each other by about
/// 2.3e-9 in linear light, and a value nudged across the gap by rounding comes back 3e-8
/// off. This is the point where the pieces actually meet, so the curve and its inverse are
/// continuous. The two knees differ by less than 1e-8 in output.
pub const SRGB_KNEE: f64 = 0.040_448_236_277_107_4;
/// The same point in linear light.
const LINEAR_KNEE: f64 = SRGB_KNEE / 12.92;

/// Decodes one gamma-encoded sRGB channel to linear light. Negative values mirror, so
/// out-of-gamut values from OKLab survive the trip.
pub fn srgb_to_linear(v: f64) -> f64 {
    let a = v.abs();
    let lin = if a <= SRGB_KNEE {
        a / 12.92
    } else {
        ((a + 0.055) / 1.055).powf(2.4)
    };
    lin.copysign(v)
}

/// Encodes one linear-light channel to gamma-encoded sRGB, mirroring negative values.
pub fn linear_to_srgb(v: f64) -> f64 {
    let a = v.abs();
    let enc = if a <= LINEAR_KNEE {
        a * 12.92
    } else {
        1.055 * a.powf(1.0 / 2.4) - 0.055
    };
    enc.copysign(v)
}

/// Linear-light sRGB. Values outside `0.0..=1.0` are out of the sRGB gamut.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinearRgb {
    /// Red, linear light.
    pub r: f64,
    /// Green, linear light.
    pub g: f64,
    /// Blue, linear light.
    pub b: f64,
}

impl From<Color> for LinearRgb {
    fn from(c: Color) -> Self {
        LinearRgb {
            r: srgb_to_linear(c.r()),
            g: srgb_to_linear(c.g()),
            b: srgb_to_linear(c.b()),
        }
    }
}

impl LinearRgb {
    /// Encodes to sRGB, clipping each channel to the gamut.
    pub fn to_color(self, alpha: f64) -> Result<Color, ValueError> {
        check(&[self.r, self.g, self.b])?;
        Color::new(
            linear_to_srgb(self.r),
            linear_to_srgb(self.g),
            linear_to_srgb(self.b),
            alpha,
        )
    }

    /// True when every channel lies in `0.0..=1.0`, give or take `eps` times the largest
    /// channel. Scaling the slack keeps it to rounding: near black, where every channel is
    /// tiny, a fixed slack would let real negative channels through.
    pub fn in_gamut(self, eps: f64) -> bool {
        let v = [self.r, self.g, self.b];
        let slack = eps * v.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
        slack.is_finite() && v.iter().all(|x| (-slack..=1.0 + slack).contains(x))
    }
}

// ---------------------------------------------------------------------------------------------
// HSL and HSV
// ---------------------------------------------------------------------------------------------

/// The hue of an sRGB color in degrees, and its max and min channels.
fn hue_max_min(c: Color) -> (f64, f64, f64) {
    let (r, g, b) = (c.r(), c.g(), c.b());
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (wrap_hue(h), max, min)
}

/// Hue, saturation and lightness.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsl {
    /// Hue in degrees, `0.0..360.0`.
    pub h: f64,
    /// Saturation, `0.0..=1.0`.
    pub s: f64,
    /// Lightness, `0.0..=1.0`.
    pub l: f64,
}

impl From<Color> for Hsl {
    fn from(c: Color) -> Self {
        let (h, max, min) = hue_max_min(c);
        let l = (max + min) / 2.0;
        let d = max - min;
        let denom = 1.0 - (2.0 * l - 1.0).abs();
        let s = if d <= 0.0 || denom <= 0.0 {
            0.0
        } else {
            (d / denom).min(1.0)
        };
        Hsl { h, s, l }
    }
}

impl Hsl {
    /// Converts to sRGB. Hue wraps; saturation and lightness clamp to `0.0..=1.0`.
    pub fn to_color(self, alpha: f64) -> Result<Color, ValueError> {
        check(&[self.h, self.s, self.l])?;
        let h = finite_hue(self.h);
        let s = self.s.clamp(0.0, 1.0);
        let l = self.l.clamp(0.0, 1.0);
        let a = s * l.min(1.0 - l);
        let f = |n: f64| {
            let k = (n + h / 30.0).rem_euclid(12.0);
            l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
        };
        Color::new(f(0.0), f(8.0), f(4.0), alpha)
    }
}

/// Hue, saturation and value (also called HSB).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsv {
    /// Hue in degrees, `0.0..360.0`.
    pub h: f64,
    /// Saturation, `0.0..=1.0`.
    pub s: f64,
    /// Value (brightness), `0.0..=1.0`.
    pub v: f64,
}

impl From<Color> for Hsv {
    fn from(c: Color) -> Self {
        let (h, max, min) = hue_max_min(c);
        let s = if max <= 0.0 { 0.0 } else { (max - min) / max };
        Hsv { h, s, v: max }
    }
}

impl Hsv {
    /// Converts to sRGB. Hue wraps; saturation and value clamp to `0.0..=1.0`.
    pub fn to_color(self, alpha: f64) -> Result<Color, ValueError> {
        check(&[self.h, self.s, self.v])?;
        let h = finite_hue(self.h);
        let s = self.s.clamp(0.0, 1.0);
        let v = self.v.clamp(0.0, 1.0);
        let f = |n: f64| {
            let k = (n + h / 60.0).rem_euclid(6.0);
            v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
        };
        Color::new(f(5.0), f(3.0), f(1.0), alpha)
    }
}

// ---------------------------------------------------------------------------------------------
// CMYK
// ---------------------------------------------------------------------------------------------

/// Naive device CMYK: the plain formula, no ICC profile or ink limits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cmyk {
    /// Cyan, `0.0..=1.0`.
    pub c: f64,
    /// Magenta, `0.0..=1.0`.
    pub m: f64,
    /// Yellow, `0.0..=1.0`.
    pub y: f64,
    /// Black (key), `0.0..=1.0`.
    pub k: f64,
}

impl From<Color> for Cmyk {
    fn from(col: Color) -> Self {
        let max = col.r().max(col.g()).max(col.b());
        let k = 1.0 - max;
        if max <= 0.0 {
            return Cmyk {
                c: 0.0,
                m: 0.0,
                y: 0.0,
                k: 1.0,
            };
        }
        let ink = |v: f64| ((max - v) / max).clamp(0.0, 1.0);
        Cmyk {
            c: ink(col.r()),
            m: ink(col.g()),
            y: ink(col.b()),
            k,
        }
    }
}

impl Cmyk {
    /// Converts to sRGB. Every channel clamps to `0.0..=1.0`.
    pub fn to_color(self, alpha: f64) -> Result<Color, ValueError> {
        check(&[self.c, self.m, self.y, self.k])?;
        let k = self.k.clamp(0.0, 1.0);
        let f = |v: f64| (1.0 - v.clamp(0.0, 1.0)) * (1.0 - k);
        Color::new(f(self.c), f(self.m), f(self.y), alpha)
    }
}

// ---------------------------------------------------------------------------------------------
// OKLab and OKLCH
// ---------------------------------------------------------------------------------------------

type Mat3 = [[f64; 3]; 3];

/// Linear sRGB to LMS cone response, from CSS Color 4 (Ottosson's matrix computed in full
/// f64 precision, so white maps to equal LMS).
const RGB_TO_LMS: Mat3 = [
    [0.4122214694707629, 0.5363325372617349, 0.0514459932675022],
    [0.2119034958178251, 0.6806995506452344, 0.1073969535369406],
    [0.0883024591900564, 0.2817188391361215, 0.6299787016738222],
];

/// Cube-rooted LMS to OKLab, from CSS Color 4.
const LMS_TO_OKLAB: Mat3 = [
    [0.210454268309314, 0.7936177747023054, -0.0040720430116193],
    [1.9779985324311684, -2.42859224204858, 0.450593709617411],
    [0.0259040424655478, 0.7827717124575296, -0.8086757549230774],
];

/// The inverses are computed from the forward matrices at compile time, so a round trip only
/// loses the rounding of the arithmetic itself.
const LMS_TO_RGB: Mat3 = invert(RGB_TO_LMS);
const OKLAB_TO_LMS: Mat3 = invert(LMS_TO_OKLAB);

const fn invert(m: Mat3) -> Mat3 {
    let [[a, b, c], [d, e, f], [g, h, i]] = m;
    let co = [
        [e * i - f * h, c * h - b * i, b * f - c * e],
        [f * g - d * i, a * i - c * g, c * d - a * f],
        [d * h - e * g, b * g - a * h, a * e - b * d],
    ];
    let det = a * co[0][0] + b * co[1][0] + c * co[2][0];
    let mut out = [[0.0; 3]; 3];
    let mut r = 0;
    while r < 3 {
        let mut k = 0;
        while k < 3 {
            out[r][k] = co[r][k] / det;
            k += 1;
        }
        r += 1;
    }
    out
}

fn apply(m: &Mat3, v: [f64; 3]) -> [f64; 3] {
    let row = |r: &[f64; 3]| r[0] * v[0] + r[1] * v[1] + r[2] * v[2];
    [row(&m[0]), row(&m[1]), row(&m[2])]
}

/// OKLab, a perceptual model: `l` is lightness, `a` green to red, `b` blue to yellow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklab {
    /// Lightness, `0.0..=1.0`.
    pub l: f64,
    /// Green (negative) to red (positive).
    pub a: f64,
    /// Blue (negative) to yellow (positive).
    pub b: f64,
}

impl From<LinearRgb> for Oklab {
    fn from(c: LinearRgb) -> Self {
        let lms = apply(&RGB_TO_LMS, [c.r, c.g, c.b]).map(f64::cbrt);
        let [l, a, b] = apply(&LMS_TO_OKLAB, lms);
        Oklab { l, a, b }
    }
}

impl From<Color> for Oklab {
    fn from(c: Color) -> Self {
        Oklab::from(LinearRgb::from(c))
    }
}

impl Oklab {
    /// The linear sRGB value, which may lie outside the gamut.
    pub fn to_linear(self) -> LinearRgb {
        let lms = apply(&OKLAB_TO_LMS, [self.l, self.a, self.b]).map(|v| v * v * v);
        let [r, g, b] = apply(&LMS_TO_RGB, lms);
        LinearRgb { r, g, b }
    }

    /// Converts to sRGB, clipping each channel to the gamut.
    pub fn to_color(self, alpha: f64) -> Result<Color, ValueError> {
        check(&[self.l, self.a, self.b])?;
        self.to_linear().to_color(alpha)
    }
}

/// OKLCH, the polar form of OKLab: lightness, chroma and hue in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    /// Lightness, `0.0..=1.0`.
    pub l: f64,
    /// Chroma, from `0.0`.
    pub c: f64,
    /// Hue in degrees, `0.0..360.0`.
    pub h: f64,
}

impl From<Oklab> for Oklch {
    fn from(lab: Oklab) -> Self {
        let c = lab.a.hypot(lab.b);
        let h = if c < ACHROMATIC {
            0.0
        } else {
            wrap_hue(lab.b.atan2(lab.a).to_degrees())
        };
        Oklch { l: lab.l, c, h }
    }
}

impl From<Color> for Oklch {
    fn from(c: Color) -> Self {
        Oklch::from(Oklab::from(c))
    }
}

impl From<Oklch> for Oklab {
    fn from(lch: Oklch) -> Self {
        let (sin, cos) = lch.h.to_radians().sin_cos();
        Oklab {
            l: lch.l,
            a: lch.c * cos,
            b: lch.c * sin,
        }
    }
}

impl Oklch {
    /// Converts to sRGB, clipping each channel. See [`crate::gamut::map_oklch`] for gamut
    /// mapping that keeps lightness and hue.
    pub fn to_color(self, alpha: f64) -> Result<Color, ValueError> {
        check(&[self.l, self.c, self.h])?;
        Oklab::from(self).to_color(alpha)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_matrices_are_inverses() {
        for (m, inv) in [(RGB_TO_LMS, LMS_TO_RGB), (LMS_TO_OKLAB, OKLAB_TO_LMS)] {
            for (i, row) in m.iter().enumerate() {
                for j in 0..3 {
                    let dot: f64 = row.iter().zip(&inv).map(|(a, r)| a * r[j]).sum();
                    let want = if i == j { 1.0 } else { 0.0 };
                    assert!((dot - want).abs() < 1e-14, "[{i}][{j}] = {dot}");
                }
            }
        }
    }

    #[test]
    fn transfer_curve_is_continuous_at_the_knee() {
        let power = ((SRGB_KNEE + 0.055) / 1.055).powf(2.4);
        assert!((power - SRGB_KNEE / 12.92).abs() < 1e-17);
        for v in [SRGB_KNEE - 1e-12, SRGB_KNEE, SRGB_KNEE + 1e-12, 0.04045] {
            assert!((linear_to_srgb(srgb_to_linear(v)) - v).abs() < 1e-15);
            // A rounding nudge across the knee must not jump.
            for lin in [
                srgb_to_linear(v) * (1.0 + 1e-15),
                srgb_to_linear(v) * (1.0 - 1e-15),
            ] {
                assert!((linear_to_srgb(lin) - v).abs() < 1e-14);
            }
        }
        assert_eq!(srgb_to_linear(-0.5), -srgb_to_linear(0.5));
        let inf = LinearRgb {
            r: f64::INFINITY,
            g: 0.0,
            b: 0.0,
        };
        assert!(!inf.in_gamut(1e-10));
    }

    #[test]
    fn wrap_hue_lands_in_range() {
        assert_eq!(wrap_hue(360.0), 0.0);
        assert_eq!(wrap_hue(-1e-300), 0.0);
        assert_eq!(wrap_hue(-90.0), 270.0);
        assert_eq!(wrap_hue(725.0), 5.0);
        assert!(wrap_hue(-0.0).is_sign_positive());
    }

    #[test]
    fn nan_fails_and_infinity_clamps() {
        let nan = f64::NAN;
        let hsl = |h, s, l| Hsl { h, s, l };
        let results = [
            hsl(nan, 0.5, 0.5).to_color(1.0),
            Hsv {
                h: 0.0,
                s: nan,
                v: 0.5,
            }
            .to_color(1.0),
            Cmyk {
                c: 0.0,
                m: 0.0,
                y: 0.0,
                k: nan,
            }
            .to_color(1.0),
            Oklch {
                l: 0.5,
                c: 0.1,
                h: nan,
            }
            .to_color(1.0),
            hsl(0.0, 0.5, 0.5).to_color(nan),
        ];
        for (i, result) in results.into_iter().enumerate() {
            assert_eq!(result, Err(ValueError::NotFinite), "case {i}");
        }
        let inf = f64::INFINITY;
        assert_eq!(hsl(inf, inf, inf).to_color(1.0), Ok(Color::WHITE));
    }
}
