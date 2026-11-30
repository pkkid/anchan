//! The color-name list and nearest-name lookup.

use proptest::prelude::*;
use shade_color::Oklab;
use shade_color::names::{self, distance_sq, nearest};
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

/// The checked-in deny-list, read here on its own so the test does not trust the module.
const DENY_FILE: &str = include_str!("../../data/color-names-deny.txt");

/// The upstream list with its colors, denied rows included.
const LIST_FILE: &str = include_str!("../../data/color-names.csv");

fn denied() -> Vec<&'static str> {
    DENY_FILE
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

/// The color each denied name stood for in the upstream list.
fn denied_colors() -> Vec<(&'static str, Color)> {
    let deny = denied();
    LIST_FILE
        .lines()
        .skip(1)
        .filter_map(|line| {
            let (name, h) = line.rsplit_once(',')?;
            let name = name.trim();
            deny.contains(&name)
                .then(|| (name, hex(h.trim().trim_start_matches('#'))))
        })
        .collect()
}

#[test]
fn list_is_the_bestof_set() {
    let all = names::names();
    assert_eq!(all.len() + denied().len(), 5000);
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
fn no_denied_name_is_listed() {
    let deny = denied();
    assert!(!deny.is_empty());
    for n in names::names() {
        assert!(!deny.contains(&n.name), "{:?} is denied", n.name);
    }
}

#[test]
fn denied_colors_fall_back_to_the_next_nearest_name() {
    let deny = denied();
    let colors = denied_colors();
    // Every denied name was found in the list, so its exact color is checked here.
    assert_eq!(colors.len(), deny.len());
    for (name, c) in colors {
        let got = name_of(c);
        assert!(!deny.contains(&got), "{name:?} gave denied {got:?}");
        assert_ne!(got, "<none>");
    }
    // Spot checks: the exact colors of two band names get plain neighbours.
    assert_ne!(name_of(hex("eb9a9d")), "Pink Floyd");
    assert_ne!(name_of(hex("220022")), "Black Sabbath");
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

    #[test]
    fn nearest_never_returns_a_denied_name(c in color()) {
        let deny = denied();
        let got = name_of(c);
        prop_assert!(!deny.contains(&got), "{} is denied", got);
    }
}
