//! Typed styles, one per annotation kind, and the bounded numbers they are made of.
//!
//! Every number in a style is a bounded newtype ([`StrokeWidth`], [`Px`], [`Opacity`], ...).
//! Each checks its range when built and when deserialized, so NaN, infinities and absurd
//! magnitudes are refused at the edge and a style that exists is always drawable.

use std::borrow::Cow;

use anchan_core::{Color, ValueError};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

/// The longest font family name, in bytes.
pub const MAX_FONT_FAMILY_LEN: usize = 256;

macro_rules! bounded {
    ($(#[$doc:meta])* $name:ident, $min:expr, $max:expr) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize, Deserialize)]
        #[serde(try_from = "f64", into = "f64")]
        pub struct $name(f64);

        impl $name {
            /// The smallest allowed value.
            pub const MIN: f64 = $min;
            /// The largest allowed value.
            pub const MAX: f64 = $max;

            /// A checked value: finite and within `MIN..=MAX`.
            pub fn new(v: f64) -> Result<Self, ValueError> {
                if !v.is_finite() {
                    Err(ValueError::NotFinite)
                } else if v < Self::MIN || v > Self::MAX {
                    Err(ValueError::OutOfRange)
                } else {
                    Ok($name(v))
                }
            }

            /// The raw value.
            pub fn get(self) -> f64 {
                self.0
            }
        }

        impl TryFrom<f64> for $name {
            type Error = ValueError;
            fn try_from(v: f64) -> Result<Self, ValueError> {
                $name::new(v)
            }
        }

        impl From<$name> for f64 {
            fn from(v: $name) -> f64 {
                v.0
            }
        }

        impl JsonSchema for $name {
            fn schema_name() -> Cow<'static, str> {
                Cow::Borrowed(stringify!($name))
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({ "type": "number", "minimum": $min, "maximum": $max })
            }
        }
    };
}

pub(crate) use bounded;

bounded! {
    /// A stroke width in source-image pixels, `0.5..=512`.
    StrokeWidth, 0.5, 512.0
}

bounded! {
    /// A length in pixels that may be zero (radius, border, shadow size), `0..=16384`.
    Px, 0.0, 16384.0
}

bounded! {
    /// An opacity, `0..=1`.
    Opacity, 0.0, 1.0
}

bounded! {
    /// A percentage, `0..=100`.
    Percent, 0.0, 100.0
}

bounded! {
    /// A font size in source-image pixels, `1..=2048`.
    FontSize, 1.0, 2048.0
}

impl Px {
    /// Zero pixels.
    pub const ZERO: Px = Px(0.0);
}

impl Opacity {
    /// Fully opaque.
    pub const OPAQUE: Opacity = Opacity(1.0);

    /// An opacity known to be in range, for defaults in this crate.
    pub(crate) const fn of(v: f64) -> Opacity {
        Opacity(v)
    }
}

impl Percent {
    /// A percentage known to be in range, for defaults in this crate.
    pub(crate) const fn of(v: f64) -> Percent {
        Percent(v)
    }
}

/// How a stroke is drawn along its path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Dash {
    /// A continuous stroke.
    #[default]
    Solid,
    /// Long dashes.
    Dashed,
    /// Dots.
    Dotted,
}

/// Which ends of an arrow carry a head.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArrowHeads {
    /// No heads, a plain line.
    None,
    /// A head at the end point.
    #[default]
    End,
    /// Heads at both ends.
    Both,
}

/// The path an arrow follows from start to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArrowPath {
    /// A straight line.
    #[default]
    Straight,
    /// A curve bent through the arrow's control point.
    Curved,
    /// Right-angled segments.
    Elbow,
}

/// Horizontal text alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    /// Flush left.
    #[default]
    Left,
    /// Centered.
    Center,
    /// Flush right.
    Right,
}

/// What sits behind a text annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TextBackground {
    /// Bare text.
    #[default]
    None,
    /// A fully rounded pill.
    Pill,
    /// A box with the style's corner radius.
    Box,
    /// An outline around the glyphs.
    Outline,
}

