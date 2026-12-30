//! How fast a transfer goes and how long it has left, from the bytes done at each moment.
use std::collections::VecDeque;
use std::time::Duration;

/// Before this much time and this many bytes, any estimate would be a guess.
const SETTLE: Duration = Duration::from_secs(10);
const SETTLE_BYTES: u64 = 5 * 1024 * 1024;
/// A card takes bytes into its cache at once and then stalls: the recent speed spans both.
const WINDOW: Duration = Duration::from_secs(60);
const SAMPLE_EVERY: Duration = Duration::from_secs(1);
/// The shown speed holds still this long, so the time left does not flicker.
const HOLD: Duration = Duration::from_secs(5);
const RECENT_WEIGHT: f64 = 0.25;

/// It reads no clock: the caller says how long the transfer has run.
#[derive(Default)]
pub struct Pace { samples: VecDeque<(Duration, u64)>, shown: Option<(Duration, f64)> }
impl Pace {
    pub fn at(&mut self, elapsed: Duration, done: u64) {
        if self.samples.back().is_none_or(|(at, _)| elapsed.saturating_sub(*at) >= SAMPLE_EVERY) { self.samples.push_back((elapsed, done)); }
        while self.samples.len() > 2 && self.samples.get(1).is_some_and(|(at, _)| elapsed.saturating_sub(*at) >= WINDOW) { self.samples.pop_front(); }
        if elapsed < SETTLE || done < SETTLE_BYTES || self.shown.is_some_and(|(at, _)| elapsed.saturating_sub(at) < HOLD) { return; }
        let average = done as f64 / elapsed.as_secs_f64();
        let recent = self.samples.front().filter(|(at, _)| elapsed > *at)
            .map_or(average, |(at, bytes)| done.saturating_sub(*bytes) as f64 / (elapsed - *at).as_secs_f64());
        let speed = average * (1.0 - RECENT_WEIGHT) + recent.clamp(average / 2.0, average * 2.0) * RECENT_WEIGHT;
        self.shown = Some((elapsed, speed));
    }
    /// Bytes a second, once there is enough to say.
    pub fn speed(&self) -> Option<u64> { self.shown.map(|(_, speed)| speed as u64).filter(|speed| *speed > 0) }
    pub fn left(&self, done: u64, total: u64) -> Option<Duration> {
        self.speed().map(|speed| Duration::from_secs(total.saturating_sub(done) / speed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MIB: u64 = 1024 * 1024;

    #[test]
    fn nothing_is_said_before_there_is_enough_to_say() {
        let mut pace = Pace::default();
        for second in 0..10 { pace.at(Duration::from_secs(second), second * 10 * MIB); }
        assert_eq!(pace.speed(), None);
        let mut slow = Pace::default();
        for second in 0..60 { slow.at(Duration::from_secs(second), second * 1024); }
        assert_eq!(slow.speed(), None, "too few bytes");
        assert_eq!(slow.left(0, MIB), None);
    }

    #[test]
    fn a_steady_transfer_gives_its_speed_and_time() {
        let mut pace = Pace::default();
        for second in 0..=30 { pace.at(Duration::from_secs(second), second * 10 * MIB); }
        assert_eq!(pace.speed(), Some(10 * MIB));
        assert_eq!(pace.left(300 * MIB, 600 * MIB), Some(Duration::from_secs(30)));
        assert_eq!(pace.left(600 * MIB, 600 * MIB), Some(Duration::ZERO));
    }

    #[test]
    fn a_burst_and_a_stall_move_the_speed_little_and_never_past_double_or_half() {
        let mut pace = Pace::default();
        for second in 0..=100 { pace.at(Duration::from_secs(second), second * 10 * MIB); }
        for second in 101..=160 { pace.at(Duration::from_secs(second), 1000 * MIB); }
        let average = 1000.0 / 160.0;
        let speed = pace.speed().unwrap() as f64 / MIB as f64;
        assert!(speed < average && speed > average * 0.8, "{speed} against {average}");
    }

    #[test]
    fn the_shown_speed_holds_for_five_seconds() {
        let mut pace = Pace::default();
        for second in 0..=10 { pace.at(Duration::from_secs(second), second * 10 * MIB); }
        let shown = pace.speed();
        pace.at(Duration::from_secs(12), 500 * MIB);
        assert_eq!(pace.speed(), shown);
        pace.at(Duration::from_secs(15), 500 * MIB);
        assert_ne!(pace.speed(), shown);
    }
}
