//! The bundled fonts as egui families: Adwaita Sans for text and Adwaita Mono for values (hex,
//! numbers, CLI lines). The files live in `anchan_render::fonts`, so the UI and every render use
//! one font set.
//!
//! Adwaita Sans ships as one variable font, so the medium and bold faces are the same file at
//! another `wght`. Bundling them keeps text the same on every platform and in snapshots.
//!
//! The [`ICONS`] family is a subset of Material Symbols Rounded (Apache-2.0,
//! `assets/icons/LICENSE`) pinned to weight 400, fill 0 and optical size 20, holding only the
//! glyphs [`crate::widgets::Icon`] draws. `scripts/icon-subset.py` regenerates it from
//! `assets/icons/icons.txt`. It is not a fallback for text.

use std::sync::Arc;

use egui::epaint::text::{FontData, FontDefinitions, FontTweak, VariationCoords};
use egui::{Context, FontFamily};

pub use anchan_render::fonts::{ADWAITA_MONO, ADWAITA_SANS};

/// Font data names, as egui knows them: regular, medium and bold Adwaita Sans, and Adwaita Mono.
pub const SANS: &str = "Adwaita Sans";
pub const SANS_MEDIUM: &str = "Adwaita Sans Medium";
pub const SANS_BOLD: &str = "Adwaita Sans Bold";
pub const MONO: &str = "Adwaita Mono";
/// The icon font's data and family name.
pub const ICONS: &str = "Material Symbols Rounded";

/// The Material Symbols Rounded subset (static, weight 400, fill 0, optical size 20).
pub const MATERIAL_SYMBOLS: &[u8] =
    include_bytes!("../assets/icons/MaterialSymbolsRounded-Subset.ttf");

/// The family for medium text (labels).
pub fn medium() -> FontFamily {
    FontFamily::Name(SANS_MEDIUM.into())
}

/// The family for bold text (titles).
pub fn bold() -> FontFamily {
    FontFamily::Name(SANS_BOLD.into())
}

/// Adwaita Sans at `weight` on its `wght` axis.
fn sans(weight: f32) -> FontData {
    let mut data = FontData::from_static(ADWAITA_SANS);
    data.tweak = FontTweak {
        coords: VariationCoords::new([("wght", weight)]),
        ..FontTweak::default()
    };
    data
}

/// The font set: Adwaita Sans for `Proportional`, Adwaita Mono for `Monospace`, the
/// [`medium`] and [`bold`] families, and the [`ICONS`] family on its own. Each text family
/// falls back to Adwaita Sans and Mono for glyphs it lacks.
pub fn definitions() -> FontDefinitions {
    let mut defs = FontDefinitions::empty();
    for (name, data) in [
        (SANS, sans(400.0)),
        (SANS_MEDIUM, sans(500.0)),
        (SANS_BOLD, sans(700.0)),
        (MONO, FontData::from_static(ADWAITA_MONO)),
    ] {
        defs.font_data.insert(name.to_string(), Arc::new(data));
    }
    let family = |first: &str| {
        let mut names = vec![first.to_string()];
        names.extend(
            [SANS, MONO]
                .iter()
                .filter(|n| **n != first)
                .map(|n| n.to_string()),
        );
        names
    };
    defs.families.insert(FontFamily::Proportional, family(SANS));
    defs.families.insert(FontFamily::Monospace, family(MONO));
    defs.families.insert(medium(), family(SANS_MEDIUM));
    defs.families.insert(bold(), family(SANS_BOLD));
    defs.font_data.insert(
        ICONS.to_string(),
        Arc::new(FontData::from_static(MATERIAL_SYMBOLS)),
    );
    defs.families
        .insert(FontFamily::Name(ICONS.into()), vec![ICONS.to_string()]);
    defs
}

/// Installs [`definitions`] on `ctx`.
pub fn install(ctx: &Context) {
    ctx.set_fonts(definitions());
}
