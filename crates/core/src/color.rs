//! The color value every crate passes around: f64 sRGB plus alpha.
//!
//! Channels are gamma-encoded sRGB in `0.0..=1.0`, alpha is straight (not premultiplied) in
//! `0.0..=1.0`. Constructors clamp out-of-range channels (infinities clamp to the nearest end)
//! and reject NaN, so a [`Color`] is always valid. Conversions to other models, parsing and
//! formatting live in the `color` crate.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::ValueError;

fn channel(v: f64) -> Result<f64, ValueError> {
    if v.is_nan() {
        Err(ValueError::NotFinite)
    } else {
        // Clamping also maps -0.0 to a plain zero for stable equality and output.
        Ok(v.clamp(0.0, 1.0) + 0.0)
    }
}

/// An sRGB color with alpha, each channel in `0.0..=1.0`.
///
/// Serializes as `{"r": 1.0, "g": 0.5, "b": 0.0, "a": 1.0}`. Deserializing clamps and
/// rejects NaN like [`Color::new`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "RawColor", deny_unknown_fields)]
pub struct Color {
    r: f64,
    g: f64,
    b: f64,
    a: f64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "Color")]
struct RawColor {
    r: f64,
    g: f64,
    b: f64,
    a: f64,
}

impl TryFrom<RawColor> for Color {
    type Error = ValueError;
    fn try_from(raw: RawColor) -> Result<Self, ValueError> {
        Color::new(raw.r, raw.g, raw.b, raw.a)
    }
}

impl Color {
    /// Opaque black.
    pub const BLACK: Color = Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    /// Opaque white.
    pub const WHITE: Color = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    /// Fully transparent black.
    pub const TRANSPARENT: Color = Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };

    /// A color from sRGB channels and alpha. Values are clamped to `0.0..=1.0`; NaN fails.
    pub fn new(r: f64, g: f64, b: f64, a: f64) -> Result<Self, ValueError> {
        Ok(Color {
            r: channel(r)?,
            g: channel(g)?,
            b: channel(b)?,
            a: channel(a)?,
        })
    }

    /// An opaque color from sRGB channels, clamped like [`Color::new`].
    pub fn rgb(r: f64, g: f64, b: f64) -> Result<Self, ValueError> {
        Color::new(r, g, b, 1.0)
    }

    /// A color from 8-bit channels. Never fails.
    pub fn from_rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        let c = |v: u8| f64::from(v) / 255.0;
        Color {
            r: c(r),
            g: c(g),
            b: c(b),
            a: c(a),
        }
    }

    /// The nearest 8-bit channels, `[r, g, b, a]`.
    pub fn to_rgba8(self) -> [u8; 4] {
        // Channels are in 0..=1, so the rounded value is in 0..=255 and the cast is exact.
        let c = |v: f64| (v * 255.0).round() as u8;
        [c(self.r), c(self.g), c(self.b), c(self.a)]
    }

    /// The same color with a new alpha, clamped like [`Color::new`].
    pub fn with_alpha(self, a: f64) -> Result<Self, ValueError> {
        Ok(Color {
            a: channel(a)?,
            ..self
        })
    }

    /// Red channel.
    pub fn r(self) -> f64 {
        self.r
    }

    /// Green channel.
    pub fn g(self) -> f64 {
        self.g
    }

    /// Blue channel.
    pub fn b(self) -> f64 {
        self.b
    }

    /// Alpha (straight, 1.0 is opaque).
    pub fn a(self) -> f64 {
        self.a
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nan_is_rejected_in_every_channel() {
        for i in 0..4 {
            let mut v = [0.5; 4];
            v[i] = f64::NAN;
            assert_eq!(
                Color::new(v[0], v[1], v[2], v[3]),
                Err(ValueError::NotFinite)
            );
        }
        assert!(Color::BLACK.with_alpha(f64::NAN).is_err());
    }

    #[test]
    fn hostile_values_clamp() {
        let c = Color::new(f64::INFINITY, f64::NEG_INFINITY, 1e300, -f64::MAX).unwrap();
        assert_eq!((c.r(), c.g(), c.b(), c.a()), (1.0, 0.0, 1.0, 0.0));
        let c = Color::new(-0.0, 2.0, -1.0, f64::MIN_POSITIVE).unwrap();
        assert!(c.r().is_sign_positive());
        assert_eq!(c.to_rgba8(), [0, 255, 0, 0]);
    }

    #[test]
    fn rgba8_round_trips() {
        for v in [0u8, 1, 127, 128, 254, 255] {
            let c = Color::from_rgba8(v, 255 - v, v, 255);
            assert_eq!(c.to_rgba8(), [v, 255 - v, v, 255]);
        }
        assert_eq!(Color::WHITE.to_rgba8(), [255; 4]);
        assert_eq!(Color::TRANSPARENT.to_rgba8(), [0; 4]);
    }

    #[test]
    fn serde_clamps_and_validates() {
        let c = Color::rgb(1.0, 0.5, 0.0).unwrap();
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(json, r#"{"r":1.0,"g":0.5,"b":0.0,"a":1.0}"#);
        assert_eq!(serde_json::from_str::<Color>(&json).unwrap(), c);

        let loud: Color = serde_json::from_str(r#"{"r":9,"g":-9,"b":1e300,"a":0.5}"#).unwrap();
        assert_eq!(loud, Color::new(1.0, 0.0, 1.0, 0.5).unwrap());
        assert!(serde_json::from_str::<Color>(r#"{"r":1,"g":1,"b":1}"#).is_err());
        assert!(serde_json::from_str::<Color>(r#"{"r":1,"g":1,"b":1,"a":1,"x":0}"#).is_err());
    }
}
