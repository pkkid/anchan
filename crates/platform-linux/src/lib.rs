//! Linux backend: portals via ashpd, clipboard and the StatusNotifierItem tray.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod clipboard;
pub mod pick_color;
pub mod portal;
pub mod screenshot;

pub use clipboard::{LinuxClipboard, Offer, Selection};
#[cfg(unix)]
pub use clipboard::{X11Clipboard, X11Selection};
pub use pick_color::{LinuxSampler, PortalSampler};
pub use portal::{DesktopPortal, Failure, Parent, PickColorCall, PortalBackend, ScreenshotCall};
pub use screenshot::{LinuxScreen, PortalScreen};

use shade_platform::{Fixture, Platform, Services};

/// The Linux [`Platform`]: the Screenshot and PickColor portals and the X11 clipboard, with
/// [`Fixture`] services for what is not built yet (shortcuts, tray, notifier, appearance, file
/// chooser, single instance). Nothing touches the desktop until a service is called.
pub fn platform() -> Platform {
    let fixture = Fixture::new();
    #[cfg(unix)]
    let clipboard: Box<dyn shade_platform::Clipboard> = Box::new(X11Clipboard::new());
    #[cfg(not(unix))]
    let clipboard: Box<dyn shade_platform::Clipboard> = Box::new(fixture.clone());
    Platform::new(
        "linux",
        Services {
            screen: Box::new(LinuxScreen::default()),
            sampler: Box::new(LinuxSampler::default()),
            clipboard,
            shortcuts: Box::new(fixture.clone()),
            tray: Box::new(fixture.clone()),
            notifier: Box::new(fixture.clone()),
            appearance: Box::new(fixture.clone()),
            files: Box::new(fixture.clone()),
            instance: Box::new(fixture),
        },
    )
}
