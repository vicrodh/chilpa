//! What became of the one track handed over, judged from what the player
//! says of itself. A track ends in one of three ways: the player stops; its
//! position goes back to the start while it still says it plays; or it goes
//! on with its own queue and never says stop. Everything is judged by the
//! time of the player's answers: one answer may be looked at many times.
use crate::{wire::decoded, Status, Word};
use std::time::{Duration, Instant};

/// How close to the end a track has to have been for any of the three to be
/// its end.
const NEAR_END: f64 = 5.0;
/// How long a stop far from the end has to last to be one.
const STOPPED: Duration = Duration::from_secs(4);
/// How long something else has to play before the player is let go.
const FOREIGN: Duration = Duration::from_millis(1500);
/// How long an accepted track may take to begin, and one the player says it
/// is still opening.
const BEGIN: Duration = Duration::from_secs(20);
const OPENING: Duration = Duration::from_secs(30);
/// After this long a player that plays without naming the address plays it.
const UNNAMED: Duration = Duration::from_secs(8);
/// How long the player may give one same position near the end.
const STILL: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Going, Ended,
    /// Stopped for good, by a player that never said how far it was.
    Cut,
    /// Stopped from the player or another app, far from the end: the
    /// listener's doing, so nothing else is to begin by itself.
    Held,
    Taken, Silent,
}

pub struct Track {
    url: String, duration: f64, handed: Instant,
    /// What the player streamed before this track.
    before: Option<String>,
    /// The address the player gives for this track, when it is not ours: the
    /// document calls it opaque.
    echoed: Option<String>,
    furthest: f64,
    /// Where it was last sent, until the player is there.
    aimed: f64,
    begun: bool, unnamed: bool, resting: bool,
    stopped: Option<Instant>, foreign: Option<Instant>,
    /// The last position the player gave that was new, and when.
    said: (f64, Instant),
}
impl Track {
    pub fn new(url: &str, duration: f64, before: Option<String>, now: Instant) -> Self {
        Self { url: url.into(), duration, handed: now, before, echoed: None, furthest: 0.0, aimed: 0.0, begun: false, unnamed: false, resting: false, stopped: None, foreign: None, said: (0.0, now) }
    }
    pub fn begun(&self) -> bool { self.begun }
    /// Paused, from here or from anywhere else.
    pub fn resting(&self) -> bool { self.resting }
    pub fn rest(&mut self) { self.resting = true; }
    /// The furthest the track was heard since it began or was last moved.
    pub fn furthest(&self) -> f64 { self.furthest }
    /// The listener moved: where the track was says nothing of its end.
    pub fn moved(&mut self, to: f64) { self.furthest = 0.0; self.aimed = to; self.stopped = None; }
    /// The player is where it was sent (`at`), or never got there.
    pub fn arrived(&mut self, at: Option<f64>) { self.aimed = 0.0; if let Some(at) = at { self.furthest = at; } }
    pub fn ours(&self, status: &Status) -> bool {
        let Some(url) = &status.url else { return self.unnamed };
        if *url == self.url || self.echoed.as_ref() == Some(url) { return true; }
        // Written some other way it still holds the path, which nobody guesses.
        let path = self.url.split_once("://").and_then(|(_, rest)| rest.find('/').map(|at| &rest[at..])).unwrap_or_default();
        path.len() > 8 && (url.contains(path) || decoded(url).contains(&decoded(path)))
    }
    /// Something else plays, and not because this track is still to begin.
    pub fn foreign(&self, status: &Status, now: Instant) -> bool {
        status.word == Word::Playing && !self.ours(status) && (self.begun || now.saturating_duration_since(self.handed) >= BEGIN)
    }
    fn near(&self, position: f64) -> bool { self.duration > 0.0 && position >= (self.duration - NEAR_END).max(1.0) }

