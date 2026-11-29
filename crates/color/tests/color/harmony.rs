//! Harmonies.

use proptest::prelude::*;
use shade_color::{Harmony, Oklch};
use shade_core::Color;
use shade_core::testing::proptest_cases;

use crate::support::color;

fn hue_gap(a: f64, b: f64) -> f64 {
    ((a - b + 540.0) % 360.0 - 180.0).abs()
}

#[test]
fn offsets_per_harmony() {
    assert_eq!(Harmony::Complement.offsets(), &[0.0, 180.0]);
    assert_eq!(Harmony::Analogous.offsets(), &[0.0, -30.0, 30.0]);
    assert_eq!(Harmony::Triadic.offsets(), &[0.0, 120.0, 240.0]);
    assert_eq!(Harmony::Split.offsets(), &[0.0, 150.0, 210.0]);
}

#[test]
fn ids_round_trip() {
    for h in Harmony::ALL {
        assert_eq!(Harmony::from_id(h.id()), Some(h));
    }
    assert_eq!(Harmony::from_id("tetradic"), None);
}

#[test]
fn in_gamut_harmony_hues_are_exact() {
    // A soft color: every turn of it fits in sRGB, so nothing is gamut mapped.
    let base = Oklch {
        l: 0.7,
        c: 0.05,
        h: 30.0,
    };
    let c = base.to_color(0.5).unwrap();
    let base = Oklch::from(c);
    let want = [
        (Harmony::Complement, vec![30.0, 210.0]),
        (Harmony::Analogous, vec![30.0, 0.0, 60.0]),
        (Harmony::Triadic, vec![30.0, 150.0, 270.0]),
        (Harmony::Split, vec![30.0, 180.0, 240.0]),
    ];
    for (h, hues) in want {
        let colors = h.colors(c).unwrap();
        assert_eq!(colors.len(), hues.len(), "{h:?}");
        assert_eq!(colors[0], c);
        for (got, hue) in colors.iter().zip(hues) {
            let lch = Oklch::from(*got);
            assert!(hue_gap(lch.h, hue) < 1e-6, "{h:?}: {} vs {hue}", lch.h);
            assert!((lch.l - base.l).abs() < 1e-9);
            assert!((lch.c - base.c).abs() < 1e-9);
            assert_eq!(got.a(), 0.5);
        }
    }
}

#[test]
fn red_complement_is_cyan_ish() {
    let red = Color::rgb(1.0, 0.0, 0.0).unwrap();
    let comp = Harmony::Complement.colors(red).unwrap()[1];
    assert!(comp.g() > comp.r() && comp.b() > comp.r(), "{comp:?}");
}

#[test]
fn gray_harmonies_are_gray() {
    let gray = Color::rgb(0.4, 0.4, 0.4).unwrap();
    for h in Harmony::ALL {
        for c in h.colors(gray).unwrap() {
            assert!(
                (c.r() - 0.4).abs() < 1e-9 && (c.b() - 0.4).abs() < 1e-9,
                "{h:?} {c:?}"
            );
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    #[test]
    fn harmony_hues_follow_the_offsets(c in color()) {
        let base = Oklch::from(c);
        for h in Harmony::ALL {
            let colors = h.colors(c).map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert_eq!(colors.len(), h.offsets().len());
            prop_assert!(colors[0] == c);
            for (got, off) in colors.iter().zip(h.offsets()) {
                let lch = Oklch::from(*got);
                prop_assert!(got.a() == c.a());
                prop_assert!((lch.l - base.l).abs() < 1e-6, "lightness {} became {}", base.l, lch.l);
                prop_assert!(lch.c <= base.c + 1e-6);
                if lch.c > 0.01 {
                    let want = (base.h + off).rem_euclid(360.0);
                    prop_assert!(hue_gap(lch.h, want) < 1e-3, "{:?}: hue {} vs {}", h, lch.h, want);
                }
            }
        }
    }
}
