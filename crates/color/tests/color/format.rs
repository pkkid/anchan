//! The format registry and writing a color in every format, checked both ways.

use proptest::prelude::*;
use shade_color::format::list;
use shade_color::{Format, Oklab, parse};
use shade_core::Color;
use shade_core::testing::proptest_cases;

use crate::support::{color, distance};

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::from_rgba8(r, g, b, a)
}

/// How far a written value may land from the color, per format, in sRGB (alpha included).
/// The 8-bit formats are exact on 8-bit colors; the rest round to their shown decimals.
fn tolerance(f: Format) -> f64 {
    match f {
        Format::Hex | Format::Rgb => 0.5 / 255.0 + 1e-9,
        Format::RgbPercent | Format::RgbUnit => 0.005,
        Format::Hsl | Format::Hsv | Format::Cmyk => 0.02,
        // Checked in OKLab instead, see `off_by`: three decimals of OKLCH can move a channel
        // near zero by several 8-bit steps, because the sRGB curve is steep there.
        Format::Oklch => OKLAB_TOLERANCE,
    }
}

/// OKLab distance a written OKLCH value may land from the color: rounding L to 0.1%, C to
/// 0.001 and H to 0.1 degree.
const OKLAB_TOLERANCE: f64 = 0.002;

/// How far `got` is from `want` in the metric `tolerance` uses for `f`.
fn off_by(f: Format, got: Color, want: Color) -> f64 {
    if f != Format::Oklch {
        return distance(got, want);
    }
    let (g, w) = (Oklab::from(got), Oklab::from(want));
    let lab = ((g.l - w.l).powi(2) + (g.a - w.a).powi(2) + (g.b - w.b).powi(2)).sqrt();
    lab.max((got.a() - want.a()).abs())
}

