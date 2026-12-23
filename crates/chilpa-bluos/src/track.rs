//! What became of the one track handed over, judged from what the player
//! says of itself. A track ends in one of three ways: the player stops; its
//! position goes back to the start while it still says it plays; or it goes
//! on with its own queue and never says stop.
use crate::{Status, Word};
use std::time::{Duration, Instant};

/// How close to the end a track has to have been for any of the three to be
/// its end.
const NEAR_END: f64 = 5.0;
/// Stops in a row, one look a second, that end a track far from its end.
const STOPS: u32 = 4;
/// Looks in a row at something else playing before the player is let go.
const FOREIGN: u32 = 2;
/// How long an accepted track may take to begin.
const BEGIN: Duration = Duration::from_secs(20);
/// After this long a player that plays without naming the address plays it.
const UNNAMED: Duration = Duration::from_secs(8);
/// How far past the end the clock may run with nothing new from the player.
const OVERRUN: f64 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict { Going, Ended, /** Stopped for good, far from the end. */ Cut, Taken, Silent }

pub struct Track {
    url: String, duration: f64, handed: Instant,
    furthest: f64, begun: bool, unnamed: bool, stops: u32, foreign: u32,
}
impl Track {
    pub fn new(url: &str, duration: f64, now: Instant) -> Self {
        Self { url: url.into(), duration, handed: now, furthest: 0.0, begun: false, unnamed: false, stops: 0, foreign: 0 }
    }
    pub fn begun(&self) -> bool { self.begun }
    /// The furthest the track was heard since it began or was last moved.
    pub fn furthest(&self) -> f64 { self.furthest }
    /// The listener moved: where the track was says nothing of its end.
    pub fn moved(&mut self) { self.furthest = 0.0; self.stops = 0; }
    pub fn ours(&self, status: &Status) -> bool { if self.unnamed { status.url.is_none() } else { status.url.as_deref() == Some(self.url.as_str()) } }
    fn length(&self, status: &Status) -> f64 {
        // The longer of the two: one that is short would cut the track.
        self.duration.max(status.total.filter(|_| self.ours(status)).unwrap_or(0.0))
    }

