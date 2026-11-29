//! The cursor readout.

use proptest::prelude::*;
use shade_core::testing::proptest_cases;
use shade_core::{PixelRect, ScaleFactor, ValueError};
use shade_measure::readout::GAP;
use shade_measure::{Orientation, Ruler, Side, readout};

fn ruler(orientation: Orientation, length: f64, scale: f64) -> Ruler {
    let scale = ScaleFactor::new(scale).unwrap();
    Ruler::new(orientation, length, 40.0, scale).unwrap()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn value_is_the_pointer_rounded_down() {
    let r = ruler(Orientation::Horizontal, 1000.0, 1.0);
    let out = readout(&r, 412.6, 20.0, 11.0).unwrap();
    assert_eq!(out.value, 412);
    assert_eq!(out.text, "412 px");
    assert_eq!(
        out.line,
        PixelRect {
            x: 412,
            y: 0,
            width: 1,
            height: 40
        }
    );
    assert_eq!(out.side, Side::After);
    // "412 px" is 6 chars of 0.6 em plus 0.7 em padding each end, 6 px after the line.
    assert!(
        close(out.rect.x(), 419.0) && close(out.rect.width(), 55.0),
        "{:?}",
        out.rect
    );
    assert!(
        close(out.rect.height(), 19.8) && close(out.rect.y(), 10.1),
        "{:?}",
        out.rect
    );
}

#[test]
fn the_box_flips_near_the_far_end() {
    let r = ruler(Orientation::Horizontal, 1000.0, 1.0);
    let out = readout(&r, 990.0, 20.0, 11.0).unwrap();
    assert_eq!(out.side, Side::Before);
    assert!(close(out.rect.x(), 990.0 - 6.0 - 55.0), "{:?}", out.rect);
    // The last spot that still fits after the line.
    let fits = readout(&r, 938.0, 20.0, 11.0).unwrap();
    assert_eq!(fits.side, Side::After);
    assert!(fits.rect.x() + fits.rect.width() <= 1000.0);
}

#[test]
fn vertical_readout_runs_down() {
    let r = ruler(Orientation::Vertical, 700.0, 2.0);
    let out = readout(&r, 20.0, 222.0, 11.0).unwrap();
    assert_eq!(out.value, 222);
    assert_eq!(
        out.line,
        PixelRect {
            x: 0,
            y: 444,
            width: 80,
            height: 2
        }
    );
    assert_eq!(out.side, Side::After);
    assert!(close(out.rect.y(), 444.0 + 2.0 + 12.0), "{:?}", out.rect);
    assert!(
        close(out.rect.height(), 39.6) && close(out.rect.width(), 110.0),
        "{:?}",
        out.rect
    );
    assert!(
        close(out.rect.x() + out.rect.width() / 2.0, 40.0),
        "centered across"
    );
    assert!(close(out.font_size, 22.0));

    let end = readout(&r, 20.0, 699.0, 11.0).unwrap();
    assert_eq!(end.side, Side::Before);
    assert!(end.rect.y() + end.rect.height() <= f64::from(r.physical_length()));
}

#[test]
fn the_line_matches_the_tick_at_1_5x() {
    let r = ruler(Orientation::Horizontal, 1000.0, 1.5);
    let ticks = shade_measure::layout(&r, 11.0).unwrap();
    let out = readout(&r, 250.3, 0.0, 11.0).unwrap();
    let tick = ticks.ticks.iter().find(|t| t.value == 250).unwrap().rect;
    assert_eq!(out.line.x, tick.x);
}

#[test]
fn a_pointer_past_either_end_shows_that_end() {
    let r = ruler(Orientation::Horizontal, 1000.0, 1.0);
    assert_eq!(readout(&r, -50.0, 0.0, 11.0).unwrap().value, 0);
    assert_eq!(readout(&r, -1e300, 0.0, 11.0).unwrap().value, 0);
    let far = readout(&r, 1e300, 0.0, 11.0).unwrap();
    assert_eq!(far.value, 1000);
    assert_eq!(far.line.x, 999);
    assert_eq!(far.side, Side::Before);
}

#[test]
fn a_box_wider_than_the_ruler_never_covers_the_line() {
    // "10 px" at 11 px is 41.8 px wide, longer than a 40 px ruler.
    let r = ruler(Orientation::Horizontal, 40.0, 1.0);
    for (pointer, side) in [
        (10.0, Side::After),
        (30.0, Side::Before),
        (0.0, Side::After),
    ] {
        let out = readout(&r, pointer, 0.0, 11.0).unwrap();
        assert_eq!(out.side, side, "{pointer}");
        let line = (
            f64::from(out.line.x),
            f64::from(out.line.x + out.line.width as i32),
        );
        let (start, end) = (out.rect.x(), out.rect.x() + out.rect.width());
        assert!(
            end <= line.0 || start >= line.1,
            "{pointer}: {:?} over {line:?}",
            out.rect
        );
    }
}

#[test]
fn hostile_pointers_and_fonts_are_refused() {
    let r = ruler(Orientation::Horizontal, 1000.0, 1.0);
    for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(readout(&r, v, 0.0, 11.0), Err(ValueError::NotFinite));
        assert_eq!(readout(&r, 0.0, v, 11.0), Err(ValueError::NotFinite));
        assert!(readout(&r, 0.0, 0.0, v).is_err());
    }
    assert_eq!(readout(&r, 0.0, 0.0, 0.0), Err(ValueError::OutOfRange));
    assert_eq!(readout(&r, 0.0, 0.0, 1e9), Err(ValueError::OutOfRange));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    #[test]
    fn any_pointer_gives_a_box_inside_the_length(
        vertical in any::<bool>(),
        length in 20.0f64..=16_384.0,
        scale in 0.125f64..=16.0,
        font in 6.0f64..=72.0,
        pointer in prop_oneof![any::<f64>(), -100.0f64..20_000.0],
    ) {
        let orientation = if vertical { Orientation::Vertical } else { Orientation::Horizontal };
        let r = Ruler::new(orientation, length, 40.0, ScaleFactor::new(scale).unwrap()).unwrap();
        let Ok(out) = readout(&r, pointer, pointer, font) else {
            prop_assert!(!pointer.is_finite());
            return Ok(());
        };
        prop_assert!(out.value <= r.max_value());
        let (start, len) = match orientation {
            Orientation::Horizontal => (out.rect.x(), out.rect.width()),
            Orientation::Vertical => (out.rect.y(), out.rect.height()),
        };
        let total = f64::from(r.physical_length());
        let (line, width) = match orientation {
            Orientation::Horizontal => (f64::from(out.line.x), f64::from(out.line.width)),
            Orientation::Vertical => (f64::from(out.line.y), f64::from(out.line.height)),
        };
        // Never over the line, and inside the length whenever one side has room.
        prop_assert!(start + len <= line || start >= line + width);
        let room = len + GAP * scale;
        if line - room >= 0.0 || line + width + room <= total {
            prop_assert!(start >= 0.0 && start + len <= total + 1e-9);
        }
    }
}
