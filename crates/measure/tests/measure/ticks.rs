//! The ruler geometry, tick layout and labels.

use proptest::prelude::*;
use shade_core::testing::proptest_cases;
use shade_core::{PixelRect, ScaleFactor, ValueError};
use shade_measure::{Edge, Orientation, Ruler, TickKind, TickLayout, layout};

const HOSTILE: [f64; 9] = [
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
    f64::MAX,
    f64::MIN,
    1e300,
    -1.0,
    0.0,
    1e9,
];

fn ruler(orientation: Orientation, length: f64, scale: f64) -> Ruler {
    let scale = ScaleFactor::new(scale).unwrap();
    Ruler::new(orientation, length, 40.0, scale).unwrap()
}

fn count(layout: &TickLayout, edge: Edge, kind: TickKind) -> usize {
    layout.on(edge).filter(|t| t.kind == kind).count()
}

fn tick(layout: &TickLayout, value: u32, edge: Edge) -> PixelRect {
    layout
        .ticks
        .iter()
        .find(|t| t.value == value && t.edge == edge)
        .unwrap()
        .rect
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn tick_counts_per_edge_at_every_scale_and_orientation() {
    for orientation in [Orientation::Horizontal, Orientation::Vertical] {
        for scale in [1.0, 1.5, 2.0] {
            let l = layout(&ruler(orientation, 1000.0, scale), 11.0).unwrap();
            assert_eq!(l.ticks.len(), 1002, "{orientation:?} {scale}");
            for edge in [Edge::Start, Edge::End] {
                assert_eq!(count(&l, edge, TickKind::Long), 21, "0, 50 .. 1000");
                assert_eq!(count(&l, edge, TickKind::Medium), 80);
                assert_eq!(count(&l, edge, TickKind::Short), 400);
            }
            let values: Vec<u32> = l.labels.iter().map(|l| l.value).collect();
            // 1000 would cross the far end, so it is left out.
            assert_eq!(values, (1..=9).map(|n| n * 100).collect::<Vec<_>>());
            assert_eq!(l.labels[0].text, "100");
        }
    }
}

#[test]
fn ticks_land_on_physical_pixels_horizontal() {
    // (scale, x of value 100, line width, thickness, long depth, short depth, medium depth)
    for (scale, x100, w, thick, long, short, medium) in [
        (1.0, 100, 1, 40, 10, 4, 7),
        (1.5, 150, 1, 60, 15, 6, 11),
        (2.0, 200, 2, 80, 20, 8, 14),
    ] {
        let r = ruler(Orientation::Horizontal, 1000.0, scale);
        assert_eq!(r.physical_size(), ((1000.0 * scale) as u32, thick));
        let l = layout(&r, 11.0).unwrap();
        assert_eq!(
            tick(&l, 100, Edge::Start),
            PixelRect {
                x: x100,
                y: 0,
                width: w,
                height: long
            }
        );
        let end = PixelRect {
            x: x100,
            y: (thick - long) as i32,
            width: w,
            height: long,
        };
        assert_eq!(tick(&l, 100, Edge::End), end);
        assert_eq!(tick(&l, 2, Edge::Start).height, short);
        assert_eq!(tick(&l, 10, Edge::Start).height, medium);
        assert_eq!(tick(&l, 0, Edge::Start).x, 0);
        // The last tick is kept inside the ruler.
        let last = tick(&l, 1000, Edge::Start);
        assert_eq!(last.x as u32 + last.width, r.physical_length());
    }
}

#[test]
fn ticks_land_on_physical_pixels_vertical() {
    for (scale, y100, w, thick, long) in [
        (1.0, 100, 1, 40, 10),
        (1.5, 150, 1, 60, 15),
        (2.0, 200, 2, 80, 20),
    ] {
        let r = ruler(Orientation::Vertical, 1000.0, scale);
        assert_eq!(r.physical_size(), (thick, (1000.0 * scale) as u32));
        let l = layout(&r, 11.0).unwrap();
        assert_eq!(
            tick(&l, 100, Edge::Start),
            PixelRect {
                x: 0,
                y: y100,
                width: long,
                height: w
            }
        );
        let end = PixelRect {
            x: (thick - long) as i32,
            y: y100,
            width: long,
            height: w,
        };
        assert_eq!(tick(&l, 100, Edge::End), end);
        let short = tick(&l, 998, Edge::Start);
        assert_eq!(short.y, (998.0 * scale) as i32);
    }
}

#[test]
fn ticks_at_1_5x_alternate_but_stay_even() {
    // Every 2 logical px is exactly 3 physical px at 1.5x.
    let l = layout(&ruler(Orientation::Horizontal, 100.0, 1.5), 11.0).unwrap();
    let xs: Vec<i32> = l.on(Edge::Start).map(|t| t.rect.x).collect();
    assert_eq!(&xs[..5], &[0, 3, 6, 9, 12]);
    assert!(xs.windows(2).all(|w| w[1] - w[0] == 3 || w[1] == 149));
}

#[test]
fn ticks_at_fractional_scale_are_on_whole_pixels() {
    // 1.25x: 2 px is 2.5 physical, so the gap alternates 2 and 3 and never blurs.
    let l = layout(&ruler(Orientation::Horizontal, 40.0, 1.25), 11.0).unwrap();
    let xs: Vec<i32> = l.on(Edge::Start).map(|t| t.rect.x).collect();
    assert_eq!(&xs[..6], &[0, 2, 5, 7, 10, 12]);
}

#[test]
fn labels_are_centered_on_their_tick() {
    let at_1x = layout(&ruler(Orientation::Horizontal, 1000.0, 1.0), 11.0).unwrap();
    let r = at_1x.labels[0].rect;
    // "100" is 3 digits of 0.6 em at 11 px, centered on the 1 px line at 100.
    assert!(close(r.width(), 19.8) && close(r.height(), 13.2), "{r:?}");
    assert!(
        close(r.x() + r.width() / 2.0, 100.5) && close(r.y(), 13.4),
        "{r:?}"
    );
    assert!(close(at_1x.labels[0].font_size, 11.0));

    let at_2x = layout(&ruler(Orientation::Horizontal, 1000.0, 2.0), 11.0).unwrap();
    let r = at_2x.labels[0].rect;
    assert!(
        close(r.width(), 39.6) && close(r.x() + r.width() / 2.0, 201.0),
        "{r:?}"
    );
    assert!(
        close(r.y(), 26.8) && close(at_2x.labels[0].font_size, 22.0),
        "{r:?}"
    );

    // Upright text on a vertical ruler: centered across, centered on the tick along.
    let vertical = layout(&ruler(Orientation::Vertical, 1000.0, 1.0), 11.0).unwrap();
    let r = vertical.labels[0].rect;
    assert!(close(r.width(), 19.8) && close(r.height(), 13.2), "{r:?}");
    assert!(
        close(r.x(), 10.1) && close(r.y() + r.height() / 2.0, 100.5),
        "{r:?}"
    );
}

#[test]
fn a_short_ruler_has_no_labels() {
    let l = layout(&ruler(Orientation::Horizontal, 99.0, 1.0), 11.0).unwrap();
    assert!(l.labels.is_empty());
    assert_eq!(l.on(Edge::Start).count(), 50, "0, 2 .. 98");
}

#[test]
fn kinds_follow_the_spacing() {
    assert_eq!(TickKind::at(0), Some(TickKind::Long));
    assert_eq!(TickKind::at(150), Some(TickKind::Long));
    assert_eq!(TickKind::at(30), Some(TickKind::Medium));
    assert_eq!(TickKind::at(4), Some(TickKind::Short));
    assert_eq!(TickKind::at(5), None);
}

#[test]
fn rotate_swaps_orientation() {
    assert_eq!(Orientation::Horizontal.rotated(), Orientation::Vertical);
    assert_eq!(Orientation::Vertical.rotated(), Orientation::Horizontal);
}

#[test]
fn hostile_lengths_and_thicknesses_are_refused() {
    let one = ScaleFactor::ONE;
    for v in HOSTILE {
        assert!(
            Ruler::new(Orientation::Horizontal, v, 40.0, one).is_err(),
            "length {v}"
        );
        assert!(
            Ruler::new(Orientation::Vertical, 1000.0, v, one).is_err(),
            "thickness {v}"
        );
    }
    let nan = Ruler::new(Orientation::Horizontal, f64::NAN, 40.0, one);
    assert_eq!(nan, Err(ValueError::NotFinite));
    let long = Ruler::new(Orientation::Horizontal, 1e9, 40.0, one);
    assert_eq!(long, Err(ValueError::OutOfRange));
    assert!(
        Ruler::new(
            Orientation::Horizontal,
            shade_measure::MAX_LENGTH,
            40.0,
            one
        )
        .is_ok()
    );
    assert!(
        Ruler::new(
            Orientation::Horizontal,
            shade_measure::MIN_LENGTH,
            40.0,
            one
        )
        .is_ok()
    );
}

#[test]
fn hostile_font_sizes_are_refused() {
    let r = ruler(Orientation::Horizontal, 1000.0, 1.0);
    for v in HOSTILE {
        assert!(layout(&r, v).is_err(), "{v}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    #[test]
    fn any_input_lays_out_inside_the_ruler_or_is_refused(
        vertical in any::<bool>(),
        length in prop_oneof![any::<f64>(), 0.0f64..20_000.0],
        thickness in prop_oneof![any::<f64>(), 0.0f64..300.0],
        scale in prop_oneof![any::<f64>(), 0.125f64..=16.0],
        font in prop_oneof![any::<f64>(), 0.0f64..100.0],
    ) {
        let orientation = if vertical { Orientation::Vertical } else { Orientation::Horizontal };
        let Ok(scale) = ScaleFactor::new(scale) else { return Ok(()) };
        let Ok(r) = Ruler::new(orientation, length, thickness, scale) else { return Ok(()) };
        let Ok(l) = layout(&r, font) else { return Ok(()) };
        let (w, h) = r.physical_size();
        let mut last = None;
        for t in l.on(Edge::Start).chain(l.on(Edge::End)) {
            prop_assert!(t.rect.x >= 0 && t.rect.y >= 0);
            prop_assert!(t.rect.x as u32 + t.rect.width <= w && t.rect.y as u32 + t.rect.height <= h);
        }
        for t in l.on(Edge::Start) {
            let along = match orientation { Orientation::Horizontal => t.rect.x, Orientation::Vertical => t.rect.y };
            if let Some(prev) = last {
                if scale.get() >= 1.0 { prop_assert!(along > prev) } else { prop_assert!(along >= prev) }
            }
            last = Some(along);
        }
        let length = f64::from(r.physical_length());
        for label in &l.labels {
            let (start, len) = match orientation {
                Orientation::Horizontal => (label.rect.x(), label.rect.width()),
                Orientation::Vertical => (label.rect.y(), label.rect.height()),
            };
            prop_assert!(start >= 0.0 && start + len <= length);
        }
    }
}
