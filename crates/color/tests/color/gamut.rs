//! OKLCH to sRGB gamut mapping.

use anchan_color::gamut::GAMUT_EPS;
use anchan_color::{Model, ModelColor, Oklch, map_oklch};
use anchan_core::testing::proptest_cases;
use proptest::prelude::*;

use crate::support::{ROUND_TRIP, color, distance, grid};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    #[test]
    fn srgb_colors_are_in_gamut(c in color()) {
        let m = map_oklch(Oklch::from(c), c.a()).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(m.in_gamut, "{:?}", c);
        prop_assert!(distance(m.color, c) < ROUND_TRIP);
    }

    #[test]
    fn mapping_keeps_lightness_and_hue(l in 0.01f64..0.99, c in 0.0f64..0.4, h in 0.0f64..360.0) {
        let lch = Oklch { l, c, h };
        let m = map_oklch(lch, 1.0).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let got = Oklch::from(m.color);
        prop_assert!((got.l - l).abs() < 1e-6, "lightness {} became {}", l, got.l);
        prop_assert!(got.c <= c + 1e-6);
        if got.c > 0.01 {
            let dh = ((got.h - h + 540.0) % 360.0 - 180.0).abs();
            prop_assert!(dh < 1e-3, "hue {} became {}", h, got.h);
        }
        if m.in_gamut {
            prop_assert!((got.c - c).abs() < 1e-6);
        } else {
            // The result sits on the gamut edge: a little more chroma no longer fits.
            let more = Oklch { c: got.c + 1e-6, ..got };
            let out = map_oklch(more, 1.0).map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert!(!out.in_gamut);
        }
    }
}

#[test]
fn known_out_of_gamut_colors_are_flagged() {
    // Bright, saturated cyan beyond sRGB, and a saturated near-white.
    for lch in [
        Oklch {
            l: 0.9,
            c: 0.3,
            h: 195.0,
        },
        Oklch {
            l: 0.98,
            c: 0.2,
            h: 30.0,
        },
    ] {
        let m = map_oklch(lch, 1.0);
        assert!(matches!(m, Ok(m) if !m.in_gamut), "{lch:?}");
    }
    let edit = ModelColor::new(Model::Oklch, &[0.9, 0.3, 195.0], 1.0);
    assert!(matches!(edit, Ok(e) if !e.in_gamut()));
    const { assert!(GAMUT_EPS < ROUND_TRIP) };
}

#[test]
fn every_grid_color_is_in_gamut() {
    for c in grid(8) {
        for model in [Model::Oklab, Model::Oklch] {
            assert!(
                ModelColor::from_color(model, c).in_gamut(),
                "{model:?} {c:?}"
            );
        }
    }
}

#[test]
fn chroma_past_a_primary_maps_back_to_it() {
    // On a primary's hue the gamut leaves the ray and touches back at the primary, so a
    // single bisection from gray would stop well short of it.
    let vertices = [
        (1.0, 0.0, 0.0),
        (0.0, 1.0, 0.0),
        (0.0, 0.0, 1.0),
        (1.0, 1.0, 0.0),
        (0.0, 1.0, 1.0),
        (1.0, 0.0, 1.0),
    ];
    for (r, g, b) in vertices {
        let Ok(vertex) = anchan_core::Color::rgb(r, g, b) else {
            continue;
        };
        let lch = Oklch::from(vertex);
        for extra in [1e-6, 0.001, 0.01, 0.05] {
            let m = map_oklch(
                Oklch {
                    c: lch.c + extra,
                    ..lch
                },
                1.0,
            );
            let Ok(m) = m else {
                panic!("{vertex:?} failed");
            };
            assert!(!m.in_gamut);
            let got = Oklch::from(m.color);
            assert!(
                got.c >= lch.c - 1e-9,
                "{vertex:?} +{extra}: chroma {} < {}",
                got.c,
                lch.c
            );
            assert!(
                distance(m.color, vertex) < 1e-6,
                "{vertex:?} +{extra}: {:?}",
                m.color
            );
        }
    }
}

#[test]
fn near_black_out_of_gamut_is_flagged() {
    let lch = Oklch {
        l: 0.00001,
        c: 0.0004,
        h: 30.0,
    };
    let m = map_oklch(lch, 1.0);
    assert!(matches!(m, Ok(m) if !m.in_gamut), "{m:?}");
    if let Ok(m) = m {
        let got = Oklch::from(m.color);
        assert!((got.l - lch.l).abs() < 1e-9, "lightness {}", got.l);
    }
    // Black itself and true near-black grays still fit.
    for l in [0.0, 1e-9, 1e-5] {
        let m = map_oklch(Oklch { l, c: 0.0, h: 0.0 }, 1.0);
        assert!(matches!(m, Ok(m) if m.in_gamut), "gray {l}");
    }
}
