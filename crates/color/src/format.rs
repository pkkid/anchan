//! The copy formats: a registry of stable ids and labels, and writing a color in each.
//!
//! Every format adds alpha on its own when the color is not opaque at the format's precision,
//! so there is one `hsl` format rather than `hsl` and `hsla`. The ids are stable: commands
//! (`pick.format`), settings (starred formats) and scripts name formats by them.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use shade_core::Color;

use crate::convert::{Cmyk, Hsl, Hsv, Oklch};

/// A copy format. Serializes as its [`id`](Format::id), for example `"rgb_percent"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// `#3584E4`, or `#3584E480` with alpha.
    Hex,
    /// `rgb(53, 132, 228)`, or `rgba(53, 132, 228, 0.5)`.
    Rgb,
    /// `rgb(20.8%, 51.8%, 89.4%)`, or `rgba(..., 0.5)`.
    RgbPercent,
    /// `0.208, 0.518, 0.894`, with a fourth value for alpha.
    RgbUnit,
    /// `hsl(213, 76%, 55%)`, or `hsla(..., 0.5)`.
    Hsl,
    /// `hsv(213, 77%, 89%)`, or `hsva(..., 0.5)`.
    Hsv,
    /// `oklch(61.3% 0.159 254.6)`, or `oklch(... / 0.5)`.
    Oklch,
    /// `cmyk(77%, 42%, 0%, 11%)`, or `cmyka(..., 0.5)`.
    Cmyk,
}

/// One registry entry: what `pick.format.list` returns and the live-value menus show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FormatEntry {
    /// The stable id, such as `"hex"`.
    pub id: String,
    /// The menu label, such as `"RGB %"`.
    pub label: String,
    /// The given color written in this format.
    pub example: String,
}

impl Format {
    /// Every format, in menu order.
    pub const ALL: [Format; 8] = [
        Format::Hex,
        Format::Rgb,
        Format::RgbPercent,
        Format::RgbUnit,
        Format::Hsl,
        Format::Hsv,
        Format::Oklch,
        Format::Cmyk,
    ];

    /// The stable id.
    pub const fn id(self) -> &'static str {
        match self {
            Format::Hex => "hex",
            Format::Rgb => "rgb",
            Format::RgbPercent => "rgb_percent",
            Format::RgbUnit => "rgb_unit",
            Format::Hsl => "hsl",
            Format::Hsv => "hsv",
            Format::Oklch => "oklch",
            Format::Cmyk => "cmyk",
        }
    }

    /// The short label menus show.
    pub const fn label(self) -> &'static str {
        match self {
            Format::Hex => "HEX",
            Format::Rgb => "RGB",
            Format::RgbPercent => "RGB %",
            Format::RgbUnit => "RGB 0-1",
            Format::Hsl => "HSL",
            Format::Hsv => "HSV",
            Format::Oklch => "OKLCH",
            Format::Cmyk => "CMYK",
        }
    }

    /// The format with this id, if any.
    pub fn from_id(id: &str) -> Option<Format> {
        Format::ALL.into_iter().find(|f| f.id() == id)
    }

    /// This format's registry entry, with `color` as the example.
    pub fn entry(self, color: Color) -> FormatEntry {
        FormatEntry {
            id: self.id().to_owned(),
            label: self.label().to_owned(),
            example: self.write(color),
        }
    }

    /// Writes `color` in this format, adding alpha when it is not opaque.
    pub fn write(self, color: Color) -> String {
        let a = alpha(color.a());
        match self {
            Format::Hex => hex(color),
            Format::Rgb => {
                let [r, g, b, _] = color.to_rgba8();
                func("rgb", &[r.to_string(), g.to_string(), b.to_string()], a)
            }
            Format::RgbPercent => {
                let p = |v: f64| format!("{}%", num(v * 100.0, 1));
                func("rgb", &[p(color.r()), p(color.g()), p(color.b())], a)
            }
            Format::RgbUnit => {
                // Fixed decimals keep the point, which tells the parser this is the 0-1 scale.
                let u = |v: f64| format!("{v:.3}");
                let mut parts = vec![u(color.r()), u(color.g()), u(color.b())];
                parts.extend(a);
                parts.join(", ")
            }
            Format::Hsl => {
                let v = Hsl::from(color);
                func("hsl", &[hue(v.h, 0), pct(v.s, 0), pct(v.l, 0)], a)
            }
            Format::Hsv => {
                let v = Hsv::from(color);
                func("hsv", &[hue(v.h, 0), pct(v.s, 0), pct(v.v, 0)], a)
            }
            Format::Oklch => {
                let v = Oklch::from(color);
                let body = format!("{} {} {}", pct(v.l, 1), num(v.c, 3), hue(v.h, 1));
                match a {
                    Some(a) => format!("oklch({body} / {a})"),
                    None => format!("oklch({body})"),
                }
            }
            Format::Cmyk => {
                let v = Cmyk::from(color);
                func(
                    "cmyk",
                    &[pct(v.c, 0), pct(v.m, 0), pct(v.y, 0), pct(v.k, 0)],
                    a,
                )
            }
        }
    }
}

/// The registry: every format with `color` as its example, in menu order.
pub fn list(color: Color) -> Vec<FormatEntry> {
    Format::ALL.into_iter().map(|f| f.entry(color)).collect()
}

fn hex(color: Color) -> String {
    let [r, g, b, a] = color.to_rgba8();
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

/// `name(parts...)`, or `namea(parts..., alpha)` when there is an alpha.
fn func(name: &str, parts: &[String], alpha: Option<String>) -> String {
    match alpha {
        Some(a) => format!("{name}a({}, {a})", parts.join(", ")),
        None => format!("{name}({})", parts.join(", ")),
    }
}

/// The alpha text, or `None` when it rounds to opaque at three decimals.
fn alpha(a: f64) -> Option<String> {
    let text = num(a, 3);
    (text != "1").then_some(text)
}

fn pct(v: f64, decimals: usize) -> String {
    format!("{}%", num(v * 100.0, decimals))
}

/// A hue rounded to `decimals`, wrapping a value that rounds up to 360 back to 0.
fn hue(h: f64, decimals: usize) -> String {
    let text = num(h, decimals);
    if text == "360" { "0".to_owned() } else { text }
}

/// `v` rounded to `decimals`, without trailing zeros or a negative zero.
fn num(v: f64, decimals: usize) -> String {
    let mut text = format!("{v:.decimals$}");
    if text.contains('.') {
        let trimmed = text.trim_end_matches('0').trim_end_matches('.').len();
        text.truncate(trimmed);
    }
    if text == "-0" { "0".to_owned() } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn num_trims_and_drops_negative_zero() {
        assert_eq!(num(50.0, 1), "50");
        assert_eq!(num(50.25, 1), "50.2");
        assert_eq!(num(0.5, 3), "0.5");
        assert_eq!(num(-0.0001, 2), "0");
        assert_eq!(num(100.0, 0), "100");
    }

    #[test]
    fn hue_wraps_at_360() {
        assert_eq!(hue(359.7, 0), "0");
        assert_eq!(hue(359.96, 1), "0");
        assert_eq!(hue(359.4, 0), "359");
    }
}
