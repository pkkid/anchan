//! Color names and nearest-name lookup.
//!
//! The list is the "best of" subset of the MIT licensed `color-name-list` package (see
//! `ATTRIBUTION.md`): 5000 names with distinct hex values, embedded as a 100 KB CSV in
//! `data/color-names.csv`. It is parsed once, on first use, into sRGB and OKLab.
//!
//! Names listed in `data/color-names-deny.txt` (bands, brands, people, franchises and slang)
//! are dropped while the table is built, so they never appear and [`nearest`] falls back to
//! the next closest name. An empty deny-list shows the whole upstream list.
//!
//! [`nearest`] finds the name whose color is closest in OKLab (Euclidean distance, alpha
//! ignored) with a linear scan of the kept entries (one squared distance each). Ties go to the
//! entry that comes first in the list, so the result is always the same. The MIT notice for
//! the list ships beside it as `data/color-names.LICENSE`.

use std::collections::HashSet;
use std::sync::OnceLock;

use shade_core::Color;

use crate::convert::Oklab;

/// The embedded list: a `name,hex` header, then one `Name,#rrggbb` row per color.
const DATA: &str = include_str!("../data/color-names.csv");

/// Names never shown: one exact name per line, `#` comment lines and blank lines skipped.
const DENY: &str = include_str!("../data/color-names-deny.txt");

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

/// Every kept name in the list, in list order (alphabetical). Denied names are not here.
pub fn names() -> &'static [ColorName] {
    static NAMES: OnceLock<Vec<ColorName>> = OnceLock::new();
    NAMES.get_or_init(|| without(parse(DATA), &deny_list(DENY)))
}

/// Reads the deny-list: trimmed lines, skipping blanks and `#` comments.
fn deny_list(data: &str) -> HashSet<&str> {
    data.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

/// Drops every entry whose name is denied, keeping list order.
fn without(mut list: Vec<ColorName>, deny: &HashSet<&str>) -> Vec<ColorName> {
    list.retain(|n| !deny.contains(n.name));
    list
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
        assert_eq!(parse(DATA).len(), rows);
    }

    #[test]
    fn every_denied_name_is_in_the_list() {
        // A typo in the deny-list would silently keep the name it meant to drop.
        let all = parse(DATA);
        let deny = deny_list(DENY);
        for name in &deny {
            assert!(
                all.iter().any(|n| n.name == *name),
                "{name:?} not in the list"
            );
        }
        assert_eq!(names().len(), all.len() - deny.len());
    }

    #[test]
    fn deny_list_skips_comments_and_blanks() {
        let deny = deny_list("# a comment\n\n  Pink Floyd  \n#Black Sabbath\n");
        assert_eq!(deny.into_iter().collect::<Vec<_>>(), ["Pink Floyd"]);
    }

    #[test]
    fn without_drops_denied_and_keeps_order() {
        let list = parse("name,hex\nA,#000001\nB,#000002\nC,#000003\n");
        let kept = without(list, &deny_list("B\n"));
        let got: Vec<_> = kept.iter().map(|n| n.name).collect();
        assert_eq!(got, ["A", "C"]);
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