/// How a hide annotation covers the pixels under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HideMode {
    /// Gaussian-like blur of the source pixels.
    Blur,
    /// Large square blocks of the source pixels.
    #[default]
    Pixelate,
    /// A solid box in the style's color.
    Redact,
}

/// The outline of a hide annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HideShape {
    /// A plain rectangle.
    #[default]
    Rect,
    /// A rectangle with rounded corners.
    Rounded,
    /// An ellipse inscribed in the rectangle.
    Ellipse,
}

/// The style of a pen or highlighter stroke.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StrokeStyle {
    /// Stroke color, alpha included.
    pub color: Color,
    /// Stroke width.
    pub width: StrokeWidth,
}

impl StrokeStyle {
    /// The default pen: a 4 px red stroke.
    pub fn pen() -> StrokeStyle {
        StrokeStyle {
            color: red(),
            width: DEFAULT_WIDTH,
        }
    }

    /// The default highlighter: a 20 px translucent yellow stroke.
    pub fn highlighter() -> StrokeStyle {
        StrokeStyle {
            color: Color::from_rgba8(255, 214, 0, 102),
            width: StrokeWidth(20.0),
        }
    }
}

/// The style of a line or arrow.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LineStyle {
    /// Stroke color, alpha included.
    pub color: Color,
    /// Stroke width.
    pub width: StrokeWidth,
    /// Solid, dashed or dotted.
    pub dash: Dash,
    /// Draw a contrasting outline around the stroke.
    pub outline: bool,
    /// Draw a drop shadow under the stroke.
    pub shadow: bool,
}

impl Default for LineStyle {
    fn default() -> Self {
        LineStyle {
            color: red(),
            width: DEFAULT_WIDTH,
            dash: Dash::Solid,
            outline: false,
            shadow: false,
        }
    }
}

/// The style of an arrow: a line style plus heads and path.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArrowStyle {
    /// The stroke.
    pub line: LineStyle,
    /// Which ends carry a head.
    pub heads: ArrowHeads,
    /// Straight, curved or elbow.
    pub path: ArrowPath,
}

/// The style of a rectangle or oval.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShapeStyle {
    /// Stroke color, alpha included.
    pub color: Color,
    /// Stroke width.
    pub width: StrokeWidth,
    /// Solid, dashed or dotted.
    pub dash: Dash,
    /// Fill color, or `None` for no fill.
    pub fill: Option<Color>,
    /// Corner radius. Rectangles only; ovals ignore it.
    pub radius: Px,
}

impl Default for ShapeStyle {
    fn default() -> Self {
        ShapeStyle {
            color: red(),
            width: DEFAULT_WIDTH,
            dash: Dash::Solid,
            fill: None,
            radius: Px::ZERO,
        }
    }
}

/// A font family name. Empty means the platform's default sans-serif.
///
/// At most [`MAX_FONT_FAMILY_LEN`] bytes, with no control characters.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct FontFamily(String);

impl FontFamily {
    /// A checked family name.
    pub fn new(name: impl Into<String>) -> Result<Self, ValueError> {
        let name = name.into();
        if name.len() > MAX_FONT_FAMILY_LEN || name.chars().any(char::is_control) {
            return Err(ValueError::OutOfRange);
        }
        Ok(FontFamily(name))
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for FontFamily {
    type Error = ValueError;
    fn try_from(v: String) -> Result<Self, ValueError> {
        FontFamily::new(v)
    }
}

impl From<FontFamily> for String {
    fn from(v: FontFamily) -> String {
        v.0
    }
}

impl JsonSchema for FontFamily {
    fn schema_name() -> Cow<'static, str> {
        Cow::Borrowed("FontFamily")
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "maxLength": MAX_FONT_FAMILY_LEN })
    }
}

