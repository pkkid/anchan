//! The Fixture backend: every trait served from files and memory, for tests and headless runs.

use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use shade_core::{Color, Error, ErrorCode, PixelRect, ScaleFactor};

use crate::image::{MAX_PIXELS, RgbaImage};
use crate::monitor::{Monitor, MonitorLayout};
use crate::traits::{
    Appearance, CaptureMode, CaptureRequest, Clipboard, ClipboardData, ColorSampler, ColorScheme,
    FileChooser, FileRequest, Incoming, Instance, InstanceRequest, Launcher, Monitors,
    Notification, Notifier, RegionRect, Role, ScreenSource, Screenshot, Shortcut, Shortcuts, Tray,
    TrayMenu, WindowEffects,
};

/// The largest fixture file read from disk: enough for a [`MAX_PIXELS`] RGBA PNG stored raw.
const MAX_FILE_BYTES: u64 = MAX_PIXELS * 4 + (1 << 20);

/// How long [`Instance::forward`] waits for the primary's answer before failing with `io`.
const FORWARD_TIMEOUT: Duration = Duration::from_secs(30);

/// One desktop service, to script a failure with [`Fixture::fail_next`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Service {
    /// [`ScreenSource`].
    Screen,
    /// [`ColorSampler`].
    Sampler,
    /// [`Clipboard`].
    Clipboard,
    /// [`Shortcuts`] (bind and unbind).
    Shortcuts,
    /// [`Tray`] (show and hide).
    Tray,
    /// [`Notifier`].
    Notifier,
    /// [`Appearance`].
    Appearance,
    /// [`FileChooser`].
    Files,
    /// [`Instance`] (acquire and forward).
    Instance,
    /// [`Launcher`] (run a command and open with).
    Launcher,
    /// [`WindowEffects`].
    Effects,
    /// [`Monitors`].
    Monitors,
}

/// A fake desktop. Clones share one state, so a test keeps a clone to script the fixture and
/// inspect what the engine did to it after handing another clone to a session.
///
/// - The screen is an image (`--screen fixture.png`), or none: then capture and pick answer
///   `unsupported`. With several monitors ([`Fixture::set_monitors`]) it is the whole desktop,
///   laid out as the Screenshot portal draws it; by default the layout is unknown.
/// - Captures return the screen image as given; `pointer` is ignored, since a fixture PNG
///   already shows a pointer or not.
/// - Area and window captures return the scripted rectangle ([`Fixture::set_area`],
///   [`Fixture::set_window`]), or the whole screen when none is set.
/// - Pick returns the screen pixel under the scripted pointer ([`Fixture::set_pointer`]).
/// - The clipboard, shortcuts, tray and notifications live in memory.
/// - Appearance reports the scripted scheme and accent ([`Fixture::set_appearance`]); by
///   default no preference and no accent.
/// - The file chooser answers the scripted path ([`Fixture::set_chosen_file`]), or `cancelled`
///   when none is set, as if the user dismissed the dialog. It records every request.
/// - Single instance: the first `acquire` across all clones is `Primary`, later ones
///   `Secondary` ([`Fixture::set_other_instance`] makes the first one `Secondary` too). A
///   `forward` from any clone queues the request for `take_requests` on any other and waits
///   for its reply.
/// - The launcher runs nothing: `run_command` answers the scripted output
///   ([`Fixture::set_command_output`]), or `unsupported` when none is set, and `open_with`
///   succeeds. Both record what they were asked ([`Fixture::commands`], [`Fixture::opened`]).
/// - Window effects record every blur request ([`Fixture::blur_requests`]) and answer
///   `unsupported`, as a compositor without the protocol does, until
///   [`Fixture::set_blur_supported`] says otherwise.
/// - [`Fixture::fail_next`] makes the next call to one service fail with a chosen code, so
///   `cancelled` and `permission_denied` paths are testable.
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
    scheme: ColorScheme,
    accent: Option<Color>,
    chosen_file: Option<PathBuf>,
    file_requests: Vec<FileRequest>,
    primary_taken: bool,
    incoming: VecDeque<Incoming>,
    command_output: Option<String>,
    commands: Vec<(String, PathBuf)>,
    opened: Vec<PathBuf>,
    blur_supported: bool,
    blur_requests: Vec<BlurRequest>,
    monitors: Vec<Monitor>,
    failures: Vec<(Service, ErrorCode)>,
}

