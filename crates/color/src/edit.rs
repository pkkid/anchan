//! Model-preserving edits: the values behind the Pick editor's sliders.
//!
//! A [`ModelColor`] stores the channels of one model, not just the resulting sRGB color.
//! Changing one channel never touches the others, so a hue survives zero saturation and
//! black, and repeated edits never drift. The sRGB [`Color`] is derived on demand.

use shade_core::{Color, ValueError};

use crate::convert::{Cmyk, Hsl, Hsv, Oklab, Oklch, wrap_hue};
use crate::gamut::map_oklch;

/// A color model the editor can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Model {
    /// Gamma-encoded sRGB.
    Rgb,
    Hsl,
    Hsv,
    Cmyk,
    Oklab,
    Oklch,
}

/// One channel of a model: its short name and slider range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Channel {
    /// Lower-case short name, such as `"h"` or `"c"`.
    pub name: &'static str,
    /// Smallest value.
    pub min: f64,
    /// Largest value (exclusive for a hue, which wraps).
    pub max: f64,
    /// A hue: values wrap around instead of clamping.
    pub wraps: bool,
}

const fn ch(name: &'static str, min: f64, max: f64) -> Channel {
    Channel {
        name,
        min,
        max,
        wraps: false,
    }
}

const HUE: Channel = Channel {
    name: "h",
    min: 0.0,
    max: 360.0,
    wraps: true,
};

/// Slider range of OKLab `a` and `b`, and OKLCH chroma. 0.4 covers all of sRGB and matches
/// the CSS percentage reference.
const OK_CHROMA: f64 = 0.4;

const RGB: [Channel; 3] = [ch("r", 0.0, 1.0), ch("g", 0.0, 1.0), ch("b", 0.0, 1.0)];
const HSL: [Channel; 3] = [HUE, ch("s", 0.0, 1.0), ch("l", 0.0, 1.0)];
const HSV: [Channel; 3] = [HUE, ch("s", 0.0, 1.0), ch("v", 0.0, 1.0)];
const CMYK: [Channel; 4] = [
    ch("c", 0.0, 1.0),
    ch("m", 0.0, 1.0),
    ch("y", 0.0, 1.0),
    ch("k", 0.0, 1.0),
];
const OKLAB: [Channel; 3] = [
    ch("l", 0.0, 1.0),
    ch("a", -OK_CHROMA, OK_CHROMA),
    ch("b", -OK_CHROMA, OK_CHROMA),
];
const OKLCH: [Channel; 3] = [ch("l", 0.0, 1.0), ch("c", 0.0, OK_CHROMA), HUE];

impl Model {
    /// Every model, in menu order.
    pub const ALL: [Model; 6] = [
        Model::Rgb,
        Model::Hsl,
        Model::Hsv,
        Model::Cmyk,
        Model::Oklab,
        Model::Oklch,
    ];

    /// The model's channels in order (alpha is separate).
    pub fn channels(self) -> &'static [Channel] {
        match self {
            Model::Rgb => &RGB,
            Model::Hsl => &HSL,
            Model::Hsv => &HSV,
            Model::Cmyk => &CMYK,
            Model::Oklab => &OKLAB,
            Model::Oklch => &OKLCH,
        }
    }

    /// The index of the hue channel, if the model has one.
    pub fn hue_index(self) -> Option<usize> {
        self.channels().iter().position(|c| c.wraps)
    }
}

impl Channel {
    /// Brings a value into this channel's range: hue wraps, everything else clamps.
    /// NaN fails, and so does an infinite hue (it has no angle).
    pub fn fit(self, v: f64) -> Result<f64, ValueError> {
        if v.is_nan() || (self.wraps && v.is_infinite()) {
            Err(ValueError::NotFinite)
        } else if self.wraps {
            Ok(wrap_hue(v))
        } else {
            Ok(v.clamp(self.min, self.max) + 0.0)
        }
    }
}

