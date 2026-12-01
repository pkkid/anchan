//! egui tokens and widgets (Adwaita, Fluent and macOS token sets; only the Adwaita set exists
//! so far). The UI crate draws every window with these; nothing here runs a command or touches
//! a file, so widgets only report what the user did.
//!
//! - [`tokens`]: every design token of docs/ux-guidelines.md §4 and [`apply`], which maps them
//!   onto egui's style.
//! - [`fonts`]: the bundled Adwaita Sans and Adwaita Mono, and the icon font.
//! - [`testing`]: the headless harness, the CPU rasterizer and snapshot baselines.
//! - [`widgets`]: the Adwaita-style chrome (buttons, header bar, cards, menus, toasts, dialogs,
//!   preferences) and the color widgets (slider, swatches, pills, color button).
#![forbid(unsafe_code)]

pub mod fonts;
pub mod testing;
pub mod tokens;
pub mod widgets;

pub use tokens::{Scheme, Tokens, apply};