/// One [`WindowEffects::set_background_blur`] call a [`Fixture`] saw: the region asked for
/// (`None` drops the blur). The fixture never reads the window's handles.
pub type BlurRequest = Option<Vec<RegionRect>>;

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

    /// The desktop's monitors, which the screen image shows side by side as
    /// [`MonitorLayout::pixel_rect`] maps them. Empty (the default) leaves the layout unknown.
    pub fn set_monitors(&self, monitors: Vec<Monitor>) {
        self.lock().monitors = monitors;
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

    /// The desktop's light or dark preference and accent color.
    pub fn set_appearance(&self, scheme: ColorScheme, accent: Option<Color>) {
        let mut s = self.lock();
        s.scheme = scheme;
        s.accent = accent;
    }

    /// The path the file chooser answers, for open and save alike; `None` answers
    /// `cancelled`.
    pub fn set_chosen_file(&self, path: Option<PathBuf>) {
        self.lock().chosen_file = path;
    }

    /// Every file chooser request so far, oldest first.
    pub fn file_requests(&self) -> Vec<FileRequest> {
        self.lock().file_requests.clone()
    }

    /// Whether another Shade already holds the app name, so the next `acquire` is `Secondary`.
    pub fn set_other_instance(&self, running: bool) {
        self.lock().primary_taken = running;
    }

    /// What [`Launcher::run_command`] answers, as if the command printed it; `None` (the
    /// default) answers `unsupported`.
    pub fn set_command_output(&self, output: Option<String>) {
        self.lock().command_output = output;
    }

    /// Every command line run so far, with its file, oldest first.
    pub fn commands(&self) -> Vec<(String, PathBuf)> {
        self.lock().commands.clone()
    }

    /// Every file handed to "Open with..." so far, oldest first.
    pub fn opened(&self) -> Vec<PathBuf> {
        self.lock().opened.clone()
    }

    /// Makes the next call to `service` fail with `code`, once. Scripting the same service
    /// twice queues both failures, oldest first.
    pub fn fail_next(&self, service: Service, code: ErrorCode) {
        self.lock().failures.push((service, code));
    }

    /// The scripted failure for `service`, if one is queued, taken off the queue.
    fn scripted(&self, service: Service) -> Result<(), Error> {
        let mut s = self.lock();
        match s.failures.iter().position(|(sv, _)| *sv == service) {
            Some(i) => {
                let (_, code) = s.failures.remove(i);
                Err(Error::new(
                    code,
                    format!("the fixture {service:?} service failed with `{code}` as scripted"),
                ))
            }
            None => Ok(()),
        }
    }

    fn choose(&self, request: FileRequest) -> Result<PathBuf, Error> {
        self.scripted(Service::Files)?;
        let mut s = self.lock();
        s.file_requests.push(request);
        s.chosen_file
            .clone()
            .ok_or_else(|| Error::new(ErrorCode::Cancelled, "the file dialog was dismissed"))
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
        self.scripted(Service::Screen)?;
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

impl Monitors for Fixture {
    fn layout(&mut self) -> Result<MonitorLayout, Error> {
        self.scripted(Service::Monitors)?;
        Ok(MonitorLayout::new(self.lock().monitors.clone()))
    }
}

impl ColorSampler for Fixture {
    fn pick(&mut self) -> Result<Color, Error> {
        self.scripted(Service::Sampler)?;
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
        self.scripted(Service::Clipboard)?;
        Ok(self.lock().clipboard.clone())
    }

    fn write(&mut self, data: ClipboardData) -> Result<(), Error> {
        self.scripted(Service::Clipboard)?;
        self.lock().clipboard = Some(data);
        Ok(())
    }
}

impl Shortcuts for Fixture {
    fn bind(&mut self, shortcut: Shortcut) -> Result<(), Error> {
        self.scripted(Service::Shortcuts)?;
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
        self.scripted(Service::Shortcuts)?;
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
        self.scripted(Service::Tray)?;
        self.lock().tray = Some(menu);
        Ok(())
    }

    fn hide(&mut self) -> Result<(), Error> {
        self.scripted(Service::Tray)?;
        self.lock().tray = None;
        Ok(())
    }

    fn take_clicks(&mut self) -> Vec<String> {
        std::mem::take(&mut self.lock().clicks)
    }
}

impl Notifier for Fixture {
    fn notify(&mut self, notification: Notification) -> Result<(), Error> {
        self.scripted(Service::Notifier)?;
        self.lock().notifications.push(notification);
        Ok(())
    }
}

impl Appearance for Fixture {
    fn color_scheme(&mut self) -> Result<ColorScheme, Error> {
        self.scripted(Service::Appearance)?;
        Ok(self.lock().scheme)
    }

    fn accent(&mut self) -> Result<Option<Color>, Error> {
        self.scripted(Service::Appearance)?;
        Ok(self.lock().accent)
    }
}

impl FileChooser for Fixture {
    fn open(&mut self, request: FileRequest) -> Result<PathBuf, Error> {
        self.choose(request)
    }

    fn save(&mut self, request: FileRequest) -> Result<PathBuf, Error> {
        self.choose(request)
    }
}

impl Instance for Fixture {
    fn acquire(&mut self) -> Result<Role, Error> {
        self.scripted(Service::Instance)?;
        let mut s = self.lock();
        if s.primary_taken {
            Ok(Role::Secondary)
        } else {
            s.primary_taken = true;
            Ok(Role::Primary)
        }
    }

    fn forward(&mut self, request: InstanceRequest) -> Result<String, Error> {
        self.scripted(Service::Instance)?;
        let (tx, rx) = mpsc::channel();
        self.lock().incoming.push_back(Incoming::new(request, tx));
        // The lock is released here, so the primary can take the request from another thread.
        rx.recv_timeout(FORWARD_TIMEOUT).map_err(|e| {
            Error::new(
                ErrorCode::Io,
                format!("the running Shade did not answer the forwarded request: {e}"),
            )
        })
    }

    fn take_requests(&mut self) -> Vec<Incoming> {
        self.lock().incoming.drain(..).collect()
    }
}

impl Launcher for Fixture {
    fn run_command(&mut self, cmdline: &str, file: &Path) -> Result<String, Error> {
        self.scripted(Service::Launcher)?;
        let mut s = self.lock();
        s.commands.push((cmdline.to_owned(), file.to_path_buf()));
        s.command_output.clone().ok_or_else(|| {
            Error::new(
                ErrorCode::Unsupported,
                "this session runs no commands; run Shade on a desktop",
            )
        })
    }

    fn open_with(&mut self, file: &Path) -> Result<(), Error> {
        self.scripted(Service::Launcher)?;
        self.lock().opened.push(file.to_path_buf());
        Ok(())
    }
}

impl Fixture {
    /// Whether window effects can blur (a compositor with `ext-background-effect-v1`).
    pub fn set_blur_supported(&self, supported: bool) {
        self.lock().blur_supported = supported;
    }

    /// Every blur request so far, oldest first, whether or not it was supported.
    pub fn blur_requests(&self) -> Vec<BlurRequest> {
        self.lock().blur_requests.clone()
    }
}

impl WindowEffects for Fixture {
    fn set_background_blur(
        &mut self,
        _window: &dyn crate::traits::NativeWindow,
        region: Option<&[RegionRect]>,
    ) -> Result<(), Error> {
        self.scripted(Service::Effects)?;
        let mut s = self.lock();
        s.blur_requests.push(region.map(<[RegionRect]>::to_vec));
        if s.blur_supported {
            Ok(())
        } else {
            Err(Error::new(
                ErrorCode::Unsupported,
                "this compositor cannot blur behind windows",
            ))
        }
    }
}
