//! The lenient parser: what it accepts, what it rejects, and that it never panics.

use anchan_color::parse::MAX_INPUT;
use anchan_color::{Format, Oklch, ParseError, map_oklch, parse};
use anchan_core::testing::proptest_cases;
use anchan_core::{Color, Error, ErrorCode};
use proptest::prelude::*;

/// Text that must parse, the 8-bit color it holds, and the format it is read as.
const ACCEPTS: &[(&str, [u8; 4], Format)] = &[
    // Hex, every length, any case, prefixed or bare.
    ("#f80", [255, 136, 0, 255], Format::Hex),
    ("#F808", [255, 136, 0, 136], Format::Hex),
    ("#ff8000", [255, 128, 0, 255], Format::Hex),
    ("#Ff800080", [255, 128, 0, 128], Format::Hex),
    ("0xFF8000", [255, 128, 0, 255], Format::Hex),
    ("ff8000", [255, 128, 0, 255], Format::Hex),
    ("f80", [255, 136, 0, 255], Format::Hex),
    ("  #ff8000  ", [255, 128, 0, 255], Format::Hex),
    // Hex anywhere in a string.
    ("color: #3584e4;", [53, 132, 228, 255], Format::Hex),
    (
        "accent = 0x3584e4 // blue",
        [53, 132, 228, 255],
        Format::Hex,
    ),
    ("the value 3584e4 is blue", [53, 132, 228, 255], Format::Hex),
    ("Farbe: #3584E4 – blau ✓", [53, 132, 228, 255], Format::Hex),
    // RGB in each scale, CSS old and new syntax, alpha in each form.
    ("rgb(255, 128, 0)", [255, 128, 0, 255], Format::Rgb),
    ("RGB(255 128 0)", [255, 128, 0, 255], Format::Rgb),
    ("rgba(255, 128, 0, 0.5)", [255, 128, 0, 128], Format::Rgb),
    ("rgb(255 128 0 / 50%)", [255, 128, 0, 128], Format::Rgb),
    ("rgba(255, 128, 0, 128)", [255, 128, 0, 128], Format::Rgb),
    ("rgb(100%, 50%, 0%)", [255, 128, 0, 255], Format::RgbPercent),
    ("rgb(1.0, 0.5, 0)", [255, 128, 0, 255], Format::RgbUnit),
    ("rgb(1, 1, 1)", [1, 1, 1, 255], Format::Rgb),
    ("rgb(300, -20, 0)", [255, 0, 0, 255], Format::Rgb),
    (
        "background: rgb(53, 132, 228);",
        [53, 132, 228, 255],
        Format::Rgb,
    ),
    ("rgb(53, 132, 228", [53, 132, 228, 255], Format::Rgb),
    // Bare lists.
    ("255, 128, 0", [255, 128, 0, 255], Format::Rgb),
    ("255 128 0 128", [255, 128, 0, 128], Format::Rgb),
    ("1.0 0.5 0.0", [255, 128, 0, 255], Format::RgbUnit),
    ("0.208, 0.518, 0.894", [53, 132, 228, 255], Format::RgbUnit),
    ("30° 100% 50%", [255, 128, 0, 255], Format::Hsl),
    // Labelled channels.
    ("r: 255 g: 128 b: 0", [255, 128, 0, 255], Format::Rgb),
    (
        "red=255, green=128, blue=0, alpha=0.5",
        [255, 128, 0, 128],
        Format::Rgb,
    ),
    ("R:1.0 G:0.5 B:0", [255, 128, 0, 255], Format::RgbUnit),
    ("b 0 g 128 r 255", [255, 128, 0, 255], Format::Rgb),
    ("h: 30 s: 100% l: 50%", [255, 128, 0, 255], Format::Hsl),
    (
        "hue 30deg, saturation 1, lightness 0.5",
        [255, 128, 0, 255],
        Format::Hsl,
    ),
    ("H 30 S 100 B 100", [255, 128, 0, 255], Format::Hsv),
    ("c 0% m 50% y 100% k 0%", [255, 128, 0, 255], Format::Cmyk),
    (
        "cyan=0 magenta=0.5 yellow=1 black=0",
        [255, 128, 0, 255],
        Format::Cmyk,
    ),
    // HSL, HSV, OKLCH and CMYK functions.
    ("hsl(30, 100%, 50%)", [255, 128, 0, 255], Format::Hsl),
    ("hsl(30deg 100% 50% / 0.5)", [255, 128, 0, 128], Format::Hsl),
    ("hsla(30, 1, 0.5, 50%)", [255, 128, 0, 128], Format::Hsl),
    ("hsl(390, 100, 50)", [255, 128, 0, 255], Format::Hsl),
    ("hsv(30, 100%, 100%)", [255, 128, 0, 255], Format::Hsv),
    ("hsb(30, 100%, 100%)", [255, 128, 0, 255], Format::Hsv),
    ("oklch(73.2% 0.186 53)", [255, 128, 0, 255], Format::Oklch),
    (
        "oklch(0.732 0.186 53 / 0.5)",
        [255, 128, 0, 128],
        Format::Oklch,
    ),
    (
        "oklch(73.2% 46.5% 53deg)",
        [255, 128, 0, 255],
        Format::Oklch,
    ),
    ("cmyk(0%, 50%, 100%, 0%)", [255, 128, 0, 255], Format::Cmyk),
    (
        "cmyka(0, 50, 100, 0, 0.5)",
        [255, 128, 0, 128],
        Format::Cmyk,
    ),
];

