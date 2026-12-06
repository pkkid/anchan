//! Tints and shades.

use anchan_color::tints::{DEFAULT_STEPS, MAX_STEPS};
use anchan_color::{Oklch, tints_and_shades};
use anchan_core::Color;
use anchan_core::testing::proptest_cases;
use proptest::prelude::*;

use crate::support::{color, distance};

/// The signed hue difference folded into `0..=180`.
fn hue_gap(a: f64, b: f64) -> f64 {
    ((a - b + 540.0) % 360.0 - 180.0).abs()
}

#[test]
fn eleven_steps_center_on_the_color() {
    let c = Color::from_rgba8(0x33, 0x66, 0xcc, 255);
    let ramp = tints_and_shades(c, DEFAULT_STEPS).unwrap();
    assert_eq!(ramp.len(), 11);
    assert_eq!(ramp[5], c);
    let base = Oklch::from(c);
    // Tints step evenly toward white, shades toward black, both ends left out.
    for (i, got) in ramp.iter().enumerate() {
        let want = if i < 5 {
            base.l + (1.0 - base.l) * (5 - i) as f64 / 6.0
        } else {
            base.l * (1.0 - (i - 5) as f64 / 6.0)
        };
        let l = Oklch::from(*got).l;
        assert!((l - want).abs() < 1e-6, "step {i}: {l} vs {want}");
    }
}

#[test]
fn small_counts() {
    let c = Color::from_rgba8(200, 40, 90, 255);
    assert!(tints_and_shades(c, 0).unwrap().is_empty());
    assert_eq!(tints_and_shades(c, 1).unwrap(), vec![c]);
    let two = tints_and_shades(c, 2).unwrap();
    assert_eq!(two.len(), 2);
    assert_eq!(two[1], c);
    assert!(Oklch::from(two[0]).l > Oklch::from(c).l);
    assert_eq!(tints_and_shades(c, MAX_STEPS).unwrap().len(), MAX_STEPS);
    assert!(tints_and_shades(c, MAX_STEPS + 1).is_err());
    assert!(tints_and_shades(c, usize::MAX).is_err());
    let ten = tints_and_shades(c, 10).unwrap();
    assert_eq!(ten[5], c, "an even count has one more tint than shades");
}

#[test]
fn gray_ramps_stay_gray() {
    let gray = Color::rgb(0.5, 0.5, 0.5).unwrap();
    for c in tints_and_shades(gray, DEFAULT_STEPS).unwrap() {
        assert!(
            (c.r() - c.g()).abs() < 1e-9 && (c.g() - c.b()).abs() < 1e-9,
            "{c:?}"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    #[test]
    fn ramp_runs_light_to_dark_and_keeps_hue(c in color(), steps in 0usize..24) {
        let ramp = tints_and_shades(c, steps).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(ramp.len(), steps);
        if steps == 0 {
            return Ok(());
        }
        prop_assert!(distance(ramp[steps / 2], c) == 0.0);
        let base = Oklch::from(c);
        let lch: Vec<Oklch> = ramp.iter().map(|&x| Oklch::from(x)).collect();
        for pair in lch.windows(2) {
            // Strictly darker each step, unless the base is already black or white.
            prop_assert!(pair[1].l < pair[0].l || base.l < 1e-6 || base.l > 1.0 - 1e-6,
                "{} then {}", pair[0].l, pair[1].l);
        }
        for (x, l) in ramp.iter().zip(&lch) {
            prop_assert!(x.a() == c.a());
            if l.c > 0.01 && base.c > 0.01 {
                prop_assert!(hue_gap(l.h, base.h) < 1e-3, "hue {} became {}", base.h, l.h);
            }
        }
    }
}
