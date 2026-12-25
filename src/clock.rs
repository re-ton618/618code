//! How long the app runs, which is what every wait in it is measured by. It
//! goes on while the computer sleeps, and never back.
//!
//! Neither of the usual clocks does both: an [`Instant`] stands still in
//! sleep, and what came after would be told as of hours before; the
//! system's is set anew now and then, and a wait that began before that
//! would last for hours or end at once.

use std::time::Duration;

use nsh_core::time::{Instant, manual, now};

/// A moment, to be asked how long ago it was.
#[derive(Clone, Copy)]
pub(crate) struct Moment {
    /// By the app's own clock, which is moved by hand in tests.
    of_app: Instant,
    /// By the one that goes on in sleep, where there is one.
    of_system: Option<Duration>,
}

impl Moment {
    pub(crate) fn now() -> Self {
        Self {
            of_app: now(),
            of_system: through_sleep().filter(|_| !manual()),
        }
    }

    pub(crate) fn elapsed(self) -> Duration {
        match self.of_system.zip(through_sleep()) {
            Some((then, now)) => now.saturating_sub(then),
            None => now().saturating_duration_since(self.of_app),
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn through_sleep() -> Option<Duration> {
    use rustix::time::{ClockId, clock_gettime};

    #[cfg(target_os = "linux")]
    const CLOCK: ClockId = ClockId::Boottime;
    // Apple's, unlike Linux's, goes on in sleep.
    #[cfg(target_os = "macos")]
    const CLOCK: ClockId = ClockId::Monotonic;
    clock_gettime(CLOCK).try_into().ok()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn through_sleep() -> Option<Duration> {
    None
}
