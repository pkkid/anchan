//! The Fixture backend: every trait served from files and memory, for tests and headless runs.

use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use shade_core::{Color, Error, ErrorCode, PixelRect, ScaleFactor};

use crate::image::{MAX_PIXELS, RgbaImage};
use crate::traits::{
    CaptureMode, CaptureRequest, Clipboard, ClipboardData, ColorSampler, Notification, Notifier,
    ScreenSource, Screenshot, Shortcut, Shortcuts, Tray, TrayMenu,
};

/// The largest fixture file read from disk: enough for a [`MAX_PIXELS`] RGBA PNG stored raw.
const MAX_FILE_BYTES: u64 = MAX_PIXELS * 4 + (1 << 20);

/// A fake desktop. Clones share one state, so a test keeps a clone to script the fixture and
/// inspect what the engine did to it after handing another clone to a session.
///
/// - The screen is an image (`--screen fixture.png`), or none: then capture and pick answer
///   `unsupported`.
/// - Captures return the screen image as given; `pointer` is ignored, since a fixture PNG
///   already shows a pointer or not.
/// - Area and window captures return the scripted rectangle ([`Fixture::set_area`],
///   [`Fixture::set_window`]), or the whole screen when none is set.
/// - Pick returns the screen pixel under the scripted pointer ([`Fixture::set_pointer`]).
/// - The clipboard, shortcuts, tray and notifications live in memory.
#[derive(Debug, Clone, Default)]
pub struct Fixture {
    state: Arc<Mutex<State>>,
}

#[derive(Debug, Default)]
struct State {
    screen: Option<RgbaImage>,
    scale: ScaleFactor,
    area: Option<PixelRect>,
    window: Option<PixelRect>,
    pointer: (u32, u32),
    clipboard: Option<ClipboardData>,
    bindings: Vec<Shortcut>,
    activations: Vec<String>,
    tray: Option<TrayMenu>,
    clicks: Vec<String>,
    notifications: Vec<Notification>,
}

impl Fixture {
    /// A fixture with no screen and empty clipboard.
    pub fn new() -> Fixture {
        Fixture::default()
    }

    /// A fixture whose screen is the given image.
    pub fn with_screen(screen: RgbaImage) -> Fixture {
        let f = Fixture::new();
        f.lock().screen = Some(screen);
        f
    }

