//! `PortalSampler` over the fake portal from `screenshot.rs`: colors and error codes.

use anchan_core::{Color, ErrorCode};
use anchan_platform::ColorSampler;
use anchan_platform_linux::pick_color::color_of;
use anchan_platform_linux::{Parent, PortalSampler};

use super::common::failures;
use super::screenshot::Fake;

#[test]
fn a_picked_color_comes_back_as_srgb() {
    let fake = Fake::answering_color([1.0, 0.5, 0.0]);
    let mut sampler = PortalSampler::new(fake.clone());
    sampler.set_parent(Some(Parent::Wayland("anchan".into())));
    let color = sampler.pick().unwrap();
    assert_eq!(color, Color::rgb(1.0, 0.5, 0.0).unwrap());
    assert_eq!(color.a(), 1.0);

    let calls = fake.lock().color_calls.clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].parent, Some(Parent::Wayland("anchan".into())));
}

#[test]
fn cancel_denial_and_a_missing_portal_map_to_their_codes() {
    for (failure, code) in failures() {
        let err = PortalSampler::new(Fake::failing(failure.clone()))
            .pick()
            .unwrap_err();
        assert_eq!(err.code, code, "{failure:?}");
    }
}

#[test]
fn rounding_overshoot_is_clamped_and_nan_is_refused() {
    assert_eq!(
        color_of([1.000_000_1, -0.000_000_1, 0.25]).unwrap(),
        Color::rgb(1.0, 0.0, 0.25).unwrap()
    );
    for bad in [[f64::NAN, 0.0, 0.0], [0.0, f64::INFINITY, 0.0]] {
        assert_eq!(color_of(bad).unwrap_err().code, ErrorCode::Io);
    }
}
