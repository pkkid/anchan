//! Integration tests for shade-platform-linux, through its public API. No display or bus
//! needed: the clipboard runs over a fake `Selection`, the portals over a fake
//! `PortalBackend`.

#[path = "platform-linux/clipboard.rs"]
mod clipboard;

#[path = "platform-linux/screenshot.rs"]
mod screenshot;

#[path = "platform-linux/pick_color.rs"]
mod pick_color;