/// The style of a text annotation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextStyle {
    /// Font family.
    pub font: FontFamily,
    /// Font size.
    pub size: FontSize,
    /// Bold weight.
    pub bold: bool,
    /// Italic slant.
    pub italic: bool,
    /// Alignment of each line.
    pub align: TextAlign,
    /// Text color.
    pub color: Color,
    /// What sits behind the text.
    pub background: TextBackground,
    /// Color of the background.
    pub background_color: Color,
    /// Opacity of the background.
    pub background_opacity: Opacity,
    /// Corner radius of a box background.
    pub radius: Px,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            font: FontFamily::default(),
            size: FontSize(24.0),
            bold: false,
            italic: false,
            align: TextAlign::Left,
            color: red(),
            background: TextBackground::None,
            background_color: Color::WHITE,
            background_opacity: Opacity::OPAQUE,
            radius: Px(6.0),
        }
    }
}

/// The style of a numbered step badge.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NumberStyle {
    /// Badge fill color.
    pub color: Color,
    /// Digit color.
    pub text_color: Color,
    /// Badge diameter in source-image pixels.
    pub size: FontSize,
}

impl Default for NumberStyle {
    fn default() -> Self {
        NumberStyle {
            color: red(),
            text_color: Color::WHITE,
            size: FontSize(32.0),
        }
    }
}

/// The style of a hide (blur, pixelate or redact).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HideStyle {
    /// Blur, pixelate or redact.
    pub mode: HideMode,
    /// How strongly blur and pixelate obscure, `0..=100`. Redact ignores it.
    pub strength: Percent,
    /// Rectangle, rounded or ellipse.
    pub shape: HideShape,
    /// Fill color for redact.
    pub color: Color,
}

impl Default for HideStyle {
    fn default() -> Self {
        HideStyle {
            mode: HideMode::Pixelate,
            strength: Percent::of(50.0),
            shape: HideShape::Rect,
            color: Color::BLACK,
        }
    }
}

/// The stroke width every default line, arrow and shape starts with.
const DEFAULT_WIDTH: StrokeWidth = StrokeWidth(4.0);

/// The color every default annotation starts with.
fn red() -> Color {
    Color::from_rgba8(230, 40, 40, 255)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_numbers_refuse_hostile_values() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -1.0, 0.1] {
            assert!(StrokeWidth::new(bad).is_err(), "{bad}");
        }
        assert_eq!(StrokeWidth::new(0.5).map(StrokeWidth::get), Ok(0.5));
        assert_eq!(Opacity::new(1.5), Err(ValueError::OutOfRange));
        assert_eq!(Px::new(f64::NAN), Err(ValueError::NotFinite));
        assert!(serde_json::from_str::<Percent>("101").is_err());
        assert_eq!(
            f64::from(serde_json::from_str::<Percent>("100").unwrap()),
            100.0
        );
    }

    #[test]
    fn text_style_checks_the_font_name() {
        assert_eq!(FontFamily::new("Cantarell").unwrap().as_str(), "Cantarell");
        assert!(FontFamily::new("x".repeat(MAX_FONT_FAMILY_LEN + 1)).is_err());
        assert!(FontFamily::new("a\nb").is_err());
        let base = TextStyle::default();
        let json = serde_json::to_string(&base).unwrap();
        assert_eq!(serde_json::from_str::<TextStyle>(&json).unwrap(), base);
        let hostile = json.replace(r#""font":"""#, r#""font":"\u0000""#);
        assert!(serde_json::from_str::<TextStyle>(&hostile).is_err());
        let extra = json.replace(r#""bold":false"#, r#""bold":false,"weight":900"#);
        assert!(serde_json::from_str::<TextStyle>(&extra).is_err());
    }

    #[test]
    fn schemas_carry_the_bounds() {
        let s = serde_json::to_value(schemars::schema_for!(StrokeWidth)).unwrap();
        assert_eq!(s["minimum"], 0.5);
        assert_eq!(s["maximum"], 512.0);
        let t = serde_json::to_value(schemars::schema_for!(TextStyle)).unwrap();
        assert!(t["properties"].get("font").is_some());
    }
}
