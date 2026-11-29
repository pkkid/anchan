//! Color names and nearest-name lookup.
//!
//! The list is the "best of" subset of the MIT licensed `color-name-list` package (see
//! `ATTRIBUTION.md`): 5000 names with distinct hex values, embedded as a 100 KB CSV in
//! `data/color-names.csv`. It is parsed once, on first use, into sRGB and OKLab.
//!
//! [`nearest`] finds the name whose color is closest in OKLab (Euclidean distance, alpha
//! ignored) with a linear scan of the 5000 entries (one squared distance each). Ties go to the
//! entry that comes first in the list, so the result is always the same. The MIT notice for
//! the list ships beside it as `data/color-names.LICENSE`.

use std::sync::OnceLock;

use shade_core::Color;

use crate::convert::Oklab;

/// The embedded list: a `name,hex` header, then one `Name,#rrggbb` row per color.
const DATA: &str = include_str!("../data/color-names.csv");

/// One named color from the list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorName {
    /// The display name, such as `"Red"` or `"Blue Whale"`.
    pub name: &'static str,
    /// The opaque sRGB color the name stands for.
    pub color: Color,
    /// The same color in OKLab, kept for the distance search.
    pub lab: Oklab,
}

/// Every name in the list, in list order (alphabetical).
pub fn names() -> &'static [ColorName] {
    static NAMES: OnceLock<Vec<ColorName>> = OnceLock::new();
    NAMES.get_or_init(|| parse(DATA))
}

/// The name closest to `color` in OKLab. Alpha is ignored. `None` only if the list is empty.
pub fn nearest(color: Color) -> Option<&'static ColorName> {
    let lab = Oklab::from(color);
    let mut best: Option<(&ColorName, f64)> = None;
    for entry in names() {
        let d = distance_sq(lab, entry.lab);
        if best.is_none_or(|(_, b)| d < b) {
            best = Some((entry, d));
        }
    }
    best.map(|(entry, _)| entry)
}

/// The color with exactly this name, ignoring ASCII case.
pub fn find(name: &str) -> Option<&'static ColorName> {
    let name = name.trim();
    names().iter().find(|e| e.name.eq_ignore_ascii_case(name))
}

/// Squared Euclidean distance in OKLab.
pub fn distance_sq(x: Oklab, y: Oklab) -> f64 {
    let (dl, da, db) = (x.l - y.l, x.a - y.a, x.b - y.b);
    dl * dl + da * da + db * db
}

/// Parses `name,#rrggbb` rows after the header. Malformed rows are skipped; a test checks
/// that every row of the embedded file parses.
fn parse(data: &'static str) -> Vec<ColorName> {
    data.lines()
        .skip(1)
        .filter_map(|line| {
            let (name, hex) = line.rsplit_once(',')?;
            let color = parse_hex(hex.trim())?;
            Some(ColorName {
                name: name.trim(),
                color,
                lab: Oklab::from(color),
            })
        })
        .collect()
}

/// Reads exactly `#rrggbb`. The general parser lives elsewhere; this one only reads the list.
fn parse_hex(hex: &str) -> Option<Color> {
    let digits = hex.strip_prefix('#')?;
    if digits.len() != 6 || !digits.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(digits.get(i..i + 2)?, 16).ok();
    Some(Color::from_rgba8(byte(0)?, byte(2)?, byte(4)?, 255))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_parses() {
        let rows = DATA.lines().skip(1).filter(|l| !l.is_empty()).count();
        assert_eq!(names().len(), rows);
    }

    #[test]
    fn hex_rejects_bad_input() {
        for bad in ["", "#", "ff0000", "#ff00", "#ff00001", "#gg0000", "#ffé000"] {
            assert_eq!(parse_hex(bad), None, "{bad:?}");
        }
        assert_eq!(
            parse_hex("#ff8000"),
            Some(Color::from_rgba8(255, 128, 0, 255))
        );
    }

    #[test]
    fn bad_rows_are_skipped() {
        let got = parse("name,hex\nGood,#010203\nno comma\nBad,#xyz\n");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].name, "Good");
    }
}
