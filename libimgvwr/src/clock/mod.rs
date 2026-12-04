//! Time as a port: code that needs the time takes a [`Clock`], so tests drive a
//! [`ManualClock`] instead of waiting (docs/ARCHITECTURE.md §7.2).

use std::cell::Cell;
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

/// The time since some fixed start, never going back.
pub trait Clock {
    /// The time now.
    fn now(&self) -> Duration;
}

/// The real clock: time since it was started.
#[derive(Debug, Clone, Copy)]
pub struct SystemClock {
    start: Instant,
}

impl SystemClock {
    /// A clock at zero now.
    pub fn start() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.start.elapsed()
    }
}

/// A clock that moves only when told: the fake for tests.
#[derive(Debug, Default)]
pub struct ManualClock {
    now: Cell<Duration>,
}

impl ManualClock {
    /// A clock at zero.
    pub fn new() -> Self {
        Self::default()
    }

    /// Moves the time on by `by`.
    pub fn advance(&self, by: Duration) {
        self.now.set(self.now.get().saturating_add(by));
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Duration {
        self.now.get()
    }
}
