//! Round trips and reference values for every model.

use anchan_color::convert::{linear_to_srgb, srgb_to_linear};
use anchan_color::{Cmyk, Hsl, Hsv, LinearRgb, Model, Oklab, Oklch};
use anchan_core::Color;
use anchan_core::testing::proptest_cases;
use proptest::prelude::*;

use crate::support::{ROUND_TRIP, color, distance, grid, through};

/// Each model's own conversion functions, there and back.
fn direct(model: Model, c: Color) -> Color {
    let a = c.a();
    let back = match model {
        Model::Rgb => Ok(c),
        Model::Hsl => Hsl::from(c).to_color(a),
        Model::Hsv => Hsv::from(c).to_color(a),
        Model::Cmyk => Cmyk::from(c).to_color(a),
        Model::Oklab => Oklab::from(c).to_color(a),
        Model::Oklch => Oklch::from(c).to_color(a),
    };
    back.unwrap_or(Color::TRANSPARENT)
}

fn linear(c: Color) -> Color {
    LinearRgb::from(c)
        .to_color(c.a())
        .unwrap_or(Color::TRANSPARENT)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    #[test]
    fn every_model_round_trips(c in color()) {
        for model in Model::ALL {
            let d = distance(direct(model, c), c);
            prop_assert!(d < ROUND_TRIP, "{model:?} {c:?} off by {d}");
            let d = distance(through(model, c), c);
            prop_assert!(d < ROUND_TRIP, "ModelColor {model:?} {c:?} off by {d}");
        }
        prop_assert!(distance(linear(c), c) < ROUND_TRIP);
    }

    #[test]
    fn transfer_curve_round_trips(v in 0.0f64..=1.0) {
        prop_assert!((linear_to_srgb(srgb_to_linear(v)) - v).abs() < 1e-15);
    }
}

#[test]
fn every_model_round_trips_on_a_grid() {
    // 4913 colors, edges and corners included.
    for c in grid(16) {
        for model in Model::ALL {
            let d = distance(direct(model, c), c);
            assert!(d < ROUND_TRIP, "{model:?} {c:?} off by {d}");
        }
        assert!(distance(linear(c), c) < ROUND_TRIP);
    }
}

#[test]
fn repeated_round_trips_do_not_drift() {
    let start = Color::new(0.123_456_789, 0.876_543_21, 0.5, 0.75).unwrap_or(Color::BLACK);
    for model in Model::ALL {
        let mut c = start;
        for _ in 0..1000 {
            c = through(model, c);
        }
        let d = distance(c, start);
        assert!(d < ROUND_TRIP, "{model:?} drifted by {d}");
    }
}

fn rgb(r: f64, g: f64, b: f64) -> Color {
    Color::rgb(r, g, b).unwrap_or(Color::TRANSPARENT)
}

fn close<const N: usize>(got: [f64; N], want: [f64; N], tol: f64) {
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() <= tol, "got {got:?}, want {want:?}");
    }
}

#[test]
fn hsl_reference_values() {
    let cases = [
        (rgb(1.0, 0.0, 0.0), [0.0, 1.0, 0.5]),
        (rgb(0.0, 1.0, 0.0), [120.0, 1.0, 0.5]),
        (rgb(0.0, 0.0, 1.0), [240.0, 1.0, 0.5]),
        (rgb(0.2, 0.4, 0.6), [210.0, 0.5, 0.4]),
        (rgb(1.0, 0.0, 0.5), [330.0, 1.0, 0.5]),
        (rgb(0.5, 0.5, 0.5), [0.0, 0.0, 0.5]),
        (Color::WHITE, [0.0, 0.0, 1.0]),
        (Color::BLACK, [0.0, 0.0, 0.0]),
    ];
    for (c, want) in cases {
        let v = Hsl::from(c);
        close([v.h, v.s, v.l], want, 1e-12);
    }
}

#[test]
fn hsv_reference_values() {
    let cases = [
        (rgb(1.0, 1.0, 0.0), [60.0, 1.0, 1.0]),
        (rgb(0.0, 1.0, 1.0), [180.0, 1.0, 1.0]),
        (rgb(0.2, 0.4, 0.6), [210.0, 2.0 / 3.0, 0.6]),
        (rgb(0.5, 0.25, 0.25), [0.0, 0.5, 0.5]),
        (Color::WHITE, [0.0, 0.0, 1.0]),
        (Color::BLACK, [0.0, 0.0, 0.0]),
    ];
    for (c, want) in cases {
        let v = Hsv::from(c);
        close([v.h, v.s, v.v], want, 1e-12);
    }
}

#[test]
fn cmyk_reference_values() {
    let cases = [
        (rgb(1.0, 0.0, 0.0), [0.0, 1.0, 1.0, 0.0]),
        (rgb(0.2, 0.4, 0.6), [2.0 / 3.0, 1.0 / 3.0, 0.0, 0.4]),
        (Color::WHITE, [0.0, 0.0, 0.0, 0.0]),
        (Color::BLACK, [0.0, 0.0, 0.0, 1.0]),
    ];
    for (c, want) in cases {
        let v = Cmyk::from(c);
        for (g, w) in [v.c, v.m, v.y, v.k].iter().zip(want) {
            assert!((g - w).abs() < 1e-12, "{c:?}: got {v:?}");
        }
    }
}

#[test]
fn linear_reference_values() {
    let v = LinearRgb::from(rgb(0.5, 0.04, 1.0));
    close(
        [v.r, v.g, v.b],
        [0.214_041_140_482_232_55, 0.04 / 12.92, 1.0],
        1e-15,
    );
    // The standard's own knee, within 1e-8 of its quoted value.
    let v = LinearRgb::from(rgb(0.04045, 0.0, 0.0));
    assert!((v.r - 0.04045 / 12.92).abs() < 1e-8);
}

#[test]
fn oklab_and_oklch_reference_values() {
    // Published values from CSS Color 4 and Ottosson's OKLab post, rounded to 5 places.
    let cases = [
        (
            rgb(1.0, 0.0, 0.0),
            [0.62796, 0.22486, 0.12585],
            [0.62796, 0.25768, 29.2339],
        ),
        (
            rgb(0.0, 1.0, 0.0),
            [0.86644, -0.23389, 0.17950],
            [0.86644, 0.29483, 142.4953],
        ),
        (
            rgb(0.0, 0.0, 1.0),
            [0.45201, -0.03246, -0.31153],
            [0.45201, 0.31321, 264.0520],
        ),
        (Color::WHITE, [1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
        (Color::BLACK, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
    ];
    for (c, lab, lch) in cases {
        let v = Oklab::from(c);
        close([v.l, v.a, v.b], lab, 1e-5);
        let v = Oklch::from(c);
        close([v.l, v.c], [lch[0], lch[1]], 1e-5);
        assert!((v.h - lch[2]).abs() < 1e-3, "{c:?} hue {}", v.h);
    }
}

#[test]
fn grays_have_no_chroma_or_hue() {
    for v in [0.0, 0.1, 0.5, 0.9, 1.0] {
        let lch = Oklch::from(rgb(v, v, v));
        assert!(lch.c < 1e-12, "gray {v}: chroma {}", lch.c);
        assert_eq!(lch.h, 0.0);
    }
}
