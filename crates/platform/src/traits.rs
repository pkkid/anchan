//! The traits each backend implements, and the plain data they pass.
//!
//! Every call returns `anchan_core::Error` on failure. Backends use the codes of
//! docs/architecture.md §3: `unsupported` when this platform or compositor cannot do it,
//! `cancelled` when the user dismissed a dialog, `permission_denied` when a portal refused.

use std::path::PathBuf;

use anchan_core::{Color, Error, ScaleFactor};

use crate::image::RgbaImage;
use crate::monitor::MonitorLayout;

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

/// The desktop's monitor layout (xdg-output on Wayland), so a whole-desktop screenshot can be
/// split into monitors ([`MonitorLayout::pixel_rect`]).
pub trait Monitors: Send {
    /// Every monitor, where it sits and its scale. An empty layout means the platform cannot
    /// tell; `unsupported` means the same and callers treat both alike.
    fn layout(&mut self) -> Result<MonitorLayout, Error>;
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
    /// What the clipboard holds now, or `None` when it is empty or holds nothing Anchan reads.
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

/// The desktop's light or dark preference (the Settings portal's `color-scheme`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ColorScheme {
    /// The user asked for no style; apps pick their own (Adwaita: light).
    #[default]
    NoPreference,
    /// Prefer a light style.
    Light,
    /// Prefer a dark style.
    Dark,
}

/// The desktop's look: its light or dark preference and accent color.
pub trait Appearance: Send {
    /// The light or dark preference.
    fn color_scheme(&mut self) -> Result<ColorScheme, Error>;
    /// The accent color, or `None` when the desktop sets none.
    fn accent(&mut self) -> Result<Option<Color>, Error>;
}

/// One file-type filter in a file chooser, such as `GIMP palette` with `["*.gpl"]`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileFilter {
    /// The label shown, such as `"PNG image"`.
    pub name: String,
    /// Glob patterns, such as `"*.png"`.
    pub patterns: Vec<String>,
}

/// What a file chooser dialog asks.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileRequest {
    /// The dialog title.
    pub title: String,
    /// File-type filters, first one selected; none means every file.
    pub filters: Vec<FileFilter>,
    /// The file name to suggest when saving. Open dialogs ignore it.
    pub suggested_name: Option<String>,
}

/// File open and save dialogs (the FileChooser portal, IFileDialog, NSSavePanel).
pub trait FileChooser: Send {
    /// Asks for an existing file to open. A dismissed dialog answers `cancelled`.
    fn open(&mut self, request: FileRequest) -> Result<PathBuf, Error>;
    /// Asks where to save a file. A dismissed dialog answers `cancelled`.
    fn save(&mut self, request: FileRequest) -> Result<PathBuf, Error>;
}

/// Which Anchan process this one is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// The first Anchan: it owns the app name and runs requests from later ones.
    Primary,
    /// Another Anchan is running; forward requests to it.
    Secondary,
}

/// One command handed from a second Anchan to the running one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceRequest {
    /// The command id.
    pub id: String,
    /// The params, as JSON object text. Text keeps this crate free of a JSON dependency and
    /// is what crosses D-Bus anyway.
    pub params: String,
}

/// A request waiting in the primary for its answer. Answer it with [`Incoming::reply`];
/// dropping it unanswered makes the sender's [`Instance::forward`] fail with `io`.
#[derive(Debug)]
pub struct Incoming {
    /// What was asked.
    pub request: InstanceRequest,
    reply: std::sync::mpsc::Sender<String>,
}

impl Incoming {
    /// A request and the channel its answer goes back on. Backends build these; the sender's
    /// side waits on the matching receiver.
    pub fn new(request: InstanceRequest, reply: std::sync::mpsc::Sender<String>) -> Incoming {
        Incoming { request, reply }
    }

    /// Sends the envelope (as JSON text) back to the process that forwarded the request. A
    /// sender that already gave up is not an error.
    pub fn reply(self, envelope: String) {
        // The sender may have gone; there is no one left to tell.
        let _ = self.reply.send(envelope);
    }
}

/// Single instance: the first Anchan becomes primary, later ones hand it their command.
pub trait Instance: Send {
    /// Claims the app name. Returns `Primary` when this process got it, `Secondary` when
    /// another Anchan holds it.
    fn acquire(&mut self) -> Result<Role, Error>;
    /// From a secondary: hands one request to the primary, waits for it to run, and returns
    /// the primary's envelope as JSON text. Fails with `io` when the primary does not answer.
    fn forward(&mut self, request: InstanceRequest) -> Result<String, Error>;
    /// In the primary: requests other processes forwarded since the last call, oldest first.
    fn take_requests(&mut self) -> Vec<Incoming>;
}

/// How long [`Launcher::run_command`] lets a command run by default before it is killed.
pub const RUN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// The most standard output [`Launcher::run_command`] takes by default. A command that prints
/// more fails with `io`: an upload command prints a URL, not a file.
pub const MAX_RUN_OUTPUT: usize = 1 << 20;

/// Runs the user's upload command and hands files to other apps ("Upload with command..." and
/// "Open with...").
pub trait Launcher: Send {
    /// Runs the shell command line `cmdline` on `file` and returns what it printed on standard
    /// output. The command gets the file as `$1` and in `$ANCHAN_FILE`, and no standard input.
    /// A command that exits non-zero, is killed, runs past the backend's timeout or prints
    /// more than its output cap fails with `io`, carrying the command's standard error when it
    /// wrote any.
    fn run_command(&mut self, cmdline: &str, file: &std::path::Path) -> Result<String, Error>;
    /// Asks the desktop which app should open `file`, and opens it there. A dismissed chooser
    /// answers `cancelled`.
    fn open_with(&mut self, file: &std::path::Path) -> Result<(), Error>;
}

/// One rectangle of a window region, in the window's logical pixels (surface coordinates).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RegionRect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub width: i32,
    /// Height.
    pub height: i32,
}

/// A native window: its window and display handles (`eframe::Frame` is one). A handle is
/// only valid while it is borrowed, so a backend reads it during the call and keeps nothing
/// that needs it afterwards.
pub trait NativeWindow:
    raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle
{
}

impl<T: raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle + ?Sized>
    NativeWindow for T
{
}

/// Compositor effects on a window: today, blurring what is behind a translucent window
/// (Wayland `ext-background-effect-v1`).
pub trait WindowEffects: Send {
    /// Blurs what is behind `region` (the union of its rectangles) of `window`, or drops the
    /// blur when `region` is `None`. The change shows when the window next draws. Answers
    /// `unsupported` when the window system or compositor cannot blur, and changes nothing
    /// then.
    fn set_background_blur(
        &mut self,
        window: &dyn NativeWindow,
        region: Option<&[RegionRect]>,
    ) -> Result<(), Error>;
}
