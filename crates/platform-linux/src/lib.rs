//! Linux backend: portals via ashpd, clipboard and the StatusNotifierItem tray.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod clipboard;

pub use clipboard::{LinuxClipboard, Offer, Selection};
#[cfg(unix)]
pub use clipboard::{X11Clipboard, X11Selection};
