//! Shared strategies and helpers.

use anchan_color::convert::SRGB_KNEE;
use anchan_color::{Model, ModelColor};
use anchan_core::Color;
use proptest::prelude::*;

/// Round trips must come back this close.
pub const ROUND_TRIP: f64 = 1e-9;

/// One sRGB channel, with the edges (0 and 1) and near-edges drawn often.
pub fn channel() -> impl Strategy<Value = f64> {
    prop_oneof![
        3 => 0.0f64..=1.0,
        1 => prop::sample::select(vec![0.0, 1.0, 1e-12, 1.0 - 1e-12, 0.04045, SRGB_KNEE, 0.5]),
    ]
}

/// Any opaque or translucent sRGB color.
pub fn color() -> impl Strategy<Value = Color> {
    (channel(), channel(), channel(), channel())
        .prop_map(|(r, g, b, a)| Color::new(r, g, b, a).unwrap_or(Color::BLACK))
}

/// A color from 8-bit channels.
pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::from_rgba8(r, g, b, a)
}

/// Any model.
pub fn model() -> impl Strategy<Value = Model> {
    prop::sample::select(Model::ALL.to_vec())
}

/// The largest per-channel difference, alpha included.
pub fn distance(a: Color, b: Color) -> f64 {
    [a.r() - b.r(), a.g() - b.g(), a.b() - b.b(), a.a() - b.a()]
        .iter()
        .fold(0.0, |m, d| m.max(d.abs()))
}

/// Every color on an evenly spaced grid, `steps + 1` values per channel.
pub fn grid(steps: u32) -> impl Iterator<Item = Color> {
    let v = move |i: u32| f64::from(i) / f64::from(steps);
    (0..=steps).flat_map(move |r| {
        (0..=steps)
            .flat_map(move |g| (0..=steps).filter_map(move |b| Color::rgb(v(r), v(g), v(b)).ok()))
    })
}

/// Converts through `model` and back.
pub fn through(model: Model, c: Color) -> Color {
    ModelColor::from_color(model, c).color()
}
