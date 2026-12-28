//! How long the rest takes, told from how long the last ones took.

use std::collections::VecDeque;
use std::time::Duration;

/// Tracks heard before anything is said: fewer are no measure.
const FEWEST: usize = 10;
/// Tracks it is told from. The computer may be busier now than it was.
const LAST: usize = 60;

/// Notes when each track was done. One pass, at one speed, since `restart`.
#[derive(Debug, Default)]
pub struct Meter {
    /// How many were done, and when.
    marks: VecDeque<(usize, Duration)>,
}

impl Meter {
    /// Another pass, or another speed: what came before says nothing of it.
    pub fn restart(&mut self) {
        self.marks.clear();
    }

    /// `done` tracks of the pass were done at `now`, by a clock that never
    /// goes back.
    pub fn done(&mut self, done: usize, now: Duration) {
        if self.marks.back().is_some_and(|(before, _)| done < *before) {
            self.restart();
        }
        self.marks.push_back((done, now));
        while self.marks.len() > LAST {
            self.marks.pop_front();
        }
    }

    /// About how long `tracks` more take, or `None` when there is not enough
    /// to tell it from.
    pub fn left(&self, tracks: usize) -> Option<Duration> {
        let (first, began) = self.marks.front()?;
        let (last, ended) = self.marks.back()?;
        let heard = last - first;
        (heard >= FEWEST).then(|| ended.saturating_sub(*began).mul_f64(tracks as f64 / heard as f64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(seconds: usize) -> Duration {
        Duration::from_secs(seconds as u64)
    }

    #[test]
    fn nothing_is_promised_from_fewer_than_ten_tracks() {
        let mut meter = Meter::default();
        assert_eq!(meter.left(100), None);
        for done in 0..10 {
            meter.done(done, seconds(done * 2));
            assert_eq!(meter.left(100), None, "after {done}");
        }
        meter.done(10, seconds(20));
        assert_eq!(meter.left(100), Some(seconds(200)));
        assert_eq!(meter.left(0), Some(Duration::ZERO));
    }

    #[test]
    fn the_last_tracks_count_and_the_first_are_forgotten() {
        let mut meter = Meter::default();
        (0..100).for_each(|done| meter.done(done, seconds(done * 10)));
        (100..200).for_each(|done| meter.done(done, seconds(1000 + done)));
        assert_eq!(meter.left(60), Some(seconds(60)));
    }

    #[test]
    fn another_pass_or_speed_starts_over() {
        let mut meter = Meter::default();
        (0..30).for_each(|done| meter.done(done, seconds(done)));
        meter.done(1, seconds(40));
        assert_eq!(meter.left(10), None, "it counts from one again");
        (2..30).for_each(|done| meter.done(done, seconds(40 + done)));
        assert!(meter.left(10).is_some());
        meter.restart();
        assert_eq!(meter.left(10), None);
    }
}
