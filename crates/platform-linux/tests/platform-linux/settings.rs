//! `PortalAppearance` over a fake Settings portal: scheme and accent mapping, the cache, the
//! change signal and error codes.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use shade_core::{Color, ErrorCode};
use shade_platform::{Appearance, ColorScheme};
use shade_platform_linux::settings::{Change, ChangeSink, accent_of, scheme_of};
use shade_platform_linux::{Failure, PortalAppearance, SettingsBackend};

use super::screenshot::failures;

#[derive(Default)]
struct State {
    scheme: Option<u32>,
    accent: Option<[f64; 3]>,
    fail: Option<Failure>,
    fail_watch: Option<Failure>,
    reads: usize,
    watches: usize,
    sink: Option<ChangeSink>,
    /// A change the signal delivers while the accent is being read.
    during_accent: Option<Change>,
}

/// A Settings portal that answers scripted values and keeps the change sink for the test.
#[derive(Clone, Default)]
struct Fake(Arc<Mutex<State>>);

impl Fake {
    fn with(scheme: Option<u32>, accent: Option<[f64; 3]>) -> Fake {
        let fake = Fake::default();
        fake.lock().scheme = scheme;
        fake.lock().accent = accent;
        fake
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sends a change the way the portal's signal would.
    fn emit(&self, change: Change) {
        let taken = self.lock().sink.take();
        if let Some(mut sink) = taken {
            sink(change);
            self.lock().sink = Some(sink);
        }
    }
}

impl SettingsBackend for Fake {
    fn color_scheme(&mut self) -> Result<Option<u32>, Failure> {
        let mut s = self.lock();
        s.reads += 1;
        match &s.fail {
            Some(f) => Err(f.clone()),
            None => Ok(s.scheme),
        }
    }

    fn accent(&mut self) -> Result<Option<[f64; 3]>, Failure> {
        let during = self.lock().during_accent.take();
        if let Some(change) = during {
            self.emit(change);
        }
        let mut s = self.lock();
        s.reads += 1;
        match &s.fail {
            Some(f) => Err(f.clone()),
            None => Ok(s.accent),
        }
    }

