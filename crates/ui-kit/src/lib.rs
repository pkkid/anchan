//! egui tokens and widgets (Adwaita, Fluent and macOS token sets).
//!
//! - [`tokens`]: every design token of docs/ux-guidelines.md §4 and [`apply`], which maps them
//!   onto egui's style.
//! - [`fonts`]: the bundled Adwaita Sans and Adwaita Mono.
//! - [`testing`]: the headless harness, the CPU rasterizer and snapshot baselines.
//! - [`widgets`]: the widgets, such as the color slider, swatches and pills.
#![forbid(unsafe_code)]

pub mod fonts;
pub mod testing;
pub mod tokens;
pub mod widgets;

pub use tokens::{Scheme, Tokens, apply};
