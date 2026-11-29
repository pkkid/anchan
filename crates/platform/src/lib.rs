//! Platform traits (screen, color sampler, clipboard, shortcuts, tray, notifier, appearance,
//! file chooser, single instance, launcher) and the Fixture backend.
//!
//! The engine reaches the desktop only through these traits, bundled in a [`Platform`]. Real
//! backends live in the `platform-*` crates; [`Fixture`] serves every trait from files and
//! memory for tests and headless runs (docs/architecture.md §5). This crate talks to no OS
//! desktop API.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod fixture;
pub mod image;
pub mod platform;
pub mod traits;

pub use fixture::{Fixture, Service};
pub use image::RgbaImage;
pub use platform::{Platform, Services};
pub use traits::{
    Appearance, CaptureMode, CaptureRequest, Clipboard, ClipboardData, ColorSampler, ColorScheme,
    FileChooser, FileFilter, FileRequest, Incoming, Instance, InstanceRequest, Launcher,
    MAX_RUN_OUTPUT, Notification, Notifier, RUN_TIMEOUT, Role, ScreenSource, Screenshot, Shortcut,
    Shortcuts, Tray, TrayItem, TrayMenu,
};