    fn watch(&mut self, sink: ChangeSink) -> Result<(), Failure> {
        let mut s = self.lock();
        s.watches += 1;
        if let Some(f) = &s.fail_watch {
            return Err(f.clone());
        }
        s.sink = Some(sink);
        Ok(())
    }
}

#[test]
fn dark_light_and_no_preference_map_to_the_scheme() {
    for (raw, scheme) in [
        (Some(1), ColorScheme::Dark),
        (Some(2), ColorScheme::Light),
        (Some(0), ColorScheme::NoPreference),
        (Some(7), ColorScheme::NoPreference),
        (None, ColorScheme::NoPreference),
    ] {
        let mut look = PortalAppearance::new(Fake::with(raw, None));
        assert_eq!(look.color_scheme().unwrap(), scheme, "{raw:?}");
        assert_eq!(scheme_of(raw), scheme);
    }
}

#[test]
fn the_accent_comes_back_as_srgb() {
    let mut look = PortalAppearance::new(Fake::with(Some(1), Some([0.21, 0.52, 0.89])));
    assert_eq!(
        look.accent().unwrap(),
        Some(Color::rgb(0.21, 0.52, 0.89).unwrap())
    );
}

#[test]
fn a_missing_or_out_of_range_accent_leaves_the_token_default() {
    let mut look = PortalAppearance::new(Fake::with(Some(1), None));
    assert_eq!(look.accent().unwrap(), None);
    // The portal says out of range means unset; GNOME sends (-1, -1, -1).
    for bad in [[-1.0, -1.0, -1.0], [0.5, 1.5, 0.5], [f64::NAN, 0.0, 0.0]] {
        assert_eq!(accent_of(Some(bad)), None, "{bad:?}");
        let mut look = PortalAppearance::new(Fake::with(Some(1), Some(bad)));
        assert_eq!(look.accent().unwrap(), None);
    }
}

#[test]
fn the_portal_is_read_once_then_served_from_the_cache() {
    let fake = Fake::with(Some(2), Some([0.0, 0.0, 1.0]));
    let mut look = PortalAppearance::new(fake.clone());
    for _ in 0..100 {
        assert_eq!(look.color_scheme().unwrap(), ColorScheme::Light);
        assert!(look.accent().unwrap().is_some());
    }
    assert_eq!(fake.lock().reads, 2);
    assert_eq!(fake.lock().watches, 1);
}

#[test]
fn a_change_signal_updates_the_cached_look() {
    let fake = Fake::with(Some(2), None);
    let mut look = PortalAppearance::new(fake.clone());
    assert_eq!(look.color_scheme().unwrap(), ColorScheme::Light);

    fake.emit(Change::ColorScheme(1));
    assert_eq!(look.color_scheme().unwrap(), ColorScheme::Dark);

    fake.emit(Change::Accent([1.0, 0.0, 0.0]));
    assert_eq!(
        look.accent().unwrap(),
        Some(Color::rgb(1.0, 0.0, 0.0).unwrap())
    );

    // The accent unset again falls back to the token default.
    fake.emit(Change::Accent([-1.0, -1.0, -1.0]));
    assert_eq!(look.accent().unwrap(), None);

    // Served from the cache: still only the first two reads.
    assert_eq!(fake.lock().reads, 2);
}

#[test]
fn a_change_during_the_first_read_is_not_lost() {
    let fake = Fake::with(Some(2), None);
    // The scheme changes to dark after it was read, while the accent is being read.
    fake.lock().during_accent = Some(Change::ColorScheme(1));
    let mut look = PortalAppearance::new(fake.clone());
    assert_eq!(look.color_scheme().unwrap(), ColorScheme::Dark);
}

#[test]
fn portal_failures_map_to_their_codes() {
    for (failure, code) in failures() {
        let fake = Fake::default();
        fake.lock().fail = Some(failure.clone());
        let mut look = PortalAppearance::new(fake);
        assert_eq!(look.color_scheme().unwrap_err().code, code, "{failure:?}");

        let fake = Fake::default();
        fake.lock().fail_watch = Some(failure.clone());
        let mut look = PortalAppearance::new(fake);
        assert_eq!(look.accent().unwrap_err().code, code, "{failure:?}");
    }
}

#[test]
fn a_failure_is_not_retried_every_frame() {
    let fake = Fake::default();
    fake.lock().fail = Some(Failure::Missing("no portal".into()));
    let mut look = PortalAppearance::new(fake.clone());
    for _ in 0..50 {
        assert_eq!(
            look.color_scheme().unwrap_err().code,
            ErrorCode::Unsupported
        );
    }
    // One read attempt (the scheme), one watch: the rest came from the kept failure.
    assert_eq!(fake.lock().reads, 1);
    assert_eq!(fake.lock().watches, 1);
}

/// The session bus address the child checks run with. Nothing listens there.
const NO_BUS: &str = "unix:path=/nonexistent/shade-M2.11-bus";
/// What a child check prints once it really ran against [`NO_BUS`].
const RAN: &str = "shade-no-bus-check-ran";

/// Whether this process runs with the [`NO_BUS`] address. Child checks do nothing otherwise,
/// so running them in the normal test run (or with `--include-ignored`) never reaches the
/// live session.
pub fn without_bus() -> bool {
    std::env::var("DBUS_SESSION_BUS_ADDRESS").is_ok_and(|a| a == NO_BUS)
}

/// Marks a child check as having run; the parent looks for this line.
pub fn ran() {
    println!("{RAN}");
}

/// Runs `test` alone in a child test process whose session bus address leads nowhere, so a
/// real portal service fails with `unsupported` and no dialog can open. Answers whether it
/// passed and really ran, with its output.
pub fn in_child_without_bus(test: &str) -> std::io::Result<(bool, String)> {
    let out = std::process::Command::new(std::env::current_exe()?)
        .args([test, "--exact", "--nocapture", "--test-threads=1"])
        .env("DBUS_SESSION_BUS_ADDRESS", NO_BUS)
        .output()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok((out.status.success() && text.contains(RAN), text))
}

#[test]
fn the_linux_platform_serves_the_portal_appearance() {
    let (passed, out) = in_child_without_bus("settings::portal_appearance_without_a_bus").unwrap();
    assert!(passed, "{out}");
}

/// The child half of `the_linux_platform_serves_the_portal_appearance`.
#[test]
fn portal_appearance_without_a_bus() {
    if !without_bus() {
        return;
    }
    let mut platform = shade_platform_linux::platform();
    // A fixture would answer no preference; the portal service has no bus to ask.
    assert_eq!(
        platform.appearance().color_scheme().unwrap_err().code,
        ErrorCode::Unsupported
    );
    assert_eq!(
        platform.appearance().accent().unwrap_err().code,
        ErrorCode::Unsupported
    );
    ran();
}
