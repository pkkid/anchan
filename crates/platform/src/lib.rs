//! Platform traits (screen, monitors, color sampler, clipboard, shortcuts, tray, notifier, appearance,
//! file chooser, single instance, launcher, window effects) and the Fixture backend.
//!
//! The engine reaches the desktop only through these traits, bundled in a [`Platform`]. Real
//! backends live in the `platform-*` crates; [`Fixture`] serves every trait from files and
//! memory for tests and headless runs (docs/architecture.md §5). This crate talks to no OS
//! desktop API.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod fixture;
pub mod image;
pub mod monitor;
pub mod platform;
pub mod traits;

pub use fixture::{BlurRequest, Fixture, Service};
pub use image::RgbaImage;
pub use monitor::{Monitor, MonitorLayout};
pub use platform::{Platform, Services};
/// The native handle types [`WindowEffects`] takes, so callers and tests share one version.
pub use raw_window_handle;
pub use traits::{
    Appearance, CaptureMode, CaptureRequest, Clipboard, ClipboardData, ColorSampler, ColorScheme,
    FileChooser, FileFilter, FileRequest, Incoming, Instance, InstanceRequest, Launcher,
    MAX_RUN_OUTPUT, Monitors, NativeWindow, Notification, Notifier, RUN_TIMEOUT, RegionRect, Role,
    ScreenSource, Screenshot, Shortcut, Shortcuts, Tray, TrayItem, TrayMenu, WindowEffects,
};
