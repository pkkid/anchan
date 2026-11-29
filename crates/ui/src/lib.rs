//! The egui/eframe frontend for every platform.
#![forbid(unsafe_code)]

// The UI stack, re-exported so the shell and screens share one version of each.
pub use eframe;
pub use egui;
pub use shade_ui_kit as kit;