    /// A fixture whose screen is the PNG at `path` (the CLI's `--screen fixture.png`). A
    /// missing or unreadable file fails with `io`, a broken PNG with `bad_params`.
    pub fn from_screen_file(path: &Path) -> Result<Fixture, Error> {
        let io = |e: std::io::Error| {
            Error::new(
                ErrorCode::Io,
                format!("cannot read fixture screen {}: {e}", path.display()),
            )
        };
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .map_err(io)?
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(io)?;
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_FILE_BYTES {
            return Err(Error::bad_params(format!(
                "fixture screen {} is too large",
                path.display()
            )));
        }
        let image = RgbaImage::from_png(&bytes).map_err(|e| {
            Error::bad_params(format!("fixture screen {}: {}", path.display(), e.message))
        })?;
        Ok(Fixture::with_screen(image))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A test that panicked while holding the lock leaves the state readable.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Replaces the screen, or removes it with `None`.
    pub fn set_screen(&self, screen: Option<RgbaImage>) {
        self.lock().screen = screen;
    }

    /// Sets the screen's scale factor (1 by default).
    pub fn set_scale(&self, scale: ScaleFactor) {
        self.lock().scale = scale;
    }

    /// The rectangle an area capture "selects"; `None` selects the whole screen.
    pub fn set_area(&self, area: Option<PixelRect>) {
        self.lock().area = area;
    }

    /// The rectangle a window capture "picks"; `None` picks the whole screen.
    pub fn set_window(&self, window: Option<PixelRect>) {
        self.lock().window = window;
    }

    /// Where the pointer rests for [`ColorSampler::pick`], in screen pixels.
    pub fn set_pointer(&self, x: u32, y: u32) {
        self.lock().pointer = (x, y);
    }

    /// The clipboard contents, as a desktop app would see them.
    pub fn clipboard(&self) -> Option<ClipboardData> {
        self.lock().clipboard.clone()
    }

    /// Puts something on the clipboard, as another app would.
    pub fn set_clipboard(&self, data: Option<ClipboardData>) {
        self.lock().clipboard = data;
    }

    /// Presses an accelerator: queues the command bound to it, if any. Returns whether one was.
    pub fn press(&self, accel: &str) -> bool {
        let mut s = self.lock();
        let hit = s
            .bindings
            .iter()
            .find(|b| b.accel == accel)
            .map(|b| b.command.clone());
        match hit {
            Some(command) => {
                s.activations.push(command);
                true
            }
            None => false,
        }
    }

    /// The tray menu, or `None` while the icon is hidden.
    pub fn tray(&self) -> Option<TrayMenu> {
        self.lock().tray.clone()
    }

    /// Clicks a tray entry by command id. Returns whether the tray shows such an entry.
    pub fn click_tray(&self, command: &str) -> bool {
        let mut s = self.lock();
        let shown = s
            .tray
            .as_ref()
            .is_some_and(|m| m.items.iter().any(|i| i.command == command));
        if shown {
            s.clicks.push(command.to_owned());
        }
        shown
    }

    /// Every notification shown so far, oldest first.
    pub fn notifications(&self) -> Vec<Notification> {
        self.lock().notifications.clone()
    }
}

fn no_screen() -> Error {
    Error::new(
        ErrorCode::Unsupported,
        "this session has no screen; run with --screen <fixture.png> or on a desktop",
    )
}

impl ScreenSource for Fixture {
    fn capture(&mut self, request: CaptureRequest) -> Result<Screenshot, Error> {
        let s = self.lock();
        let screen = s.screen.as_ref().ok_or_else(no_screen)?;
        let rect = match request.mode {
            CaptureMode::Screen => None,
            CaptureMode::Area => s.area,
            CaptureMode::Window => s.window,
        };
        let image = match rect {
            None => screen.clone(),
            Some(r) => screen.crop(r).ok_or_else(|| {
                Error::new(
                    ErrorCode::Cancelled,
                    "the fixture selection lies outside the screen",
                )
            })?,
        };
        Ok(Screenshot {
            image,
            scale: s.scale,
        })
    }
}

impl ColorSampler for Fixture {
    fn pick(&mut self) -> Result<Color, Error> {
        let s = self.lock();
        let screen = s.screen.as_ref().ok_or_else(no_screen)?;
        let (x, y) = s.pointer;
        screen.pixel(x, y).ok_or_else(|| {
            Error::new(
                ErrorCode::Cancelled,
                format!("the fixture pointer ({x}, {y}) lies outside the screen"),
            )
        })
    }
}

impl Clipboard for Fixture {
    fn read(&mut self) -> Result<Option<ClipboardData>, Error> {
        Ok(self.lock().clipboard.clone())
    }

    fn write(&mut self, data: ClipboardData) -> Result<(), Error> {
        self.lock().clipboard = Some(data);
        Ok(())
    }
}

impl Shortcuts for Fixture {
    fn bind(&mut self, shortcut: Shortcut) -> Result<(), Error> {
        let mut s = self.lock();
        if let Some(other) = s
            .bindings
            .iter()
            .find(|b| b.accel == shortcut.accel && b.command != shortcut.command)
        {
            return Err(Error::bad_params(format!(
                "{} is already bound to `{}`",
                shortcut.accel, other.command
            )));
        }
        s.bindings.retain(|b| b.command != shortcut.command);
        s.bindings.push(shortcut);
        Ok(())
    }

    fn unbind(&mut self, command: &str) -> Result<(), Error> {
        self.lock().bindings.retain(|b| b.command != command);
        Ok(())
    }

    fn bindings(&self) -> Vec<Shortcut> {
        self.lock().bindings.clone()
    }

    fn take_activations(&mut self) -> Vec<String> {
        std::mem::take(&mut self.lock().activations)
    }
}

impl Tray for Fixture {
    fn show(&mut self, menu: TrayMenu) -> Result<(), Error> {
        self.lock().tray = Some(menu);
        Ok(())
    }

    fn hide(&mut self) -> Result<(), Error> {
        self.lock().tray = None;
        Ok(())
    }

    fn take_clicks(&mut self) -> Vec<String> {
        std::mem::take(&mut self.lock().clicks)
    }
}

impl Notifier for Fixture {
    fn notify(&mut self, notification: Notification) -> Result<(), Error> {
        self.lock().notifications.push(notification);
        Ok(())
    }
}
