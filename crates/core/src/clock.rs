//! Wall-clock time behind a trait, so code that stamps or compares times is testable.
//!
//! Production code takes a `&dyn Clock` (or a generic `C: Clock`) and is given a
//! [`SystemClock`]. Tests give it a [`ManualClock`] and move time by hand. Waits go through
//! [`Clock::sleep`] too, so a [`ManualClock`] turns a 5 s capture delay into an instant jump.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A source of the current time.
pub trait Clock: Send + Sync {
    /// The current wall-clock time.
    fn now(&self) -> SystemTime;
    /// Waits for `d`. The system clock blocks the thread; a [`ManualClock`] moves forward by
    /// `d` and returns at once.
    fn sleep(&self, d: Duration);
}

/// The real system clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }

    fn sleep(&self, d: Duration) {
        std::thread::sleep(d);
    }
}

/// A clock that only moves when told to. Starts at the Unix epoch.
///
/// Resolution is one nanosecond; times before the epoch are stored as the epoch, and times
/// past the year 2554 (u64 nanoseconds) saturate.
#[derive(Debug, Default)]
pub struct ManualClock {
    nanos: AtomicU64,
}

fn to_nanos(t: SystemTime) -> u64 {
    let since = t.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    u64::try_from(since.as_nanos()).unwrap_or(u64::MAX)
}

impl ManualClock {
    /// A clock stopped at `t`.
    pub fn new(t: SystemTime) -> Self {
        ManualClock {
            nanos: AtomicU64::new(to_nanos(t)),
        }
    }

    /// Jump to `t`.
    pub fn set(&self, t: SystemTime) {
        self.nanos.store(to_nanos(t), Ordering::SeqCst);
    }

    /// Move forward by `d`, saturating at the largest time the clock can hold.
    pub fn advance(&self, d: Duration) {
        let step = u64::try_from(d.as_nanos()).unwrap_or(u64::MAX);
        // try_update only fails when the closure returns None, which it never does.
        let _ = self
            .nanos
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                Some(n.saturating_add(step))
            });
    }
}

impl Clock for ManualClock {
    fn now(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_nanos(self.nanos.load(Ordering::SeqCst))
    }

    fn sleep(&self, d: Duration) {
        self.advance(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn elapsed(clock: &dyn Clock, since: SystemTime) -> Duration {
        clock.now().duration_since(since).unwrap_or(Duration::ZERO)
    }

    #[test]
    fn manual_clock_moves_only_when_told() {
        let start = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let clock = ManualClock::new(start);
        assert_eq!(clock.now(), start);
        clock.advance(Duration::from_millis(250));
        assert_eq!(elapsed(&clock, start), Duration::from_millis(250));
        clock.set(start);
        assert_eq!(clock.now(), start);
    }

    #[test]
    fn manual_clock_saturates_on_hostile_input() {
        let clock = ManualClock::default();
        assert_eq!(clock.now(), UNIX_EPOCH);
        clock.advance(Duration::MAX);
        clock.advance(Duration::MAX);
        assert_eq!(clock.now(), UNIX_EPOCH + Duration::from_nanos(u64::MAX));
        if let Some(before) = UNIX_EPOCH.checked_sub(Duration::from_secs(10)) {
            clock.set(before);
            assert_eq!(clock.now(), UNIX_EPOCH);
        }
    }

    #[test]
    fn manual_sleep_advances_without_waiting() {
        let clock = ManualClock::default();
        let started = std::time::Instant::now();
        clock.sleep(Duration::from_secs(3600));
        assert_eq!(clock.now(), UNIX_EPOCH + Duration::from_secs(3600));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn system_sleep_waits() {
        let started = std::time::Instant::now();
        SystemClock.sleep(Duration::from_millis(5));
        assert!(started.elapsed() >= Duration::from_millis(5));
    }

    #[test]
    fn system_clock_is_after_the_epoch() {
        assert!(SystemClock.now() > UNIX_EPOCH);
    }
}
