//! Snapping: Shift to 15 degree steps, squares, from the center, and image edges.
#![cfg(test)]

use proptest::prelude::*;
use shade_canvas::display::GuideKind;
use shade_canvas::snapping::{
    ANGLE_STEP_DEGREES, drag_rect, snap_angle, snap_point_to_edges, snap_rect_to_edges, snap_square,
};
use shade_core::geometry::MAX_COORD;
use shade_core::testing::proptest_cases;
use shade_core::{Point, Rect};

fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y).unwrap()
}

fn close(a: Point, b: Point) -> bool {
    (a.x() - b.x()).abs() < 1e-9 && (a.y() - b.y()).abs() < 1e-9
}

#[test]
fn shift_snaps_to_fifteen_degree_steps_and_keeps_the_length() {
    let o = pt(0.0, 0.0);
    // 7 degrees rounds down to 0, 8 up to 15, both 100 px long.
    let at = |deg: f64| {
        let r = deg.to_radians();
        pt(100.0 * r.cos(), 100.0 * r.sin())
    };
    assert_eq!(snap_angle(o, at(7.0), ANGLE_STEP_DEGREES), pt(100.0, 0.0));
    assert!(close(snap_angle(o, at(8.0), ANGLE_STEP_DEGREES), at(15.0)));
    assert!(close(
        snap_angle(o, at(-52.0), ANGLE_STEP_DEGREES),
        at(-45.0)
    ));
    // Straight down and straight left land exactly on the axis.
    let down = snap_angle(o, pt(3.0, 50.0), ANGLE_STEP_DEGREES);
    assert_eq!(down.x(), 0.0);
    assert!((down.y() - 2509.0f64.sqrt()).abs() < 1e-9);
    assert_eq!(snap_angle(pt(10.0, 10.0), pt(-90.0, 12.0), 15.0).y(), 10.0);
    // Every result is a multiple of 15 degrees.
    for i in 0..360 {
        let p = snap_angle(o, at(f64::from(i) + 0.3), ANGLE_STEP_DEGREES);
        let deg = p.y().atan2(p.x()).to_degrees();
        let steps = deg / 15.0;
        assert!((steps - steps.round()).abs() < 1e-9, "{i}: {deg}");
    }
    // A zero-length line or a bad step leaves the point alone.
    assert_eq!(snap_angle(o, o, 15.0), o);
    assert_eq!(snap_angle(o, pt(3.0, 4.0), f64::NAN), pt(3.0, 4.0));
    assert_eq!(snap_angle(o, pt(3.0, 4.0), 0.0), pt(3.0, 4.0));
}

#[test]
fn shift_makes_squares_and_alt_draws_from_the_center() {
    let a = pt(10.0, 10.0);
    assert_eq!(snap_square(a, pt(40.0, 20.0)), pt(40.0, 40.0));
    assert_eq!(snap_square(a, pt(0.0, 50.0)), pt(-30.0, 50.0));
    assert_eq!(
        drag_rect(a, pt(40.0, 20.0), false, false),
        Rect::new(10.0, 10.0, 30.0, 10.0).unwrap()
    );
    assert_eq!(
        drag_rect(a, pt(40.0, 20.0), true, false),
        Rect::new(10.0, 10.0, 30.0, 30.0).unwrap()
    );
    assert_eq!(
        drag_rect(a, pt(40.0, 20.0), false, true),
        Rect::new(-20.0, 0.0, 60.0, 20.0).unwrap()
    );
    assert_eq!(
        drag_rect(a, pt(40.0, 20.0), true, true),
        Rect::new(-20.0, -20.0, 60.0, 60.0).unwrap()
    );
}

#[test]
fn points_and_boxes_snap_to_the_image_edges_and_center() {
    let image = Rect::new(0.0, 0.0, 200.0, 100.0).unwrap();
    let (p, guides) = snap_point_to_edges(pt(5.0, 47.0), image, 8.0);
    assert_eq!(p, pt(0.0, 50.0));
    assert_eq!(guides.len(), 2);
    assert!(guides.iter().all(|g| g.kind == GuideKind::Snap));
    let (p, guides) = snap_point_to_edges(pt(30.0, 30.0), image, 8.0);
    assert_eq!((p, guides.len()), (pt(30.0, 30.0), 0));
    // A box whose right edge is 3 px short of the image's right edge moves 3 px.
    let r = Rect::new(150.0, 30.0, 47.0, 10.0).unwrap();
    let (dx, dy, guides) = snap_rect_to_edges(r, image, 8.0);
    assert_eq!((dx, dy, guides.len()), (3.0, 0.0, 1));
    // A bad distance never snaps.
    assert_eq!(
        snap_point_to_edges(pt(1.0, 1.0), image, f64::NAN).0,
        pt(1.0, 1.0)
    );
}

fn coord() -> impl Strategy<Value = f64> {
    prop_oneof![3 => -1e4f64..1e4, 1 => Just(MAX_COORD), 1 => Just(-MAX_COORD), 1 => Just(0.0)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    /// Snapping at the edge of core's range always yields valid points and boxes.
    #[test]
    fn snapping_extreme_points_stays_in_range(
        (ax, ay, bx, by) in (coord(), coord(), coord(), coord()),
        step in prop_oneof![Just(15.0), Just(f64::INFINITY), Just(-1.0), 0.001f64..360.0],
        square: bool,
        centered: bool,
    ) {
        let (a, b) = (pt(ax, ay), pt(bx, by));
        let s = snap_angle(a, b, step);
        prop_assert!(s.x().abs() <= MAX_COORD && s.y().abs() <= MAX_COORD);
        let q = snap_square(a, b);
        prop_assert!(q.x().abs() <= MAX_COORD && q.y().abs() <= MAX_COORD);
        let r = drag_rect(a, b, square, centered);
        prop_assert!(r.width() <= MAX_COORD && r.height() <= MAX_COORD);
        let _ = snap_point_to_edges(b, r, 8.0);
        let _ = snap_rect_to_edges(r, r, 8.0);
    }
}