    /// One look a second. `position` is the player's, carried forward by the
    /// clock since it said it, and not held at the end.
    pub fn look(&mut self, status: &Status, position: f64, now: Instant) -> Verdict {
        let length = self.length(status);
        let near = length > 0.0 && self.furthest >= (length - NEAR_END).max(1.0);
        if status.word == Word::Stopped {
            self.foreign = 0;
            if !self.begun { return if now.saturating_duration_since(self.handed) >= BEGIN { Verdict::Silent } else { Verdict::Going }; }
            self.stops += 1;
            return if near { Verdict::Ended } else if self.stops >= STOPS { Verdict::Cut } else { Verdict::Going };
        }
        self.stops = 0;
        if !self.ours(status) {
            if !self.begun {
                // Until the address shows up this is what was there before,
                // or a player that names no address at all.
                if status.word == Word::Playing && status.url.is_none() && now.saturating_duration_since(self.handed) >= UNNAMED { self.unnamed = true; self.begun = true; }
                return Verdict::Going;
            }
            if status.word == Word::Connecting { return Verdict::Going; }
            if near { return Verdict::Ended; }
            self.foreign += 1;
            return if self.foreign >= FOREIGN { Verdict::Taken } else { Verdict::Going };
        }
        self.foreign = 0;
        if status.word != Word::Playing { return Verdict::Going; }
        self.begun = true;
        if near && position <= 3.0 && position + 3.0 < self.furthest { return Verdict::Ended; }
        if length > 0.0 && position >= length + OVERRUN { return Verdict::Ended; }
        self.furthest = self.furthest.max(position);
        Verdict::Going
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const OURS: &str = "http://192.0.2.1/audio/a/1.flac";
    fn at(word: Word, url: Option<&str>, seconds: f64) -> Status { Status { word, url: url.map(Into::into), seconds, ..Default::default() } }
    /// A track of 100 s heard up to `seconds`.
    fn heard(seconds: f64) -> (Track, Instant) {
        let now = Instant::now();
        let mut track = Track::new(OURS, 100.0, now);
        assert_eq!(track.look(&at(Word::Playing, Some(OURS), seconds), seconds, now), Verdict::Going);
        (track, now)
    }

    #[test]
    fn a_stop_near_the_end_ends_the_track_and_a_brief_one_before_does_not() {
        let (mut track, now) = heard(96.0);
        assert_eq!(track.look(&at(Word::Stopped, None, 0.0), 0.0, now), Verdict::Ended);
        let (mut track, now) = heard(40.0);
        for _ in 0..3 { assert_eq!(track.look(&at(Word::Stopped, None, 0.0), 0.0, now), Verdict::Going); }
        assert_eq!(track.look(&at(Word::Playing, Some(OURS), 41.0), 41.0, now), Verdict::Going);
        for _ in 0..3 { assert_eq!(track.look(&at(Word::Stopped, None, 0.0), 0.0, now), Verdict::Going); }
        assert_eq!(track.look(&at(Word::Stopped, None, 0.0), 0.0, now), Verdict::Cut);
    }
    #[test]
    fn a_position_back_at_the_start_is_the_end_only_near_the_end() {
        let (mut track, now) = heard(98.0);
        assert_eq!(track.look(&at(Word::Playing, Some(OURS), 0.0), 0.0, now), Verdict::Ended);
        let (mut track, now) = heard(50.0);
        assert_eq!(track.look(&at(Word::Playing, Some(OURS), 0.0), 0.0, now), Verdict::Going, "the listener went back from the player's own app");
        let (mut track, now) = heard(98.0);
        track.moved();
        assert_eq!(track.look(&at(Word::Playing, Some(OURS), 0.0), 0.0, now), Verdict::Going, "the listener went back from here");
    }
    #[test]
    fn the_player_going_on_with_its_queue_is_the_end_near_it_and_somebody_else_before() {
        let (mut track, now) = heard(97.0);
        assert_eq!(track.look(&at(Word::Playing, None, 1.0), 1.0, now), Verdict::Ended);
        let (mut track, now) = heard(50.0);
        let other = at(Word::Playing, Some("http://192.0.2.9/radio"), 1.0);
        assert_eq!(track.look(&other, 1.0, now), Verdict::Going);
        assert_eq!(track.look(&other, 2.0, now), Verdict::Taken);
    }
    #[test]
    fn what_played_before_is_not_taken_for_the_track_nor_for_somebody_else() {
        let now = Instant::now();
        let mut track = Track::new(OURS, 100.0, now);
        for _ in 0..5 { assert_eq!(track.look(&at(Word::Playing, Some("http://192.0.2.1/audio/a/0.flac"), 99.0), 99.0, now), Verdict::Going); }
        assert_eq!(track.look(&at(Word::Connecting, Some(OURS), 0.0), 0.0, now), Verdict::Going);
        assert!(!track.begun());
        assert_eq!(track.look(&at(Word::Stopped, None, 0.0), 0.0, now + BEGIN), Verdict::Silent);
    }
    #[test]
    fn a_player_that_names_no_address_is_followed_all_the_same() {
        let now = Instant::now();
        let mut track = Track::new(OURS, 100.0, now);
        track.look(&at(Word::Playing, None, 9.0), 9.0, now + UNNAMED);
        assert!(track.begun());
        for second in 10..98 { assert_eq!(track.look(&at(Word::Playing, None, f64::from(second)), f64::from(second), now + UNNAMED), Verdict::Going); }
        assert_eq!(track.look(&at(Word::Stopped, None, 0.0), 0.0, now + UNNAMED), Verdict::Ended);
    }
    #[test]
    fn a_player_that_says_nothing_past_the_end_does_not_hold_the_queue() {
        let (mut track, now) = heard(97.0);
        let still = at(Word::Playing, Some(OURS), 97.0);
        assert_eq!(track.look(&still, 105.0, now), Verdict::Going);
        assert_eq!(track.look(&still, 110.0, now), Verdict::Ended);
    }
    #[test]
    fn a_pause_and_a_connection_end_nothing() {
        let (mut track, now) = heard(98.0);
        for word in [Word::Paused, Word::Connecting] { for _ in 0..30 { assert_eq!(track.look(&at(word, Some(OURS), 98.0), 98.0, now), Verdict::Going); } }
    }
}