/// A color held as the channels of one model, plus straight alpha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelColor {
    model: Model,
    values: [f64; 4],
    alpha: f64,
}

impl ModelColor {
    /// The channels of `color` in `model`. A color without hue gets hue `0`.
    pub fn from_color(model: Model, color: Color) -> Self {
        let values = match model {
            Model::Rgb => [color.r(), color.g(), color.b(), 0.0],
            Model::Hsl => {
                let v = Hsl::from(color);
                [v.h, v.s, v.l, 0.0]
            }
            Model::Hsv => {
                let v = Hsv::from(color);
                [v.h, v.s, v.v, 0.0]
            }
            Model::Cmyk => {
                let v = Cmyk::from(color);
                [v.c, v.m, v.y, v.k]
            }
            Model::Oklab => {
                let v = Oklab::from(color);
                [v.l, v.a, v.b, 0.0]
            }
            Model::Oklch => {
                let v = Oklch::from(color);
                [v.l, v.c, v.h, 0.0]
            }
        };
        let mut out = ModelColor {
            model,
            values,
            alpha: color.a(),
        };
        // Conversions can overshoot a range by a rounding error (OKLab of white is
        // 1.0000000000000002); keep stored values inside the slider ranges.
        for (i, c) in model.channels().iter().enumerate() {
            out.values[i] = c.fit(out.values[i]).unwrap_or(c.min);
        }
        out
    }

    /// Channels given directly, each fitted to its range like [`ModelColor::with_channel`].
    /// `values` must hold exactly the model's channel count.
    pub fn new(model: Model, values: &[f64], alpha: f64) -> Result<Self, ValueError> {
        let channels = model.channels();
        if values.len() != channels.len() {
            return Err(ValueError::OutOfRange);
        }
        let mut out = ModelColor {
            model,
            values: [0.0; 4],
            alpha: 1.0,
        };
        for (i, v) in values.iter().enumerate() {
            out = out.with_channel(i, *v)?;
        }
        out.with_alpha(alpha)
    }

    /// The model these values belong to.
    pub fn model(&self) -> Model {
        self.model
    }

    /// The channel values, in the order of [`Model::channels`].
    pub fn values(&self) -> &[f64] {
        &self.values[..self.model.channels().len()]
    }

    /// Straight alpha in `0.0..=1.0`.
    pub fn alpha(&self) -> f64 {
        self.alpha
    }

    /// A copy with one channel changed and every other value left exactly as it was.
    /// The value wraps (hue) or clamps to the channel's range; NaN and an index past the
    /// model's channels fail.
    pub fn with_channel(self, index: usize, value: f64) -> Result<Self, ValueError> {
        let channel = self
            .model
            .channels()
            .get(index)
            .ok_or(ValueError::OutOfRange)?;
        let mut out = self;
        out.values[index] = channel.fit(value)?;
        Ok(out)
    }

    /// A copy with a new alpha, clamped to `0.0..=1.0`; NaN fails.
    pub fn with_alpha(self, alpha: f64) -> Result<Self, ValueError> {
        if alpha.is_nan() {
            return Err(ValueError::NotFinite);
        }
        Ok(ModelColor {
            alpha: alpha.clamp(0.0, 1.0) + 0.0,
            ..self
        })
    }

    /// The sRGB color. OKLab and OKLCH values outside sRGB are gamut mapped (chroma lowered,
    /// lightness and hue kept); see [`ModelColor::in_gamut`].
    pub fn color(&self) -> Color {
        self.mapped().0
    }

    /// False when the values describe a color outside sRGB, which [`ModelColor::color`]
    /// had to bring inside. RGB, HSL, HSV and CMYK are always in gamut.
    pub fn in_gamut(&self) -> bool {
        self.mapped().1
    }

