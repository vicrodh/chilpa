//! Audio devices coming and going, as the operating system tells it.
//!
//! One thread per watcher, asleep in the kernel until a device event or the
//! stop arrives: there is no polling (ADR-018). A burst of events is told
//! once it settles, as a counter that moves: `QUIET_MS` after the last event
//! and once more `LATE_MS` after it, for a sound server that publishes its
//! output some time after the kernel announced the card. Whoever reads the
//! counter lists the outputs again when it moves; the watcher itself never
//! opens a device.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod fd_loop;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
use self::linux as platform;
#[cfg(target_os = "macos")]
use self::macos as platform;
#[cfg(target_os = "windows")]
use self::windows as platform;

/// How long a burst of events has to be quiet before it is told.
pub const QUIET_MS: u64 = 500;

/// When it is told once more, counted from the last event.
pub const LATE_MS: u64 = 2_500;

const STEPS: [u64; 2] = [QUIET_MS, LATE_MS];

/// When a burst of device events has settled. The caller passes the time.
#[derive(Debug, Default)]
pub struct Settle {
    last: Option<u64>,
    told: usize,
}

impl Settle {
    /// A device event at `now_ms`: the burst starts over.
    pub fn event(&mut self, now_ms: u64) {
        self.last = Some(now_ms);
        self.told = 0;
    }

    /// How long until the next telling is due; `None` with nothing pending,
    /// which is when the watcher sleeps until the next event.
    pub fn wait_ms(&self, now_ms: u64) -> Option<u64> {
        let last = self.last?;
        let step = STEPS.get(self.told)?;
        Some(last.saturating_add(*step).saturating_sub(now_ms))
    }

    /// Whether a telling is due at `now_ms`. Answering yes spends it.
    pub fn due(&mut self, now_ms: u64) -> bool {
        if self.wait_ms(now_ms) != Some(0) {
            return false;
        }
        self.told += 1;
        if self.told == STEPS.len() {
            self.last = None;
        }
        true
    }
}

/// What a platform's thread moves when a burst settles.
pub(crate) type Told = Arc<AtomicU64>;

/// The bit a platform's thread sets in [`Told`] when it ends on its own:
/// devices are then listed only when somebody asks.
pub(crate) const ENDED: u64 = 1 << 63;

/// Watches the machine's audio devices on a thread of its own, until dropped.
pub struct Watcher {
    settled: Told,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    _running: Option<platform::Running>,
}

impl Watcher {
    /// Starts watching. An error where the system refuses it (a sandbox that
    /// filters the kernel's events) and where this platform has no watcher;
    /// the outputs can still be listed again by hand.
    pub fn start() -> std::io::Result<Self> {
        let settled = Told::default();
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            let running = platform::start(Arc::clone(&settled))?;
            Ok(Self { settled, _running: Some(running) })
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            let _ = settled;
            Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "no device watcher on this platform"))
        }
    }

    /// Moves each time a burst of device events settles.
    pub fn settled(&self) -> u64 {
        self.settled.load(Ordering::Acquire) & !ENDED
    }

    /// Whether the thread ended on its own (the event source broke).
    pub fn ended(&self) -> bool {
        self.settled.load(Ordering::Acquire) & ENDED != 0
    }

    /// A watcher with no thread, moved by hand (a test of what follows it).
    #[doc(hidden)]
    pub fn stand_in() -> (Self, StandIn) {
        let settled = Told::default();
        let watcher = Self {
            settled: Arc::clone(&settled),
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            _running: None,
        };
        (watcher, StandIn { told: settled })
    }
}

/// Moves a [`Watcher::stand_in`] as a platform's thread would.
#[doc(hidden)]
pub struct StandIn {
    told: Told,
}

impl StandIn {
    /// A burst of device events settled.
    pub fn burst(&self) {
        self.told.fetch_add(1, Ordering::AcqRel);
    }

    /// The thread ended on its own.
    pub fn end(&self) {
        self.told.fetch_or(ENDED, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_is_told_when_quiet_and_once_more_later() {
        let mut settle = Settle::default();
        assert_eq!(settle.wait_ms(0), None, "nothing happened, nothing to wait for");
        settle.event(1_000);
        settle.event(1_200);
        assert_eq!(settle.wait_ms(1_300), Some(QUIET_MS - 100));
        assert!(!settle.due(1_600), "told before the burst was quiet");
        assert!(settle.due(1_200 + QUIET_MS));
        assert!(!settle.due(1_200 + QUIET_MS), "told twice for one step");
        assert_eq!(settle.wait_ms(1_200 + QUIET_MS), Some(LATE_MS - QUIET_MS));
        assert!(settle.due(1_200 + LATE_MS + 50));
        assert_eq!(settle.wait_ms(1_200 + LATE_MS + 50), None, "a settled burst keeps nothing pending");
        assert!(!settle.due(10_000));
    }

    #[test]
    fn an_event_between_the_two_tellings_starts_over() {
        let mut settle = Settle::default();
        settle.event(0);
        assert!(settle.due(QUIET_MS));
        settle.event(1_000);
        assert!(!settle.due(1_000 + QUIET_MS - 1));
        assert!(settle.due(1_000 + QUIET_MS));
        assert!(settle.due(1_000 + LATE_MS));
    }
}
