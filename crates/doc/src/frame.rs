//! Frame settings: the background, padding, corner radius, shadow, border, aspect ratio and
//! margin balance drawn around the screenshot (docs/product.md §2, Frame).

use std::borrow::Cow;
use std::fmt;

use anchan_core::{Color, ValueError};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

use crate::file::EmbeddedImage;
use crate::style::{Opacity, Percent, Px, bounded};

/// The most stops a gradient may have.
pub const MAX_STOPS: usize = 5;

/// The largest term of an aspect ratio such as `16:9`.
pub const MAX_ASPECT_TERM: u32 = 1000;

bounded! {
    /// A gradient angle in degrees, `0..=360`.
    Angle, 0.0, 360.0
}

bounded! {
    /// A position along a gradient, `0..=1`.
    StopOffset, 0.0, 1.0
}

bounded! {
    /// A signed shadow offset in pixels, `-16384..=16384`.
    Offset, -16384.0, 16384.0
}

/// Everything drawn around the screenshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FrameSettings {
    /// What fills the canvas behind the screenshot.
    pub background: Background,
    /// Padding around the screenshot, as a percent of its shorter side.
    pub padding: Percent,
    /// Corner radius of the screenshot.
    pub radius: Px,
    /// Drop shadow under the screenshot.
    pub shadow: Shadow,
    /// Border around the screenshot.
    pub border: Border,
    /// Canvas aspect ratio. Changing it only adds canvas, never crops.
    pub aspect: Aspect,
    /// Even out uneven margins.
    pub balance: bool,
}

impl Default for FrameSettings {
    /// No frame at all: the export is the (cropped, rotated) screenshot alone.
    fn default() -> Self {
        FrameSettings {
            background: Background::None,
            padding: Percent::of(0.0),
            radius: Px::ZERO,
            shadow: Shadow::default(),
            border: Border::default(),
            aspect: Aspect::Auto,
            balance: false,
        }
    }
}

/// What fills the canvas behind the screenshot. Serialized with a `kind` tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Background {
    /// Transparent.
    None,
    /// One color.
    Solid {
        /// The color.
        color: Color,
    },
    /// A gradient.
    Gradient {
        /// Type, angle and stops.
        gradient: Gradient,
    },
    /// An image, scaled to cover the canvas.
    Image {
        /// The embedded image.
        image: EmbeddedImage,
    },
}

/// The shape of a gradient.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GradientKind {
    /// Along a line at the gradient's angle.
    Linear,
    /// Outward from the center.
    Radial,
    /// Around the center, starting at the gradient's angle.
    Conic,
}

/// A gradient: type, angle and 2 to [`MAX_STOPS`] stops.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Gradient {
    /// Linear, radial or conic.
    #[serde(rename = "type")]
    pub kind: GradientKind,
    /// Angle in degrees (linear and conic).
    pub angle: Angle,
    /// The color stops.
    pub stops: Stops,
}

/// One gradient stop.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stop {
    /// Position, `0..=1`.
    pub offset: StopOffset,
    /// Color at that position.
    pub color: Color,
}

/// 2 to [`MAX_STOPS`] stops with non-decreasing offsets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Vec<Stop>", into = "Vec<Stop>")]
pub struct Stops(Vec<Stop>);

impl Stops {
    /// Checked stops.
    pub fn new(stops: Vec<Stop>) -> Result<Self, ValueError> {
        if !(2..=MAX_STOPS).contains(&stops.len()) {
            return Err(ValueError::OutOfRange);
        }
        if stops.windows(2).any(|w| w[1].offset < w[0].offset) {
            return Err(ValueError::OutOfRange);
        }
        Ok(Stops(stops))
    }

    /// The stops, in order.
    pub fn as_slice(&self) -> &[Stop] {
        &self.0
    }
}

impl TryFrom<Vec<Stop>> for Stops {
    type Error = ValueError;
    fn try_from(v: Vec<Stop>) -> Result<Self, ValueError> {
        Stops::new(v)
    }
}

impl From<Stops> for Vec<Stop> {
    fn from(v: Stops) -> Vec<Stop> {
        v.0
    }
}

impl JsonSchema for Stops {
    fn schema_name() -> Cow<'static, str> {
        Cow::Borrowed("Stops")
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let item = generator.subschema_for::<Stop>();
        json_schema!({ "type": "array", "items": item, "minItems": 2, "maxItems": MAX_STOPS })
    }
}

/// The drop shadow under the screenshot. A size of zero means no shadow.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Shadow {
    /// Blur size.
    pub size: Px,
    /// Downward offset (negative is upward).
    pub offset: Offset,
    /// Opacity of the shadow color.
    pub opacity: Opacity,
}

impl Default for Shadow {
    fn default() -> Self {
        Shadow {
            size: Px::ZERO,
            offset: Offset(0.0),
            opacity: Opacity::of(0.35),
        }
    }
}

