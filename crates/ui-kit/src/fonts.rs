//! The bundled fonts: Adwaita Sans for text and Adwaita Mono for values (hex, numbers, CLI
//! lines), both under the SIL Open Font License 1.1 (`assets/fonts/OFL.txt`, ATTRIBUTION.md).
//!
//! Adwaita Sans ships as one variable font, so the medium and bold faces are the same file at
//! another `wght`. Bundling them keeps text the same on every platform and in snapshots.

use std::sync::Arc;

use egui::epaint::text::{FontData, FontDefinitions, FontTweak, VariationCoords};
use egui::{Context, FontFamily};

/// Adwaita Sans (variable, `wght` 100 to 900).
pub const ADWAITA_SANS: &[u8] = include_bytes!("../assets/fonts/AdwaitaSans-Regular.ttf");
/// Adwaita Mono Regular.
pub const ADWAITA_MONO: &[u8] = include_bytes!("../assets/fonts/AdwaitaMono-Regular.ttf");

/// Font data names, as egui knows them.
pub const SANS: &str = "Adwaita Sans";
pub const SANS_MEDIUM: &str = "Adwaita Sans Medium";
pub const SANS_BOLD: &str = "Adwaita Sans Bold";
pub const MONO: &str = "Adwaita Mono";

/// The family for medium text (labels).
pub fn medium() -> FontFamily {
    FontFamily::Name(SANS_MEDIUM.into())
}

/// The family for bold text (titles).
pub fn bold() -> FontFamily {
    FontFamily::Name(SANS_BOLD.into())
}

fn sans(weight: f32) -> FontData {
    let mut data = FontData::from_static(ADWAITA_SANS);
    data.tweak = FontTweak {
        coords: VariationCoords::new([("wght", weight)]),
        ..FontTweak::default()
    };
    data
}

/// The font set: Adwaita Sans for `Proportional`, Adwaita Mono for `Monospace`, and the
/// [`medium`] and [`bold`] families. Each family falls back to the other faces for glyphs it
/// lacks.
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
    defs
}

/// Installs [`definitions`] on `ctx`.
pub fn install(ctx: &Context) {
    ctx.set_fonts(definitions());
}
