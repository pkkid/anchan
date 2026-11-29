//! The bundled fonts, shared by the UI and every render: Adwaita Sans for text and Adwaita Mono
//! for values (hex, numbers, CLI lines), both under the SIL Open Font License 1.1
//! (`assets/fonts/OFL.txt`, ATTRIBUTION.md).
//!
//! Adwaita Sans ships as one variable font (`wght` 100 to 900), so medium and bold are the same
//! file at another weight. There is no italic file: italic text is slanted by the renderer.
//! Bundling the faces keeps text the same on every platform, in snapshots and in exports.

/// Adwaita Sans (variable, `wght` 100 to 900).
pub const ADWAITA_SANS: &[u8] = include_bytes!("../assets/fonts/AdwaitaSans-Regular.ttf");
/// Adwaita Mono Regular.
pub const ADWAITA_MONO: &[u8] = include_bytes!("../assets/fonts/AdwaitaMono-Regular.ttf");

/// The family name of [`ADWAITA_SANS`].
pub const SANS_FAMILY: &str = "Adwaita Sans";
/// The family name of [`ADWAITA_MONO`].
pub const MONO_FAMILY: &str = "Adwaita Mono";

/// Every bundled face, as `(family, data)`.
pub const ALL: &[(&str, &[u8])] = &[(SANS_FAMILY, ADWAITA_SANS), (MONO_FAMILY, ADWAITA_MONO)];
