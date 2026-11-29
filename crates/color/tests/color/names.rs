//! The color-name list and nearest-name lookup.

use proptest::prelude::*;
use shade_color::Oklab;
use shade_color::names::{self, distance_sq, find, nearest};
use shade_core::Color;
use shade_core::testing::proptest_cases;

use crate::support::color;

fn hex(s: &str) -> Color {
    // A bad literal reads as black, which the assertions then catch.
    let v = u32::from_str_radix(s, 16).unwrap_or(0);
    Color::from_rgba8((v >> 16) as u8, (v >> 8) as u8, v as u8, 255)
}

fn name_of(c: Color) -> &'static str {
    nearest(c).map_or("<none>", |n| n.name)
}

#[test]
fn list_is_the_bestof_set() {
    let all = names::names();
    assert_eq!(all.len(), 5000);
    assert!(all.iter().all(|n| !n.name.is_empty() && n.color.a() == 1.0));
    assert!(all.iter().all(|n| n.name.trim() == n.name));
}

#[test]
fn known_colors_get_their_names() {
    for (h, want) in [
        ("000000", "Black"),
        ("ffffff", "White"),
        ("ff0000", "Red"),
        ("00ff00", "Green"),
        ("0000ff", "Blue"),
        ("ffff00", "Yellow"),
        ("00ffff", "Cyan"),
        ("ff00ff", "Magenta"),
        ("808080", "Grey"),
        ("191970", "20000 Leagues Under the Sea"),
    ] {
        assert_eq!(name_of(hex(h)), want, "#{h}");
    }
}

#[test]
fn near_colors_get_the_nearest_name() {
    // A small nudge off a listed color still finds it.
    for (h, want) in [
        ("000000", "Black"),
        ("ffffff", "White"),
        ("ff0000", "Red"),
        ("808080", "Grey"),
        ("1e3442", "Blue Whale"),
    ] {
        let c = hex(h);
        let nudge = |v: f64| if v > 0.5 { v - 0.001 } else { v + 0.001 };
        let near = Color::rgb(nudge(c.r()), nudge(c.g()), c.b()).unwrap();
        assert_eq!(name_of(near), want, "#{h} nudged");
    }
    // A byte step can land on a closer neighbour: #fe0000 is "Fire Engine" (#fe0002).
    assert_eq!(name_of(hex("fe0000")), "Fire Engine");
}

#[test]
fn alpha_is_ignored() {
    let red = hex("ff0000").with_alpha(0.25).unwrap();
    assert_eq!(name_of(red), "Red");
}

#[test]
fn every_listed_color_names_itself() {
    for n in names::names() {
        assert_eq!(nearest(n.color).unwrap().name, n.name);
    }
}

#[test]
fn find_ignores_case_and_spaces() {
    assert_eq!(find(" blue whale ").unwrap().color, hex("1e3442"));
    assert_eq!(find("RED").unwrap().name, "Red");
    assert!(find("not a colour name").is_none());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    #[test]
    fn nearest_is_no_farther_than_any_entry(c in color()) {
        let lab = Oklab::from(c);
        let best = nearest(c).unwrap();
        let d = distance_sq(lab, best.lab);
        for n in names::names() {
            prop_assert!(d <= distance_sq(lab, n.lab));
        }
    }
}
