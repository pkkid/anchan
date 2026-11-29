//! [`PortalAppearance`]: [`Appearance`] on the Settings portal's `org.freedesktop.appearance`
//! namespace (`color-scheme` and `accent-color`).
//!
//! The UI asks for the look every frame, so the portal is read once and then kept up to date
//! by its `SettingChanged` signal on a background thread. Every later call answers from that
//! cache and never touches the bus.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use shade_core::{Color, Error};
use shade_platform::{Appearance, ColorScheme};

use crate::portal::{Failure, block_on, connection, failure_of};

/// How long a failed read is kept before the portal is asked again, so a desktop with no
/// Settings portal is not asked every frame.
pub const RETRY_AFTER: Duration = Duration::from_secs(10);

/// One change the Settings portal reported.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    /// A new raw `color-scheme` value (0 no preference, 1 dark, 2 light).
    ColorScheme(u32),
    /// A new raw `accent-color` value: sRGB floats, out of range meaning "none".
    Accent([f64; 3]),
}

/// Where a [`SettingsBackend`] reports changes. Called from the backend's own thread.
pub type ChangeSink = Box<dyn FnMut(Change) + Send>;

/// The seam between [`PortalAppearance`] and D-Bus.
pub trait SettingsBackend: Send {
    /// The raw `color-scheme` value, or `None` when the desktop does not set it.
    fn color_scheme(&mut self) -> Result<Option<u32>, Failure>;
    /// The raw `accent-color` value, or `None` when the desktop does not set it.
    fn accent(&mut self) -> Result<Option<[f64; 3]>, Failure>;
    /// Starts reporting changes of either value to `sink`, until the process ends.
    fn watch(&mut self, sink: ChangeSink) -> Result<(), Failure>;
}

/// The real backend: the Settings portal over the shared session bus.
#[derive(Debug, Clone, Copy, Default)]
pub struct DesktopSettings;

/// The namespace Shade reads.
pub const NAMESPACE: &str = "org.freedesktop.appearance";
/// The light or dark preference key.
pub const COLOR_SCHEME_KEY: &str = "color-scheme";
/// The accent color key.
pub const ACCENT_KEY: &str = "accent-color";

impl DesktopSettings {
    fn proxy() -> Result<ashpd::desktop::settings::Settings, Failure> {
        let conn = connection()?;
        block_on(ashpd::desktop::settings::Settings::with_connection(conn)).map_err(failure_of)
    }

    fn read<T>(key: &str) -> Result<Option<T>, Failure>
    where
        T: TryFrom<zbus::zvariant::OwnedValue>,
        ashpd::Error: From<<T as TryFrom<zbus::zvariant::OwnedValue>>::Error>,
    {
        let settings = Self::proxy()?;
        match block_on(settings.read::<T>(NAMESPACE, key)) {
            Ok(value) => Ok(Some(value)),
            // The desktop does not set this key (or this portal is too old to know it).
            Err(ashpd::Error::Portal(ashpd::PortalError::NotFound(_))) => Ok(None),
            Err(e) => Err(failure_of(e)),
        }
    }
}

impl SettingsBackend for DesktopSettings {
    fn color_scheme(&mut self) -> Result<Option<u32>, Failure> {
        Self::read::<u32>(COLOR_SCHEME_KEY)
    }

    fn accent(&mut self) -> Result<Option<[f64; 3]>, Failure> {
        Ok(Self::read::<(f64, f64, f64)>(ACCENT_KEY)?.map(|(r, g, b)| [r, g, b]))
    }

    fn watch(&mut self, mut sink: ChangeSink) -> Result<(), Failure> {
        use futures_lite::StreamExt;
        let settings = Self::proxy()?;
        // The stream borrows the proxy, so both live on the watcher thread. It reports back
        // once subscribed, so the first read comes after the subscription and no change
        // falls between the two.
        let (ready, subscribed) = std::sync::mpsc::sync_channel::<Result<(), Failure>>(1);
        std::thread::Builder::new()
            .name("shade-settings".into())
            .spawn(move || {
                block_on(async move {
                    let mut stream = match settings.receive_setting_changed().await {
                        Ok(stream) => {
                            let _ = ready.send(Ok(()));
                            stream
                        }
                        Err(e) => {
                            let _ = ready.send(Err(failure_of(e)));
                            return;
                        }
                    };
                    while let Some(setting) = stream.next().await {
                        if let Some(change) = change_of(&setting) {
                            sink(change);
                        }
                    }
                });
            })
            .map_err(|e| Failure::Bus(format!("cannot start the settings watcher ({e})")))?;
        subscribed
            .recv()
            .unwrap_or_else(|_| Err(Failure::Bus("the settings watcher stopped".into())))
    }
}

/// The [`Change`] one `SettingChanged` signal carries, if it is one Shade reads.
fn change_of(setting: &ashpd::desktop::settings::Setting) -> Option<Change> {
    if setting.namespace() != NAMESPACE {
        return None;
    }
    let value = setting.value().try_clone().ok()?;
    match setting.key() {
        COLOR_SCHEME_KEY => u32::try_from(value).ok().map(Change::ColorScheme),
        ACCENT_KEY => <(f64, f64, f64)>::try_from(value)
            .ok()
            .map(|(r, g, b)| Change::Accent([r, g, b])),
        _ => None,
    }
}