    fn begin(&mut self, status: &Status, at: Instant) {
        // An answer from before the handover is about something else.
        if at < self.handed { return; }
        let sounds = matches!(status.word, Word::Playing | Word::Paused);
        if status.word == Word::Playing && !self.ours(status) {
            match &status.url {
                None => self.unnamed = at.saturating_duration_since(self.handed) >= UNNAMED,
                Some(url) if self.before.as_ref() != Some(url) && self.duration > 0.0 && status.total.is_some_and(|total| (total - self.duration).abs() <= 2.0) => self.echoed = Some(url.clone()),
                Some(_) => {}
            }
        }
        if sounds && self.ours(status) { self.begun = true; self.said = (status.seconds, at); }
    }

    /// `at` is when the player gave this status; `position` is its position,
    /// carried forward by the clock since then.
    pub fn look(&mut self, status: &Status, at: Instant, position: f64, now: Instant) -> Verdict {
        if !self.begun { self.begin(status, at); }
        let ours = self.ours(status);
        if !self.begun {
            let limit = if ours && status.word == Word::Connecting { OPENING } else { BEGIN };
            if now.saturating_duration_since(self.handed) < limit { return Verdict::Going; }
            return if status.word == Word::Playing && status.url != self.before { Verdict::Taken } else { Verdict::Silent };
        }
        let over = self.near(self.furthest.max(self.aimed)) && !self.resting;
        if status.word == Word::Stopped {
            self.foreign = None;
            let since = *self.stopped.get_or_insert(at);
            if over { return Verdict::Ended; }
            if self.resting { return Verdict::Held; }
            if now.saturating_duration_since(since) < STOPPED { return Verdict::Going; }
            // A length or a position nobody gave says nothing; a length off
            // by a little is still the end.
            return if self.duration <= 0.0 || self.said.0 <= 0.0 { Verdict::Cut } else if self.furthest >= self.duration * 0.9 { Verdict::Ended } else { Verdict::Held };
        }
        self.stopped = None;
        if !ours {
            if status.word == Word::Connecting { return Verdict::Going; }
            if over { return Verdict::Ended; }
            let since = *self.foreign.get_or_insert(at);
            return if now.saturating_duration_since(since) >= FOREIGN { Verdict::Taken } else { Verdict::Going };
        }
        self.foreign = None;
        // The longer of the two: one that is short would cut the track.
        self.duration = self.duration.max(status.total.unwrap_or(0.0));
        if status.word == Word::Paused { self.resting = true; }
        if status.word != Word::Playing { return Verdict::Going; }
        self.resting = false;
        if status.seconds != self.said.0 { self.said = (status.seconds, at); }
        if self.near(self.furthest) {
            if position <= 3.0 && position + 3.0 < self.furthest { return Verdict::Ended; }
            if at.saturating_duration_since(self.said.1) >= STILL { return Verdict::Ended; }
        }
        // Moved back from the player's own app, it is no longer near the end.
        self.furthest = if position + 10.0 < self.furthest { position } else { self.furthest.max(position) };
        Verdict::Going
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const OURS: &str = "http://192.0.2.1/audio/a/1.flac";
    const OTHER: &str = "http://192.0.2.9/radio";
    fn at(word: Word, url: Option<&str>, seconds: f64) -> Status { Status { word, url: url.map(Into::into), seconds, ..Default::default() } }
    fn after(now: Instant, seconds: f64) -> Instant { now + Duration::from_secs_f64(seconds) }
    /// An answer looked at the moment it came.
    fn fresh(track: &mut Track, status: &Status, now: Instant) -> Verdict { track.look(status, now, status.seconds, now) }
    /// A track of 100 s heard up to `seconds`.
    fn heard(seconds: f64) -> (Track, Instant) {
        let now = Instant::now();
        let mut track = Track::new(OURS, 100.0, None, now);
        assert_eq!(fresh(&mut track, &at(Word::Playing, Some(OURS), seconds), now), Verdict::Going);
        (track, now)
    }

    #[test]
    fn a_stop_near_the_end_ends_the_track_and_one_before_holds_it() {
        let stop = at(Word::Stopped, None, 0.0);
        let (mut track, now) = heard(96.0);
        assert_eq!(fresh(&mut track, &stop, now), Verdict::Ended);
        let (mut track, now) = heard(40.0);
        for _ in 0..50 { assert_eq!(track.look(&stop, now, 0.0, after(now, 3.9)), Verdict::Going, "one answer, however often it is looked at"); }
        assert_eq!(fresh(&mut track, &at(Word::Playing, Some(OURS), 41.0), after(now, 3.9)), Verdict::Going);
        assert_eq!(fresh(&mut track, &stop, after(now, 5.0)), Verdict::Going, "a brief stop does not add to the next one");
        assert_eq!(track.look(&stop, after(now, 5.0), 0.0, after(now, 9.0)), Verdict::Held);
    }
    #[test]
    fn a_stop_ends_a_track_nobody_can_place() {
        let now = Instant::now();
        for (duration, seconds) in [(0.0, 40.0), (100.0, 0.0)] {
            let mut track = Track::new(OURS, duration, None, now);
            fresh(&mut track, &at(Word::Playing, Some(OURS), seconds), now);
            fresh(&mut track, &at(Word::Stopped, None, 0.0), now);
            assert_eq!(fresh(&mut track, &at(Word::Stopped, None, 0.0), after(now, 4.0)), Verdict::Cut);
        }
        let (mut track, now) = heard(92.0);
        fresh(&mut track, &at(Word::Stopped, None, 0.0), now);
        assert_eq!(fresh(&mut track, &at(Word::Stopped, None, 0.0), after(now, 4.0)), Verdict::Ended, "the file is a little shorter than its tag");
    }
    #[test]
    fn a_paused_track_never_ends_whatever_the_player_does_next() {
        for (next, verdict) in [(at(Word::Stopped, None, 0.0), Verdict::Held), (at(Word::Playing, Some(OTHER), 1.0), Verdict::Taken)] {
            let (mut track, now) = heard(97.0);
            assert_eq!(fresh(&mut track, &at(Word::Paused, Some(OURS), 97.0), now), Verdict::Going);
            fresh(&mut track, &next, after(now, 3600.0));
            assert_eq!(fresh(&mut track, &next, after(now, 3602.0)), verdict);
        }
    }
    #[test]
    fn a_position_back_at_the_start_is_the_end_only_near_the_end() {
        let start = at(Word::Playing, Some(OURS), 0.0);
        let (mut track, now) = heard(98.0);
        assert_eq!(fresh(&mut track, &start, now), Verdict::Ended);
        let (mut track, now) = heard(50.0);
        assert_eq!(fresh(&mut track, &start, now), Verdict::Going, "the listener went back from the player's own app");
        let (mut track, now) = heard(98.0);
        track.moved(0.0);
        assert_eq!(fresh(&mut track, &start, now), Verdict::Going, "the listener went back from here");
    }
    #[test]
    fn a_track_moved_close_to_its_end_may_be_over_before_the_player_says_where_it_is() {
        for next in [at(Word::Stopped, None, 0.0), at(Word::Playing, None, 1.0)] {
            let (mut track, now) = heard(10.0);
            track.moved(98.0);
            assert_eq!(fresh(&mut track, &at(Word::Playing, Some(OURS), 2.0), now), Verdict::Going, "not there yet");
            assert_eq!(fresh(&mut track, &next, now), Verdict::Ended);
        }
        let (mut track, now) = heard(97.0);
        fresh(&mut track, &at(Word::Playing, Some(OURS), 20.0), now);
        assert_eq!(fresh(&mut track, &at(Word::Stopped, None, 0.0), now), Verdict::Going, "moved back from the player's own app");
    }
    #[test]
    fn the_player_going_on_with_its_queue_is_the_end_near_it_and_somebody_else_before() {
        let (mut track, now) = heard(97.0);
        assert_eq!(fresh(&mut track, &at(Word::Playing, None, 1.0), now), Verdict::Ended);
        let (mut track, now) = heard(50.0);
        let other = at(Word::Playing, Some(OTHER), 1.0);
        for _ in 0..50 { assert_eq!(track.look(&other, now, 1.0, after(now, 1.4)), Verdict::Going); }
        assert_eq!(track.look(&other, now, 1.0, after(now, 1.5)), Verdict::Taken);
    }
    #[test]
    fn a_track_that_never_begins_is_said_whatever_the_player_shows_meanwhile() {
        let before = "http://192.0.2.1/audio/a/0.flac";
        for (status, limit, verdict) in [
            (at(Word::Stopped, None, 0.0), 20.0, Verdict::Silent),
            (at(Word::Playing, Some(before), 99.0), 20.0, Verdict::Silent),
            (at(Word::Playing, Some(OTHER), 9.0), 20.0, Verdict::Taken),
            (at(Word::Paused, Some(OTHER), 9.0), 20.0, Verdict::Silent),
            (at(Word::Connecting, Some(OURS), 0.0), 30.0, Verdict::Silent),
        ] {
            let now = Instant::now();
            let mut track = Track::new(OURS, 100.0, Some(before.into()), now);
            assert_eq!(fresh(&mut track, &status, after(now, limit - 0.1)), Verdict::Going, "{status:?}");
            assert_eq!(fresh(&mut track, &status, after(now, limit)), verdict, "{status:?}");
            assert_eq!(fresh(&mut track, &at(Word::Playing, Some(OURS), 1.0), after(now, limit + 1.0)), Verdict::Going, "late is not never");
            assert!(track.begun());
        }
    }
    #[test]
    fn an_answer_from_before_the_handover_begins_nothing() {
        let now = Instant::now();
        let mut track = Track::new(OURS, 100.0, None, after(now, 5.0));
        track.look(&at(Word::Playing, Some(OURS), 98.0), now, 98.0, after(now, 5.0));
        assert!(!track.begun(), "the same address, handed over again");
    }
    #[test]
    fn the_address_is_known_however_the_player_writes_it() {
        let now = Instant::now();
        for given in ["https%3A%2F%2F192.0.2.1%2Faudio%2Fa%2F1.flac", "proxy:/audio/a/1.flac#x", "opaque-0815"] {
            let mut track = Track::new(OURS, 100.0, Some(OTHER.into()), now);
            fresh(&mut track, &Status { total: Some(101.0), ..at(Word::Playing, Some(given), 1.0) }, now);
            assert!(track.begun(), "{given}");
        }
        let mut track = Track::new(OURS, 100.0, Some(OTHER.into()), now);
        for (url, total) in [(OTHER, Some(100.0)), ("opaque-0815", None), ("http://192.0.2.1/audio/a/11.flac", Some(300.0))] {
            fresh(&mut track, &Status { total, ..at(Word::Playing, Some(url), 1.0) }, now);
            assert!(!track.begun(), "{url}");
        }
    }
    #[test]
    fn a_player_that_names_no_address_is_followed_all_the_same() {
        let now = Instant::now();
        let mut track = Track::new(OURS, 100.0, None, now);
        for second in 1..98 { assert_eq!(fresh(&mut track, &at(Word::Playing, None, f64::from(second)), after(now, f64::from(second))), Verdict::Going); }
        assert!(track.begun());
        assert_eq!(fresh(&mut track, &at(Word::Stopped, None, 0.0), after(now, 99.0)), Verdict::Ended);
    }
    #[test]
    fn a_position_that_stands_still_at_the_end_does_not_hold_the_queue_and_a_longer_file_is_not_cut() {
        let (mut track, now) = heard(97.0);
        let still = at(Word::Playing, Some(OURS), 97.0);
        assert_eq!(fresh(&mut track, &still, after(now, 9.0)), Verdict::Going);
        assert_eq!(track.look(&still, after(now, 9.0), 97.0, after(now, 30.0)), Verdict::Going, "no new answer says nothing");
        assert_eq!(fresh(&mut track, &still, after(now, 10.0)), Verdict::Ended);
        let (mut track, now) = heard(97.0);
        for second in 98..200 { assert_eq!(fresh(&mut track, &at(Word::Playing, Some(OURS), f64::from(second)), after(now, f64::from(second - 97))), Verdict::Going); }
    }
    #[test]
    fn a_pause_and_a_connection_end_nothing() {
        let (mut track, now) = heard(98.0);
        for word in [Word::Paused, Word::Connecting] { for second in 0..60 { assert_eq!(fresh(&mut track, &at(word, Some(OURS), 98.0), after(now, f64::from(second))), Verdict::Going); } }
    }
}
