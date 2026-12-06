//! Model-preserving edits: hue survives zero saturation and black, and edits never drift.

use anchan_color::{Model, ModelColor};
use anchan_core::testing::proptest_cases;
use proptest::prelude::*;

use crate::support::{color, model};

/// A model, a starting color in it, and one of its channels.
fn edit_target() -> impl Strategy<Value = (ModelColor, usize)> {
    (model(), color()).prop_flat_map(|(m, c)| {
        let start = ModelColor::from_color(m, c);
        (Just(start), 0..m.channels().len())
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    #[test]
    fn a_thousand_edits_leave_other_channels_alone(
        (start, index) in edit_target(),
        values in prop::collection::vec(-500.0f64..500.0, 1000),
    ) {
        let mut c = start;
        for v in values {
            c = c.with_channel(index, v).map_err(|e| TestCaseError::fail(e.to_string()))?;
            for (i, (got, was)) in c.values().iter().zip(start.values()).enumerate() {
                if i != index {
                    prop_assert_eq!(got.to_bits(), was.to_bits(), "channel {} moved", i);
                }
            }
            prop_assert_eq!(c.alpha().to_bits(), start.alpha().to_bits());
        }
        // Putting the edited channel back restores the exact starting color.
        let back = c
            .with_channel(index, start.values()[index])
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(back, start);
        prop_assert_eq!(back.color(), start.color());
    }

    #[test]
    fn edited_values_stay_in_range((start, index) in edit_target(), v in any::<f64>()) {
        if let Ok(c) = start.with_channel(index, v) {
            for (value, ch) in c.values().iter().zip(c.model().channels()) {
                prop_assert!(*value >= ch.min && *value <= ch.max);
                if ch.wraps {
                    prop_assert!(*value < ch.max);
                }
            }
        } else {
            prop_assert!(v.is_nan() || v.is_infinite());
        }
    }
}

fn hsx(model: Model, values: [f64; 3]) -> ModelColor {
    ModelColor::new(model, &values, 1.0)
        .unwrap_or(ModelColor::from_color(model, anchan_core::Color::BLACK))
}

#[test]
fn hue_survives_zero_saturation() {
    for model in [Model::Hsl, Model::Hsv] {
        let start = hsx(model, [200.0, 0.7, 0.5]);
        let gray = start.with_channel(1, 0.0).unwrap_or(start);
        let gray_rgb = gray.color();
        assert_eq!(gray_rgb.r(), gray_rgb.g());
        assert_eq!(gray.values()[0], 200.0);
        assert_eq!(gray.with_channel(1, 0.7).ok(), Some(start));
    }
    let start = hsx(Model::Oklch, [0.6, 0.1, 200.0]);
    let gray = start.with_channel(1, 0.0).unwrap_or(start);
    assert_eq!(gray.values()[2], 200.0);
    assert_eq!(gray.with_channel(1, 0.1).ok(), Some(start));
}

#[test]
fn hue_and_saturation_survive_black() {
    let start = hsx(Model::Hsv, [45.0, 0.8, 0.9]);
    let black = start.with_channel(2, 0.0).unwrap_or(start);
    assert_eq!(black.color(), anchan_core::Color::BLACK);
    assert_eq!(&black.values()[..2], &[45.0, 0.8]);
    assert_eq!(black.with_channel(2, 0.9).ok(), Some(start));

    let start = hsx(Model::Hsl, [300.0, 0.6, 0.4]);
    let black = start.with_channel(2, 0.0).unwrap_or(start);
    assert_eq!(black.color(), anchan_core::Color::BLACK);
    assert_eq!(black.with_channel(2, 0.4).ok(), Some(start));
}