/// The portal's `color-scheme` value as a [`ColorScheme`]. Unknown values (and an unset key)
/// are no preference.
pub fn scheme_of(raw: Option<u32>) -> ColorScheme {
    match raw {
        Some(1) => ColorScheme::Dark,
        Some(2) => ColorScheme::Light,
        _ => ColorScheme::NoPreference,
    }
}

/// The portal's `accent-color` value as a [`Color`]. The portal says a value outside `0..=1`
/// means "no accent"; so does a NaN or infinity, and an unset key. `None` leaves the UI on its
/// token default.
pub fn accent_of(raw: Option<[f64; 3]>) -> Option<Color> {
    let [r, g, b] = raw?;
    if ![r, g, b].iter().all(|v| (0.0..=1.0).contains(v)) {
        return None;
    }
    Color::rgb(r, g, b).ok()
}

#[derive(Debug, Default)]
struct Look {
    scheme: ColorScheme,
    accent: Option<Color>,
    /// The signal reported this key, so its value is newer than any read still under way.
    scheme_signalled: bool,
    accent_signalled: bool,
}

#[derive(Debug)]
enum Loaded {
    /// Not read yet.
    No,
    /// Read, and watched for changes.
    Yes,
    /// The last read failed at this time.
    Failed(Error, Instant),
}

/// [`Appearance`] over a [`SettingsBackend`], cached and kept current by its change signal.
pub struct PortalAppearance<B: SettingsBackend> {
    backend: B,
    look: Arc<Mutex<Look>>,
    loaded: Loaded,
    watching: bool,
}

/// The real appearance service.
pub type LinuxAppearance = PortalAppearance<DesktopSettings>;

impl Default for PortalAppearance<DesktopSettings> {
    fn default() -> Self {
        PortalAppearance::new(DesktopSettings)
    }
}

impl<B: SettingsBackend> std::fmt::Debug for PortalAppearance<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PortalAppearance")
            .field("look", &*lock(&self.look))
            .field("loaded", &self.loaded)
            .finish_non_exhaustive()
    }
}

fn lock(look: &Mutex<Look>) -> MutexGuard<'_, Look> {
    // The sink only writes plain values, so a poisoned lock still holds a whole `Look`.
    look.lock().unwrap_or_else(|e| e.into_inner())
}

impl<B: SettingsBackend> PortalAppearance<B> {
    /// An appearance service over `backend`. Nothing is read until the first call.
    pub fn new(backend: B) -> PortalAppearance<B> {
        PortalAppearance {
            backend,
            look: Arc::new(Mutex::new(Look::default())),
            loaded: Loaded::No,
            watching: false,
        }
    }

    /// The backend, to inspect a fake.
    pub fn backend(&self) -> &B {
        &self.backend
    }

    /// Reads and watches the portal once; after a failure, again only after [`RETRY_AFTER`].
    fn load(&mut self) -> Result<(), Error> {
        match &self.loaded {
            Loaded::Yes => return Ok(()),
            Loaded::Failed(err, at) if at.elapsed() < RETRY_AFTER => return Err(err.clone()),
            _ => {}
        }
        match self.read_and_watch() {
            Ok(()) => {
                self.loaded = Loaded::Yes;
                Ok(())
            }
            Err(err) => {
                self.loaded = Loaded::Failed(err.clone(), Instant::now());
                Err(err)
            }
        }
    }

    fn read_and_watch(&mut self) -> Result<(), Error> {
        if !self.watching {
            self.watch()?;
            self.watching = true;
        }
        let scheme = scheme_of(self.backend.color_scheme()?);
        let accent = accent_of(self.backend.accent()?);
        // A key the signal already reported keeps that newer value.
        let mut look = lock(&self.look);
        if !look.scheme_signalled {
            look.scheme = scheme;
        }
        if !look.accent_signalled {
            look.accent = accent;
        }
        Ok(())
    }

    /// Subscribes before the first read, so no change falls between the two. A watch that
    /// started stays; a retry after a failed read only reads again.
    fn watch(&mut self) -> Result<(), Error> {
        let look = Arc::clone(&self.look);
        self.backend.watch(Box::new(move |change| {
            let mut look = lock(&look);
            match change {
                Change::ColorScheme(raw) => {
                    look.scheme = scheme_of(Some(raw));
                    look.scheme_signalled = true;
                }
                Change::Accent(raw) => {
                    look.accent = accent_of(Some(raw));
                    look.accent_signalled = true;
                }
            }
        }))?;
        Ok(())
    }
}

impl<B: SettingsBackend> Appearance for PortalAppearance<B> {
    fn color_scheme(&mut self) -> Result<ColorScheme, Error> {
        self.load()?;
        Ok(lock(&self.look).scheme)
    }

    fn accent(&mut self) -> Result<Option<Color>, Error> {
        self.load()?;
        Ok(lock(&self.look).accent)
    }
}
