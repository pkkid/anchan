//! [`Platform`], the one handle the engine holds: one trait object per desktop service.

use std::fmt;

use crate::fixture::Fixture;
use crate::traits::{
    Appearance, Clipboard, ColorSampler, FileChooser, Instance, Launcher, Monitors, Notifier,
    ScreenSource, Shortcuts, Tray, WindowEffects,
};

/// The desktop services a session uses, each behind its trait. A backend crate
/// (`platform-linux`, ...) builds one with [`Platform::new`]; tests and headless runs use
/// [`Platform::fixture`]. Services may come from different backends, for example a real
/// clipboard with a fixture tray.
pub struct Platform {
    name: String,
    screen: Box<dyn ScreenSource>,
    sampler: Box<dyn ColorSampler>,
    clipboard: Box<dyn Clipboard>,
    shortcuts: Box<dyn Shortcuts>,
    tray: Box<dyn Tray>,
    notifier: Box<dyn Notifier>,
    appearance: Box<dyn Appearance>,
    files: Box<dyn FileChooser>,
    instance: Box<dyn Instance>,
    launcher: Box<dyn Launcher>,
    effects: Box<dyn WindowEffects>,
    monitors: Box<dyn Monitors>,
}

impl fmt::Debug for Platform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Platform")
            .field("name", &self.name)
            .finish()
    }
}

impl Default for Platform {
    /// A fixture with no screen: what a plain headless session gets.
    fn default() -> Self {
        Platform::fixture(&Fixture::new())
    }
}

/// The services a [`Platform`] is built from.
pub struct Services {
    /// Screenshots.
    pub screen: Box<dyn ScreenSource>,
    /// The eyedropper.
    pub sampler: Box<dyn ColorSampler>,
    /// The clipboard.
    pub clipboard: Box<dyn Clipboard>,
    /// Global shortcuts.
    pub shortcuts: Box<dyn Shortcuts>,
    /// The tray icon.
    pub tray: Box<dyn Tray>,
    /// Notifications.
    pub notifier: Box<dyn Notifier>,
    /// The light or dark preference and accent color.
    pub appearance: Box<dyn Appearance>,
    /// File open and save dialogs.
    pub files: Box<dyn FileChooser>,
    /// Single instance and request forwarding.
    pub instance: Box<dyn Instance>,
}

impl Platform {
    /// A platform named `name` (for logs and `app.about`) over the given services. The
    /// launcher starts as a fresh [`Fixture`] (it runs no commands); set a real one with
    /// [`Platform::with_launcher`]. Window effects likewise start as a fixture (no blur); set
    /// real ones with [`Platform::with_effects`], and the monitor layout starts unknown (a
    /// fixture with no monitors); set a real one with [`Platform::with_monitors`].
    pub fn new(name: impl Into<String>, services: Services) -> Platform {
        Platform {
            name: name.into(),
            screen: services.screen,
            sampler: services.sampler,
            clipboard: services.clipboard,
            shortcuts: services.shortcuts,
            tray: services.tray,
            notifier: services.notifier,
            appearance: services.appearance,
            files: services.files,
            instance: services.instance,
            launcher: Box::new(Fixture::new()),
            effects: Box::new(Fixture::new()),
            monitors: Box::new(Fixture::new()),
        }
    }

    /// The same platform with `monitors` telling the monitor layout.
    pub fn with_monitors(mut self, monitors: Box<dyn Monitors>) -> Platform {
        self.monitors = monitors;
        self
    }

    /// The same platform with `effects` for compositor effects on windows.
    pub fn with_effects(mut self, effects: Box<dyn WindowEffects>) -> Platform {
        self.effects = effects;
        self
    }

    /// The same platform with `launcher` running commands and "Open with...".
    pub fn with_launcher(mut self, launcher: Box<dyn Launcher>) -> Platform {
        self.launcher = launcher;
        self
    }

    /// Every service served by clones of one [`Fixture`]. Keep another clone to script it.
    pub fn fixture(fixture: &Fixture) -> Platform {
        Platform::new(
            "fixture",
            Services {
                screen: Box::new(fixture.clone()),
                sampler: Box::new(fixture.clone()),
                clipboard: Box::new(fixture.clone()),
                shortcuts: Box::new(fixture.clone()),
                tray: Box::new(fixture.clone()),
                notifier: Box::new(fixture.clone()),
                appearance: Box::new(fixture.clone()),
                files: Box::new(fixture.clone()),
                instance: Box::new(fixture.clone()),
            },
        )
        .with_launcher(Box::new(fixture.clone()))
        .with_effects(Box::new(fixture.clone()))
        .with_monitors(Box::new(fixture.clone()))
    }

    /// The backend's name, such as `"fixture"` or `"linux"`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Screenshots.
    pub fn screen(&mut self) -> &mut dyn ScreenSource {
        self.screen.as_mut()
    }

    /// The eyedropper.
    pub fn sampler(&mut self) -> &mut dyn ColorSampler {
        self.sampler.as_mut()
    }

    /// The clipboard.
    pub fn clipboard(&mut self) -> &mut dyn Clipboard {
        self.clipboard.as_mut()
    }

    /// Global shortcuts.
    pub fn shortcuts(&mut self) -> &mut dyn Shortcuts {
        self.shortcuts.as_mut()
    }

    /// The tray icon.
    pub fn tray(&mut self) -> &mut dyn Tray {
        self.tray.as_mut()
    }

    /// Notifications.
    pub fn notifier(&mut self) -> &mut dyn Notifier {
        self.notifier.as_mut()
    }

    /// The light or dark preference and accent color.
    pub fn appearance(&mut self) -> &mut dyn Appearance {
        self.appearance.as_mut()
    }

    /// File open and save dialogs.
    pub fn files(&mut self) -> &mut dyn FileChooser {
        self.files.as_mut()
    }

    /// Single instance and request forwarding.
    pub fn instance(&mut self) -> &mut dyn Instance {
        self.instance.as_mut()
    }

    /// The upload command and "Open with...".
    pub fn launcher(&mut self) -> &mut dyn Launcher {
        self.launcher.as_mut()
    }

    /// Compositor effects on windows (the ruler's background blur).
    pub fn effects(&mut self) -> &mut dyn WindowEffects {
        self.effects.as_mut()
    }

    /// The monitor layout.
    pub fn monitors(&mut self) -> &mut dyn Monitors {
        self.monitors.as_mut()
    }
}