#[test]
fn accepts_every_supported_shape() {
    for &(text, want, format) in ACCEPTS {
        let p = parse(text).unwrap_or_else(|e| panic!("{text:?}: {e}"));
        assert_eq!(p.format, format, "{text:?}");
        let got = p.color.to_rgba8();
        let close = got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1);
        assert!(close, "{text:?} gave {got:?}, want {want:?}");
    }
}

#[test]
fn rejects_text_without_a_color() {
    let rejects = [
        "hello",
        "#12345",
        "#ggg",
        "0x12",
        "rgb(1, 2)",
        "rgb(0.5.5.5)",
        "rgb(123456)",
        "hsl(ff8000)",
        "rgb(1, 2, 3, 4, 5)",
        "rgb(none none none)",
        "hsl(30%, 50%, 50%)",
        "1, 2",
        "1 2 3 4 5",
        "the year 1999",
        "12345",
        "123456789",
        "abc0x123456",
        "deadbeefcafe",
        "r: 1 g: 2",
        "日本語のテキスト",
        "()",
        "#",
        "0x",
    ];
    for text in rejects {
        assert_eq!(parse(text), Err(ParseError::NotAColor), "{text:?}");
    }
}

#[test]
fn empty_and_huge_text_fail_with_their_own_error() {
    assert_eq!(parse(""), Err(ParseError::Empty));
    assert_eq!(parse(" \t\n "), Err(ParseError::Empty));
    let huge = format!("#ff0000{}", " ".repeat(MAX_INPUT));
    assert_eq!(parse(&huge), Err(ParseError::TooLong));
    let edge = format!("#ff0000{}", " ".repeat(MAX_INPUT - 7));
    assert!(parse(&edge).is_ok());
}

#[test]
fn errors_become_bad_params() {
    let e = Error::from(ParseError::NotAColor);
    assert_eq!(e.code, ErrorCode::BadParams);
    assert!(e.message.contains("no color"));
}

#[test]
fn a_function_wins_over_hex_and_hex_over_a_bare_list() {
    let p = parse("rgb(0, 0, 255) #ff0000").ok().map(|p| p.color);
    assert_eq!(p, Some(Color::from_rgba8(0, 0, 255, 255)));
    let p = parse("1 2 3 #ff0000").ok().map(|p| p.format);
    assert_eq!(p, Some(Format::Hex));
}

#[test]
fn rounded_oklch_near_a_primary_clips_instead_of_losing_chroma() {
    // This blue, written to 3 decimals, lands just outside sRGB. Gamut mapping the rounded
    // value would lower its chroma to rgb(0, 47, 233); clipping keeps it within a few steps.
    let c = Color::from_rgba8(0, 8, 255, 255);
    let text = Format::Oklch.write(c);
    assert_eq!(text, "oklch(45.5% 0.311 264.1)");
    let got = parse(&text).map(|p| p.color.to_rgba8()).unwrap_or_default();
    let steps = got
        .iter()
        .zip([0u8, 8, 255, 255])
        .map(|(g, w)| g.abs_diff(w));
    assert!(steps.max() <= Some(3), "{text} came back as {got:?}");

    let rounded = Oklch {
        l: 0.455,
        c: 0.311,
        h: 264.1,
    };
    let mapped = map_oklch(rounded, 1.0).map(|m| m.color.to_rgba8()).ok();
    assert_eq!(mapped, Some([0, 47, 233, 255]));
}

#[test]
fn oklch_far_outside_srgb_is_gamut_mapped() {
    let lch = Oklch {
        l: 0.7,
        c: 0.4,
        h: 30.0,
    };
    let want = map_oklch(lch, 1.0).map(|m| m.color).ok();
    assert_eq!(parse("oklch(70% 0.4 30)").ok().map(|p| p.color), want);
}

#[test]
fn hostile_inputs_do_not_panic() {
    let cases = [
        "9".repeat(MAX_INPUT),
        "#".repeat(MAX_INPUT),
        "rgb(".repeat(MAX_INPUT / 4),
        "0x".repeat(MAX_INPUT / 2),
        "-.".repeat(MAX_INPUT / 2),
        "°".repeat(MAX_INPUT / 2),
        "r: 1e999 g: 1 b: 1".to_owned(),
        format!("rgb({0}, {0}, {0})", "9".repeat(400)),
        format!("hsl({}, 50%, 50%)", "9".repeat(300)),
        "hsl(1e308, 50%, 50%)".to_owned(),
        "oklch(50% 99999999 30)".to_owned(),
        "\u{0}\u{fffd}\u{10ffff}".to_owned(),
    ];
    for text in &cases {
        // Any result is fine; reaching the next line is the test.
        let _ = parse(text);
    }
}

/// Text made of letters that are not hex digits, spaces, punctuation and non-ASCII: there is
/// no number and no hex digit in it, so it can never hold a color.
fn colorless() -> impl Strategy<Value = String> {
    "[g-zG-Z \\t,;:=()/#%°!?ßü日本語🎨]{0,200}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    #[test]
    fn any_text_never_panics(text in any::<String>()) {
        let _ = parse(&text);
    }

    #[test]
    fn long_text_never_panics(text in "\\PC{0,5000}") {
        if let Ok(p) = parse(&text) {
            prop_assert!(text.len() <= MAX_INPUT);
            prop_assert!(p.color.a() >= 0.0 && p.color.a() <= 1.0);
        }
    }

    #[test]
    fn color_like_text_never_panics(
        text in "[#0-9a-fA-Fxrgbhslvokcmy(),./%° :=-]{0,300}",
    ) {
        let _ = parse(&text);
    }

    #[test]
    fn colorless_text_is_an_error(text in colorless()) {
        prop_assert!(parse(&text).is_err(), "{:?} parsed", text);
    }
}
