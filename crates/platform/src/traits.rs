//! The traits each backend implements, and the plain data they pass.
//!
//! Every call returns `shade_core::Error` on failure. Backends use the codes of
//! docs/architecture.md §3: `unsupported` when this platform or compositor cannot do it,
//! `cancelled` when the user dismissed a dialog, `permission_denied` when a portal refused.

use std::path::PathBuf;

use shade_core::{Color, Error, ScaleFactor};

use crate::image::RgbaImage;

/// What to capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CaptureMode {
    /// The user drags out an area.
    Area,
    /// The user picks a window.
    Window,
    /// The whole screen, no interaction.
    Screen,
}

/// One capture request. Delays are the engine's job, not the backend's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureRequest {
    /// What to capture.
    pub mode: CaptureMode,
    /// Whether to include the mouse pointer.
    pub pointer: bool,
}

/// A captured image and the scale factor of the screen it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Screenshot {
    /// The pixels, in physical pixels.
    pub image: RgbaImage,
    /// Physical pixels per logical pixel on the source screen.
    pub scale: ScaleFactor,
}

/// Takes screenshots (the Screenshot portal, Graphics Capture, ScreenCaptureKit).
pub trait ScreenSource: Send {
    /// Captures the screen, an area or a window.
    fn capture(&mut self, request: CaptureRequest) -> Result<Screenshot, Error>;
}

/// Picks one color from anywhere on screen (the eyedropper).
pub trait ColorSampler: Send {
    /// Lets the user pick a pixel and returns its color.
    fn pick(&mut self) -> Result<Color, Error>;
}

/// What the clipboard can hold.
#[derive(Debug, Clone, PartialEq)]
pub enum ClipboardData {
    /// Plain text, such as a formatted color.
    Text(String),
    /// An image.
    Image(RgbaImage),
    /// Files, such as an exported screenshot copied "as file".
    Files(Vec<PathBuf>),
}

/// The system clipboard.
pub trait Clipboard: Send {
    /// What the clipboard holds now, or `None` when it is empty or holds nothing Shade reads.
    fn read(&mut self) -> Result<Option<ClipboardData>, Error>;
    /// Replaces the clipboard contents.
    fn write(&mut self, data: ClipboardData) -> Result<(), Error>;
}

/// A global shortcut: a command id bound to an accelerator such as `"<Super><Shift>s"`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Shortcut {
    /// The command id the shortcut runs.
    pub command: String,
    /// The accelerator, in GTK syntax.
    pub accel: String,
}

/// Global keyboard shortcuts.
pub trait Shortcuts: Send {
    /// Binds a shortcut, replacing any binding for the same command. An accelerator already
    /// bound to another command fails with `bad_params` and changes nothing.
    fn bind(&mut self, shortcut: Shortcut) -> Result<(), Error>;
    /// Removes the binding for a command. Unbinding a command with none is not an error.
    fn unbind(&mut self, command: &str) -> Result<(), Error>;
    /// The current bindings.
    fn bindings(&self) -> Vec<Shortcut>;
    /// Command ids whose shortcut was pressed since the last call, oldest first.
    fn take_activations(&mut self) -> Vec<String>;
}

/// One tray menu entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayItem {
    /// The command id the entry runs.
    pub command: String,
    /// The label shown.
    pub label: String,
}

/// The tray icon's tooltip and menu.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrayMenu {
    /// The tooltip.
    pub tooltip: String,
    /// The menu entries, top to bottom.
    pub items: Vec<TrayItem>,
}

/// The tray icon (StatusNotifierItem, the Shell notify icon, NSStatusItem).
pub trait Tray: Send {
    /// Shows the tray icon with this menu, or updates it when already shown.
    fn show(&mut self, menu: TrayMenu) -> Result<(), Error>;
    /// Removes the tray icon. Hiding a hidden icon is not an error.
    fn hide(&mut self) -> Result<(), Error>;
    /// Command ids of tray entries chosen since the last call, oldest first.
    fn take_clicks(&mut self) -> Vec<String>;
}

/// A desktop notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    /// The title.
    pub title: String,
    /// The body text.
    pub body: String,
}

/// Desktop notifications.
pub trait Notifier: Send {
    /// Shows a notification.
    fn notify(&mut self, notification: Notification) -> Result<(), Error>;
}
