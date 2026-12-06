//! Linux backend for `anchan-platform`: xdg-desktop-portal services via ashpd, the X11
//! clipboard, the upload launcher, single instance over D-Bus, and Wayland window effects and
//! monitor layout. [`platform`] puts them together; README.md has the behaviour in detail.
//!
//! Unsafe code is denied, not forbidden: [`effects`] reads a window's borrowed Wayland display
//! and surface handles, in two scoped `allow`s with their SAFETY notes.
#![deny(unsafe_code)]
#![warn(missing_docs)]

pub mod clipboard;
#[cfg(target_os = "linux")]
pub mod effects;
#[cfg(unix)]
pub mod file_chooser;
#[cfg(unix)]
pub mod instance;
#[cfg(unix)]
pub mod launcher;
#[cfg(target_os = "linux")]
pub mod monitors;
#[cfg(unix)]
pub mod pick_color;
#[cfg(unix)]
pub mod portal;
#[cfg(unix)]
pub mod screenshot;
#[cfg(unix)]
pub mod settings;
mod uri;

pub use clipboard::{LinuxClipboard, Offer, Selection};
#[cfg(unix)]
pub use clipboard::{X11Clipboard, X11Selection};
#[cfg(target_os = "linux")]
pub use effects::WaylandEffects;
#[cfg(unix)]
pub use file_chooser::{
    DesktopFileChooser, FileChooserBackend, FileChooserCall, LinuxFileChooser, PortalFileChooser,
};
#[cfg(unix)]
pub use instance::DbusInstance;
#[cfg(unix)]
pub use launcher::{DesktopOpener, LinuxLauncher, OpenFileCall, Opener};
#[cfg(target_os = "linux")]
pub use monitors::WaylandMonitors;
#[cfg(unix)]
pub use pick_color::{LinuxSampler, PortalSampler};
#[cfg(unix)]
pub use portal::{DesktopPortal, Failure, Parent, PickColorCall, PortalBackend, ScreenshotCall};
#[cfg(unix)]
pub use screenshot::{LinuxScreen, PortalScreen};
#[cfg(unix)]
pub use settings::{DesktopSettings, LinuxAppearance, PortalAppearance, SettingsBackend};

use anchan_platform::{Fixture, Platform, Services};

/// The Linux [`Platform`]: the Screenshot, PickColor, Settings and FileChooser portals, the
/// X11 clipboard, the launcher (`/bin/sh` and the OpenURI portal), single instance over D-Bus,
/// and on Linux the window effects and monitor layout over Wayland. Shortcuts, tray and
/// notifier are not built yet and are [`Fixture`] services.
///
/// Nothing touches the desktop until a service is called. Off Unix (only built there, never
/// run) every service is a fixture.
pub fn platform() -> Platform {
    let fixture = Fixture::new();
    #[cfg(target_os = "linux")]
    let effects: Box<dyn anchan_platform::WindowEffects> = Box::new(WaylandEffects::new());
    #[cfg(not(target_os = "linux"))]
    let effects: Box<dyn anchan_platform::WindowEffects> = Box::new(fixture.clone());
    #[cfg(target_os = "linux")]
    let monitors: Box<dyn anchan_platform::Monitors> = Box::new(WaylandMonitors::new());
    #[cfg(not(target_os = "linux"))]
    let monitors: Box<dyn anchan_platform::Monitors> = Box::new(fixture.clone());
    #[cfg(unix)]
    let launcher: Box<dyn anchan_platform::Launcher> = Box::new(LinuxLauncher::default());
    #[cfg(not(unix))]
    let launcher: Box<dyn anchan_platform::Launcher> = Box::new(fixture.clone());
    #[cfg(unix)]
    let services = Services {
        screen: Box::new(LinuxScreen::default()),
        sampler: Box::new(LinuxSampler::default()),
        clipboard: Box::new(X11Clipboard::new()),
        appearance: Box::new(LinuxAppearance::default()),
        files: Box::new(LinuxFileChooser::default()),
        instance: Box::new(DbusInstance::session()),
        shortcuts: Box::new(fixture.clone()),
        tray: Box::new(fixture.clone()),
        notifier: Box::new(fixture),
    };
    #[cfg(not(unix))]
    let services = Services {
        screen: Box::new(fixture.clone()),
        sampler: Box::new(fixture.clone()),
        clipboard: Box::new(fixture.clone()),
        appearance: Box::new(fixture.clone()),
        files: Box::new(fixture.clone()),
        instance: Box::new(fixture.clone()),
        shortcuts: Box::new(fixture.clone()),
        tray: Box::new(fixture.clone()),
        notifier: Box::new(fixture),
    };
    Platform::new("linux", services)
        .with_launcher(launcher)
        .with_effects(effects)
        .with_monitors(monitors)
}