    /// The same color in another model. Switching between HSL and HSV keeps the hue, since
    /// the two share it, so a hue chosen for a gray survives the switch.
    pub fn to_model(self, model: Model) -> Self {
        if model == self.model {
            return self;
        }
        let mut out = ModelColor::from_color(model, self.color());
        let shared_hue = matches!(
            (self.model, model),
            (Model::Hsl, Model::Hsv) | (Model::Hsv, Model::Hsl)
        );
        if shared_hue {
            out.values[0] = self.values[0];
        }
        out
    }

    fn mapped(&self) -> (Color, bool) {
        let [a, b, c, d] = self.values;
        // Stored values are always in range and never NaN, so the conversions below cannot
        // fail; the fallbacks only keep the function total.
        let plain = |r: Result<Color, ValueError>| (r.unwrap_or(Color::BLACK), true);
        let alpha = self.alpha;
        match self.model {
            Model::Rgb => plain(Color::new(a, b, c, alpha)),
            Model::Hsl => plain(Hsl { h: a, s: b, l: c }.to_color(alpha)),
            Model::Hsv => plain(Hsv { h: a, s: b, v: c }.to_color(alpha)),
            Model::Cmyk => plain(
                Cmyk {
                    c: a,
                    m: b,
                    y: c,
                    k: d,
                }
                .to_color(alpha),
            ),
            Model::Oklab => map(Oklch::from(Oklab { l: a, a: b, b: c }), alpha),
            Model::Oklch => map(Oklch { l: a, c: b, h: c }, alpha),
        }
    }
}

fn map(lch: Oklch, alpha: f64) -> (Color, bool) {
    map_oklch(lch, alpha)
        .map(|m| (m.color, m.in_gamut))
        .unwrap_or((Color::BLACK, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_counts_and_names() {
        let names: Vec<String> = Model::ALL
            .iter()
            .map(|m| m.channels().iter().map(|c| c.name).collect())
            .collect();
        assert_eq!(names, ["rgb", "hsl", "hsv", "cmyk", "lab", "lch"]);
        assert_eq!(Model::Hsl.hue_index(), Some(0));
        assert_eq!(Model::Oklch.hue_index(), Some(2));
        assert_eq!(Model::Cmyk.hue_index(), None);
    }

    #[test]
    fn bad_edits_fail_and_others_fit() {
        let c = ModelColor::from_color(Model::Hsl, Color::WHITE);
        assert_eq!(c.with_channel(3, 0.5), Err(ValueError::OutOfRange));
        assert_eq!(c.with_channel(1, f64::NAN), Err(ValueError::NotFinite));
        assert_eq!(c.with_channel(0, f64::INFINITY), Err(ValueError::NotFinite));
        assert_eq!(c.with_alpha(f64::NAN), Err(ValueError::NotFinite));
        assert_eq!(c.with_channel(0, -30.0).unwrap().values()[0], 330.0);
        assert_eq!(c.with_channel(1, 9.0).unwrap().values()[1], 1.0);
        assert_eq!(c.with_alpha(-2.0).unwrap().alpha(), 0.0);
        assert_eq!(
            ModelColor::new(Model::Rgb, &[1.0, 0.0], 1.0),
            Err(ValueError::OutOfRange)
        );
    }

    #[test]
    fn from_color_keeps_values_in_range() {
        let white = ModelColor::from_color(Model::Oklch, Color::WHITE);
        assert_eq!(white.values()[0], 1.0);
        assert!(white.in_gamut());
        assert_eq!(white.color(), Color::WHITE);
    }

    #[test]
    fn hsl_hsv_switch_keeps_the_hue_of_a_gray() {
        let gray = ModelColor::new(Model::Hsl, &[200.0, 0.0, 0.5], 1.0).unwrap();
        let hsv = gray.to_model(Model::Hsv);
        assert_eq!(hsv.values()[0], 200.0);
        assert_eq!(hsv.to_model(Model::Hsl).values()[0], 200.0);
        assert_eq!(gray.to_model(Model::Hsl), gray);
    }
}