/// The border around the screenshot. A width of zero means no border.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Border {
    /// Width.
    pub width: Px,
    /// Color.
    pub color: Color,
}

impl Default for Border {
    fn default() -> Self {
        Border {
            width: Px::ZERO,
            color: Color::from_rgba8(255, 255, 255, 64),
        }
    }
}

/// The canvas aspect ratio: `auto` (fit the content) or `"W:H"` with each term in
/// `1..=MAX_ASPECT_TERM`. Serialized as that string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Aspect {
    /// Fit the content.
    #[default]
    Auto,
    /// A fixed ratio.
    Ratio {
        /// Width term.
        width: u32,
        /// Height term.
        height: u32,
    },
}

impl Aspect {
    /// A fixed ratio, if both terms lie in `1..=MAX_ASPECT_TERM`.
    pub fn ratio(width: u32, height: u32) -> Result<Aspect, ValueError> {
        let ok = |t: u32| (1..=MAX_ASPECT_TERM).contains(&t);
        if ok(width) && ok(height) {
            Ok(Aspect::Ratio { width, height })
        } else {
            Err(ValueError::OutOfRange)
        }
    }
}

impl fmt::Display for Aspect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Aspect::Auto => f.write_str("auto"),
            Aspect::Ratio { width, height } => write!(f, "{width}:{height}"),
        }
    }
}

impl std::str::FromStr for Aspect {
    type Err = ValueError;
    fn from_str(s: &str) -> Result<Self, ValueError> {
        if s == "auto" {
            return Ok(Aspect::Auto);
        }
        let (w, h) = s.split_once(':').ok_or(ValueError::OutOfRange)?;
        let term = |t: &str| -> Result<u32, ValueError> {
            // Digits only, so "+16", " 9" and "09" style variants do not alias one ratio.
            if t.is_empty()
                || t.len() > 4
                || !t.bytes().all(|b| b.is_ascii_digit())
                || t.starts_with('0')
            {
                return Err(ValueError::OutOfRange);
            }
            t.parse().map_err(|_| ValueError::OutOfRange)
        };
        Aspect::ratio(term(w)?, term(h)?)
    }
}

impl TryFrom<String> for Aspect {
    type Error = ValueError;
    fn try_from(v: String) -> Result<Self, ValueError> {
        v.parse()
    }
}

impl From<Aspect> for String {
    fn from(v: Aspect) -> String {
        v.to_string()
    }
}

impl JsonSchema for Aspect {
    fn schema_name() -> Cow<'static, str> {
        Cow::Borrowed("Aspect")
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": "^(auto|[1-9][0-9]{0,3}:[1-9][0-9]{0,3})$" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aspect_parses_and_prints_one_spelling() {
        for good in ["auto", "16:9", "1:1", "1000:1"] {
            let a: Aspect = good.parse().unwrap();
            assert_eq!(a.to_string(), good);
        }
        for bad in [
            "", "16", "16:0", "0:9", "016:9", "+16:9", " 16:9", "1001:1", "16:9:1", "a:b",
        ] {
            assert!(bad.parse::<Aspect>().is_err(), "{bad}");
        }
        assert_eq!(
            serde_json::to_string(&Aspect::ratio(4, 3).unwrap()).unwrap(),
            r#""4:3""#
        );
    }

    #[test]
    fn stops_are_bounded_and_ordered() {
        let stop = |o: f64| Stop {
            offset: StopOffset::new(o).unwrap(),
            color: Color::WHITE,
        };
        assert!(Stops::new(vec![stop(0.0)]).is_err());
        assert!(Stops::new(vec![stop(0.0); MAX_STOPS + 1]).is_err());
        assert!(Stops::new(vec![stop(0.5), stop(0.2)]).is_err());
        assert!(Stops::new(vec![stop(0.0), stop(0.0), stop(1.0)]).is_ok());
    }

    #[test]
    fn frame_round_trips_and_refuses_hostile_json() {
        let frame = FrameSettings::default();
        let json = serde_json::to_string(&frame).unwrap();
        assert_eq!(serde_json::from_str::<FrameSettings>(&json).unwrap(), frame);
        for (from, to) in [
            (r#""padding":0.0"#, r#""padding":1e999"#),
            (r#""padding":0.0"#, r#""padding":-1.0"#),
            (r#""balance":false"#, r#""balance":false,"extra":1"#),
            (r#""aspect":"auto""#, r#""aspect":"99999:1""#),
            (r#""kind":"none""#, r#""kind":"plaid""#),
        ] {
            assert!(json.contains(from), "{from} in {json}");
            let bad = json.replacen(from, to, 1);
            assert!(
                serde_json::from_str::<FrameSettings>(&bad).is_err(),
                "{bad}"
            );
        }
    }
}
