//! Linux backend: portals via ashpd, clipboard and the StatusNotifierItem tray.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod clipboard;
#[cfg(unix)]
pub mod file_chooser;
#[cfg(unix)]
pub mod launcher;
#[cfg(unix)]
pub mod pick_color;
#[cfg(unix)]
pub mod portal;
#[cfg(unix)]
pub mod screenshot;
#[cfg(unix)]
pub mod settings;

pub use clipboard::{LinuxClipboard, Offer, Selection};
#[cfg(unix)]
pub use clipboard::{X11Clipboard, X11Selection};
#[cfg(unix)]
pub use file_chooser::{
    DesktopFileChooser, FileChooserBackend, FileChooserCall, LinuxFileChooser, PortalFileChooser,
};
#[cfg(unix)]
pub use launcher::{DesktopOpener, LinuxLauncher, OpenFileCall, Opener};
#[cfg(unix)]
pub use pick_color::{LinuxSampler, PortalSampler};
#[cfg(unix)]
pub use portal::{DesktopPortal, Failure, Parent, PickColorCall, PortalBackend, ScreenshotCall};
#[cfg(unix)]
pub use screenshot::{LinuxScreen, PortalScreen};
#[cfg(unix)]
pub use settings::{DesktopSettings, LinuxAppearance, PortalAppearance, SettingsBackend};

use shade_platform::{Fixture, Platform, Services};

/// The Linux [`Platform`]: the Screenshot, PickColor, Settings and FileChooser portals, the
/// X11 clipboard and the launcher (`/bin/sh` and the OpenURI portal), with [`Fixture`]
/// services for what is not built yet (shortcuts, tray, notifier, single instance). Nothing
/// touches the desktop until a service is called. Off
/// Unix (only built there, never run) every service is a fixture.
pub fn platform() -> Platform {
    let fixture = Fixture::new();
    #[cfg(unix)]
    let (screen, sampler, clipboard): (
        Box<dyn shade_platform::ScreenSource>,
        Box<dyn shade_platform::ColorSampler>,
        Box<dyn shade_platform::Clipboard>,
    ) = (
        Box::new(LinuxScreen::default()),
        Box::new(LinuxSampler::default()),
        Box::new(X11Clipboard::new()),
    );
    #[cfg(unix)]
    let (appearance, files): (
        Box<dyn shade_platform::Appearance>,
        Box<dyn shade_platform::FileChooser>,
    ) = (
        Box::new(LinuxAppearance::default()),
        Box::new(LinuxFileChooser::default()),
    );
    #[cfg(not(unix))]
    let (screen, sampler, clipboard): (
        Box<dyn shade_platform::ScreenSource>,
        Box<dyn shade_platform::ColorSampler>,
        Box<dyn shade_platform::Clipboard>,
    ) = (
        Box::new(fixture.clone()),
        Box::new(fixture.clone()),
        Box::new(fixture.clone()),
    );
    #[cfg(not(unix))]
    let (appearance, files): (
        Box<dyn shade_platform::Appearance>,
        Box<dyn shade_platform::FileChooser>,
    ) = (Box::new(fixture.clone()), Box::new(fixture.clone()));
    #[cfg(unix)]
    let launcher: Box<dyn shade_platform::Launcher> = Box::new(LinuxLauncher::default());
    #[cfg(not(unix))]
    let launcher: Box<dyn shade_platform::Launcher> = Box::new(fixture.clone());
    Platform::new(
        "linux",
        Services {
            screen,
            sampler,
            clipboard,
            shortcuts: Box::new(fixture.clone()),
            tray: Box::new(fixture.clone()),
            notifier: Box::new(fixture.clone()),
            appearance,
            files,
            instance: Box::new(fixture),
        },
    )
    .with_launcher(launcher)
}
