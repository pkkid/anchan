//! Shared fixtures.

use anchan_core::ScaleFactor;
use anchan_measure::{Orientation, Ruler};

/// A 40 px thick ruler.
pub fn ruler(orientation: Orientation, length: f64, scale: f64) -> Ruler {
    let scale = ScaleFactor::new(scale).unwrap();
    Ruler::new(orientation, length, 40.0, scale).unwrap()
}

/// True when two lengths agree to within float noise.
pub fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}
