//! Color harmonies: colors at fixed hue offsets from a base color.
//!
//! Hues turn on the OKLCH wheel, so the steps look evenly spaced, and lightness and chroma
//! stay the same. A turned color that sRGB cannot hold is gamut mapped with [`map_oklch`],
//! which lowers chroma and keeps lightness and hue. The first color of every harmony is the
//! input itself, unchanged. Alpha is kept.
//!
//! | Harmony | Offsets (degrees) |
//! |---|---|
//! | [`Harmony::Complement`] | 0, 180 |
//! | [`Harmony::Analogous`] | 0, -30, +30 |
//! | [`Harmony::Triadic`] | 0, 120, 240 |
//! | [`Harmony::Split`] | 0, 150, 210 |
//!
//! A gray has no hue, so every color of its harmony is the same gray.

use shade_core::{Color, ValueError};

use crate::convert::{Oklch, wrap_hue};
use crate::gamut::map_oklch;

/// A kind of harmony.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Harmony {
    /// The base and the opposite hue.
    Complement,
    /// The base and its neighbours 30 degrees either side.
    Analogous,
    /// Three hues evenly spaced around the wheel.
    Triadic,
    /// The base and the two hues either side of its complement (split complementary).
    Split,
}

impl Harmony {
    /// Every harmony, in the order the Pick editor lists them.
    pub const ALL: [Harmony; 4] = [
        Harmony::Complement,
        Harmony::Analogous,
        Harmony::Triadic,
        Harmony::Split,
    ];

    /// The hue offsets in degrees, base first.
    pub fn offsets(self) -> &'static [f64] {
        match self {
            Harmony::Complement => &[0.0, 180.0],
            Harmony::Analogous => &[0.0, -30.0, 30.0],
            Harmony::Triadic => &[0.0, 120.0, 240.0],
            Harmony::Split => &[0.0, 150.0, 210.0],
        }
    }

    /// The stable id used in commands and settings.
    pub fn id(self) -> &'static str {
        match self {
            Harmony::Complement => "complement",
            Harmony::Analogous => "analogous",
            Harmony::Triadic => "triadic",
            Harmony::Split => "split",
        }
    }

    /// The harmony with this id.
    pub fn from_id(id: &str) -> Option<Harmony> {
        Harmony::ALL.into_iter().find(|h| h.id() == id)
    }

    /// The harmony's colors for `color`, base first. See the module docs.
    ///
    /// Errors only on a NaN, which a valid [`Color`] cannot produce.
    pub fn colors(self, color: Color) -> Result<Vec<Color>, ValueError> {
        let base = Oklch::from(color);
        self.offsets()
            .iter()
            .map(|&offset| {
                if offset == 0.0 {
                    return Ok(color);
                }
                let turned = Oklch {
                    h: wrap_hue(base.h + offset),
                    ..base
                };
                map_oklch(turned, color.a()).map(|m| m.color)
            })
            .collect()
    }
}