/// Every format of a few colors, written out by hand.
/// An 8-bit color and how each format writes it.
type Row = ((u8, u8, u8, u8), [&'static str; 8]);

const TABLE: &[Row] = &[
    (
        (53, 132, 228, 255),
        [
            "#3584E4",
            "rgb(53, 132, 228)",
            "rgb(20.8%, 51.8%, 89.4%)",
            "0.208, 0.518, 0.894",
            "hsl(213, 76%, 55%)",
            "hsv(213, 77%, 89%)",
            "oklch(61.4% 0.164 255.3)",
            "cmyk(77%, 42%, 0%, 11%)",
        ],
    ),
    (
        (255, 128, 0, 128),
        [
            "#FF800080",
            "rgba(255, 128, 0, 0.502)",
            "rgba(100%, 50.2%, 0%, 0.502)",
            "1.000, 0.502, 0.000, 0.502",
            "hsla(30, 100%, 50%, 0.502)",
            "hsva(30, 100%, 100%, 0.502)",
            "oklch(73.2% 0.186 53 / 0.502)",
            "cmyka(0%, 50%, 100%, 0%, 0.502)",
        ],
    ),
    (
        (0, 0, 0, 255),
        [
            "#000000",
            "rgb(0, 0, 0)",
            "rgb(0%, 0%, 0%)",
            "0.000, 0.000, 0.000",
            "hsl(0, 0%, 0%)",
            "hsv(0, 0%, 0%)",
            "oklch(0% 0 0)",
            "cmyk(0%, 0%, 0%, 100%)",
        ],
    ),
    (
        (255, 255, 255, 255),
        [
            "#FFFFFF",
            "rgb(255, 255, 255)",
            "rgb(100%, 100%, 100%)",
            "1.000, 1.000, 1.000",
            "hsl(0, 0%, 100%)",
            "hsv(0, 0%, 100%)",
            "oklch(100% 0 0)",
            "cmyk(0%, 0%, 0%, 0%)",
        ],
    ),
    (
        (0, 0, 0, 0),
        [
            "#00000000",
            "rgba(0, 0, 0, 0)",
            "rgba(0%, 0%, 0%, 0)",
            "0.000, 0.000, 0.000, 0",
            "hsla(0, 0%, 0%, 0)",
            "hsva(0, 0%, 0%, 0)",
            "oklch(0% 0 0 / 0)",
            "cmyka(0%, 0%, 0%, 100%, 0)",
        ],
    ),
    (
        (255, 0, 0, 255),
        [
            "#FF0000",
            "rgb(255, 0, 0)",
            "rgb(100%, 0%, 0%)",
            "1.000, 0.000, 0.000",
            "hsl(0, 100%, 50%)",
            "hsv(0, 100%, 100%)",
            "oklch(62.8% 0.258 29.2)",
            "cmyk(0%, 100%, 100%, 0%)",
        ],
    ),
];

#[test]
fn every_format_writes_the_table() {
    for &((r, g, b, a), want) in TABLE {
        let c = rgba(r, g, b, a);
        for (f, want) in Format::ALL.into_iter().zip(want) {
            assert_eq!(f.write(c), want, "{f:?} of {c:?}");
        }
    }
}

#[test]
fn every_format_reads_the_table() {
    for &((r, g, b, a), want) in TABLE {
        let c = rgba(r, g, b, a);
        for (f, text) in Format::ALL.into_iter().zip(want) {
            let p = parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert_eq!(p.format, f, "{text}");
            let d = off_by(f, p.color, c);
            assert!(
                d <= tolerance(f),
                "{text} came back as {:?}, off by {d}",
                p.color
            );
        }
    }
}

#[test]
fn alpha_appears_only_when_not_opaque() {
    let nearly = Color::new(1.0, 0.0, 0.0, 0.9999).unwrap_or(Color::BLACK);
    assert_eq!(Format::Hex.write(nearly), "#FF0000");
    assert_eq!(Format::Hsl.write(nearly), "hsl(0, 100%, 50%)");
    let half = Color::new(1.0, 0.0, 0.0, 0.5).unwrap_or(Color::BLACK);
    assert_eq!(Format::Hsl.write(half), "hsla(0, 100%, 50%, 0.5)");
    assert_eq!(Format::Oklch.write(half), "oklch(62.8% 0.258 29.2 / 0.5)");
}

#[test]
fn hue_never_reads_360() {
    // Hue 359.8 rounds up; the format wraps it to 0.
    let c = Color::rgb(1.0, 0.0, 0.003).unwrap_or(Color::BLACK);
    assert_eq!(Format::Hsl.write(c), "hsl(0, 100%, 50%)");
}

#[test]
fn ids_and_labels_are_stable() {
    let ids: Vec<_> = Format::ALL.iter().map(|f| f.id()).collect();
    assert_eq!(
        ids,
        [
            "hex",
            "rgb",
            "rgb_percent",
            "rgb_unit",
            "hsl",
            "hsv",
            "oklch",
            "cmyk"
        ]
    );
    let labels: Vec<_> = Format::ALL.iter().map(|f| f.label()).collect();
    assert_eq!(
        labels,
        [
            "HEX", "RGB", "RGB %", "RGB 0-1", "HSL", "HSV", "OKLCH", "CMYK"
        ]
    );
    for f in Format::ALL {
        assert_eq!(Format::from_id(f.id()), Some(f));
        let json = serde_json::to_string(&f).unwrap_or_default();
        assert_eq!(json, format!("\"{}\"", f.id()));
        assert_eq!(serde_json::from_str::<Format>(&json).ok(), Some(f));
    }
    assert_eq!(Format::from_id("HEX"), None);
    assert_eq!(Format::from_id(""), None);
}

#[test]
fn the_registry_lists_every_format_with_a_live_example() {
    let c = rgba(53, 132, 228, 255);
    let entries = list(c);
    assert_eq!(entries.len(), Format::ALL.len());
    for (e, f) in entries.iter().zip(Format::ALL) {
        assert_eq!(e.id, f.id());
        assert_eq!(e.label, f.label());
        assert_eq!(e.example, f.write(c));
    }
    let json = serde_json::to_value(&entries[0]).unwrap_or_default();
    assert_eq!(
        json,
        serde_json::json!({"id": "hex", "label": "HEX", "example": "#3584E4"})
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    #[test]
    fn every_format_reads_back(c in color()) {
        for f in Format::ALL {
            let text = f.write(c);
            let p = parse(&text).map_err(|e| TestCaseError::fail(format!("{text}: {e}")))?;
            prop_assert_eq!(p.format, f, "{}", text);
            let d = off_by(f, p.color, c);
            prop_assert!(d <= tolerance(f), "{} came back off by {}", text, d);
        }
    }

    #[test]
    fn eight_bit_colors_read_back_exactly(r: u8, g: u8, b: u8, a: u8) {
        let c = rgba(r, g, b, a);
        for f in [Format::Hex, Format::Rgb] {
            let p = parse(&f.write(c)).map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert_eq!(p.color.to_rgba8(), [r, g, b, a]);
        }
    }
}
