//! Integration tests for shade-platform-linux, through its public API. No display or bus
//! needed: the clipboard runs over a fake `Selection`, the portals over a fake
//! `PortalBackend`.

#[path = "platform-linux/clipboard.rs"]
mod clipboard;

#[cfg(unix)]
#[path = "platform-linux/screenshot.rs"]
mod screenshot;

#[cfg(unix)]
#[path = "platform-linux/pick_color.rs"]
mod pick_color;

#[cfg(unix)]
#[path = "platform-linux/settings.rs"]
mod settings;

#[cfg(unix)]
#[path = "platform-linux/file_chooser.rs"]
mod file_chooser;

#[cfg(unix)]
#[path = "platform-linux/launcher.rs"]
mod launcher;
