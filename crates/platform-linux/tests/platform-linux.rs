//! Integration tests for anchan-platform-linux, through its public API. No display or bus
//! needed: the clipboard runs over a fake `Selection`, the portals over a fake
//! `PortalBackend`, and single instance over a peer-to-peer D-Bus link.

#[path = "platform-linux/clipboard.rs"]
mod clipboard;

#[cfg(unix)]
#[path = "platform-linux/common.rs"]
mod common;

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

#[cfg(unix)]
#[path = "platform-linux/instance.rs"]
mod instance;
