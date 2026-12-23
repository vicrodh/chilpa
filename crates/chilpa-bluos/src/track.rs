//! What became of the one track handed over, judged from what the player
//! says of itself. One phase holds all that is known; an answer of the player
//! moves it to another, and so does a command that went through. Time is
//! that of the answers: one answer may be judged many times.
use crate::{wire::decoded, Status, Word};
use std::time::{Duration, Instant};

/// How close to a length a track has to be to be ending.
const NEAR_END: f64 = 5.0;
/// How long an accepted track may take to begin, and one the player says it
/// is opening or filling its buffer for.
const BEGIN: Duration = Duration::from_secs(20);
const CONNECTING: Duration = Duration::from_secs(30);
/// How long the player may stand still near the end before it is the end.
const STILL: Duration = Duration::from_secs(10);
/// How long something else has to play before the player is let go.
const FOREIGN: Duration = Duration::from_millis(1500);
/// How long the player has to be where it was sent.
const ARRIVE: Duration = Duration::from_secs(10);
/// A pair that drops a WAV track does it within these seconds.
const DROPPED: f64 = 10.0;
const PAIRED: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome { Ended, Taken, PairedWav, Silent }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Handed over and not heard yet.
    Opening { since: Instant },
    /// `place` is where it was at `at`; `moved` is when the player last gave
    /// a new position.
    Sounding { place: f64, at: Instant, moved: Instant, connecting: bool },
    /// Sent to `to` and not seen there yet.
    Seeking { from: f64, to: f64, sent: Instant },
    Paused { place: f64 },
    /// The player let go of it far from its end: somebody stopped it there,
    /// or it was paused for long. Nothing begins by itself after this.
    Held { place: f64, since: Instant },
    Over { outcome: Outcome, since: Instant },
}

/// What an answer says, with this track in mind.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Heard { Playing, Paused, Connecting, Quiet, /** The player's own queue. */ Queue, /** Another address. */ Other }

pub struct Track {
    pub phase: Phase,
    /// Where the listener wants it, until the player is sent there.
    pub wish: Option<f64>,
    /// Paused before it began: to be paused as soon as it does.
    pub pause: bool,
    url: String, duration: f64, handed: Instant,
    /// A WAV track on a fixed pair.
    dropped: bool,
    /// What the player had before: an address, or its own queue sounding.
    before: Option<String>, queue_before: bool,
    /// How the player names this track, when not by our address.
    name: Option<Option<String>>,
    /// The length the player gives.
    total: Option<f64>,
    /// Where the player let go of it the last time.
    stopped_at: Option<f64>,
    other: Option<Instant>,
    /// The player gave a position at least once.
    ticking: bool,
}
impl Track {
    /// `before` is what the player said when the track was handed over.
    pub fn new(url: &str, duration: f64, dropped: bool, before: &Status, now: Instant) -> Self {
        Self {
            phase: Phase::Opening { since: now }, wish: None, pause: false, url: url.into(), duration, handed: now, dropped,
            before: before.url.clone(), queue_before: before.word == Word::Playing && before.url.is_none(),
            name: None, total: None, stopped_at: None, other: None, ticking: false,
        }
    }
    /// The same track handed over again after the player let go of it.
    pub fn again(&self, before: &Status, now: Instant) -> Self {
        let place = self.place(now);
        Self {
            wish: self.wish.or(Some(place).filter(|place| *place > 1.0)), stopped_at: self.stopped_at.or(Some(place)), total: self.total,
            ..Self::new(&self.url, self.duration, self.dropped, before, now)
        }
    }
    pub fn since(&self, now: Instant) -> Duration { now.saturating_duration_since(self.handed) }
    /// The lengths known: Chilpa's and the player's, zero when not. Either
    /// may be wrong.
    pub fn lengths(&self) -> [f64; 2] { [self.duration.max(0.0), self.total.unwrap_or(0.0)] }
    /// Where the track is now, by the clock while it sounds.
    pub fn place(&self, now: Instant) -> f64 {
        let (place, since) = match self.phase {
            Phase::Sounding { place, at, connecting: false, .. } => (place, at),
            Phase::Seeking { to, sent, .. } => (to, sent),
            Phase::Sounding { place, .. } | Phase::Paused { place } | Phase::Held { place, .. } => return place,
            Phase::Opening { .. } | Phase::Over { .. } => return 0.0,
        };
        let carried = place + now.saturating_duration_since(since).as_secs_f64();
        // The clock alone does not pass the end; the player may.
        let length = self.lengths().into_iter().fold(0.0, f64::max);
        if length > 0.0 { carried.min(length.max(place)) } else { carried }
    }

    pub fn ours(&self, status: &Status) -> bool {
        if self.name.as_ref() == Some(&status.url) { return true; }
        let Some(url) = &status.url else { return false };
        if *url == self.url { return true; }
        // Written some other way it still holds the path, which nobody guesses.
        let path = self.url.split_once("://").and_then(|(_, rest)| rest.find('/').map(|at| &rest[at..])).unwrap_or_default();
        path.len() > 8 && (url.contains(path) || decoded(url).contains(&decoded(path)))
    }
    fn heard(&self, status: &Status) -> Heard {
        match status.word {
            Word::Connecting => Heard::Connecting,
            Word::Stopped => Heard::Quiet,
            Word::Playing if self.ours(status) => Heard::Playing,
            Word::Paused if self.ours(status) => Heard::Paused,
            Word::Paused => Heard::Quiet,
            Word::Playing if status.url.is_none() => Heard::Queue,
            Word::Playing => Heard::Other,
        }
    }
    fn is_before(&self, status: &Status) -> bool { status.url.is_some() && status.url == self.before }
    /// Somebody else has the player: no command is to reach it. While the
    /// track opens, what was there before is nobody's news.
    pub fn foreign(&self, status: &Status) -> bool {
        let opening = matches!(self.phase, Phase::Opening { .. });
        match self.heard(status) {
            Heard::Queue => !(opening && self.queue_before),
            Heard::Other => !(opening && self.is_before(status)),
            _ => false,
        }
    }
    /// After its end the player went on with this track or its own queue,
    /// because of what it was handed.
    pub fn goes_on(&self, status: &Status) -> bool { matches!(self.heard(status), Heard::Playing | Heard::Queue) }

    /// Whether between `place` and `carried` the track reached the end of
    /// some length, or passed them all.
    fn ending(&self, place: f64, carried: f64) -> bool {
        let reached = |length: f64| carried >= (length - NEAR_END).max(1.0);
        let lengths = self.lengths();
        lengths.iter().any(|l| *l > 0.0 && reached(*l) && place <= l + NEAR_END) || lengths.iter().any(|l| *l > 0.0) && lengths.iter().all(|l| reached(*l))
    }
    fn unmeasured(&self) -> bool { self.lengths().iter().all(|l| *l <= 0.0) }
    fn over(&mut self, outcome: Outcome, now: Instant) { self.phase = Phase::Over { outcome, since: now }; }
    /// The player says where the track is.
    fn sounds(&mut self, seconds: f64, at: Instant) {
        self.ticking |= seconds > 0.0;
        if self.stopped_at.is_some_and(|stopped| seconds > stopped + 2.0) { self.stopped_at = None; }
        self.phase = Phase::Sounding { place: seconds, at, moved: at, connecting: false };
    }
    /// The player fell silent with the track at `carried`.
    fn quiet(&mut self, place: f64, carried: f64, at: Instant, now: Instant) {
        let ending = self.ending(place, carried);
        let again = self.stopped_at.is_some_and(|stopped| (stopped - carried).abs() <= 2.0);
        let dropped = self.dropped && carried < DROPPED;
        if ending || !dropped && (again || self.unmeasured()) { return self.over(Outcome::Ended, now); }
        self.stopped_at = Some(carried);
        self.phase = Phase::Held { place: carried, since: at };
    }
    fn taken(&mut self, at: Instant, now: Instant) {
        let since = *self.other.get_or_insert(at);
        if now.saturating_duration_since(since) >= FOREIGN { self.over(Outcome::Taken, now); }
    }
    /// Something else plays where the track was sounding.
    fn elsewhere(&mut self, heard: Heard, status: &Status, place: f64, carried: f64, at: Instant, now: Instant) {
        if self.ending(place, carried) && (heard == Heard::Queue || self.is_before(status)) { self.over(Outcome::Ended, now) } else { self.taken(at, now) }
    }

    /// `at` is when the player gave this status. Only an answer composed
    /// after the last command belongs here.
    pub fn look(&mut self, status: &Status, at: Instant, now: Instant) {
        if let Phase::Opening { .. } = self.phase { self.recognise(status, at); }
        let heard = self.heard(status);
        if !matches!(heard, Heard::Queue | Heard::Other) { self.other = None; }
        if self.ours(status) { self.total = status.total.or(self.total); }
        let seconds = status.seconds;
        match self.phase {
            Phase::Over { .. } => {}
            Phase::Opening { since } => {
                let waited = now.saturating_duration_since(since);
                match heard {
                    Heard::Playing => self.sounds(seconds, at),
                    Heard::Paused => self.phase = Phase::Paused { place: seconds },
                    Heard::Connecting => if waited >= CONNECTING { self.over(Outcome::Silent, now); },
                    _ if waited < BEGIN => {}
                    // Too short to be seen between two answers.
                    Heard::Quiet if self.duration > 0.0 && self.duration <= NEAR_END => self.over(Outcome::Ended, now),
                    Heard::Quiet => self.over(Outcome::Silent, now),
                    Heard::Queue => self.over(if self.queue_before { Outcome::Silent } else { Outcome::Taken }, now),
                    Heard::Other => self.over(if self.is_before(status) { Outcome::Silent } else { Outcome::Taken }, now),
                }
            }
            Phase::Sounding { place, at: before, moved, connecting } => {
                let gap = at.saturating_duration_since(before).as_secs_f64();
                let carried = if connecting { place } else { place + gap };
                match heard {
                    Heard::Playing if at <= before => {}
                    Heard::Playing => {
                        if !self.ticking && seconds <= 0.0 { self.phase = Phase::Sounding { place: carried, at, moved: at, connecting: false }; return; }
                        let ending = self.ending(place, carried);
                        // Back at the start, or no further than the time
                        // since the last answer takes it.
                        if ending && seconds <= gap + 2.0 && seconds + 3.0 < carried { return self.over(Outcome::Ended, now); }
                        if seconds == place {
                            if ending && at.saturating_duration_since(moved) >= STILL { return self.over(Outcome::Ended, now); }
                            self.phase = Phase::Sounding { place, at, moved, connecting: false };
                        } else { self.sounds(seconds, at); }
                    }
                    Heard::Paused => self.phase = Phase::Paused { place: if self.ticking { seconds } else { carried } },
                    Heard::Connecting => {
                        if !connecting { self.phase = Phase::Sounding { place: carried, at, moved: at, connecting: true }; }
                        else if self.ending(place, place) { if now.saturating_duration_since(moved) >= STILL { self.over(Outcome::Ended, now); } }
                        else if now.saturating_duration_since(moved) >= CONNECTING { self.over(Outcome::Silent, now); }
                    }
                    Heard::Quiet => self.quiet(place, carried, at, now),
                    Heard::Queue | Heard::Other => self.elsewhere(heard, status, place, carried, at, now),
                }
            }
            Phase::Seeking { from, to, sent } => {
                let gone = at.saturating_duration_since(sent).as_secs_f64();
                match heard {
                    Heard::Playing if (seconds - to - gone).abs() <= 4.0 || at.saturating_duration_since(sent) >= ARRIVE => self.sounds(seconds, at),
                    Heard::Playing if (seconds - from - gone).abs() <= 4.0 => {}
                    Heard::Playing => if self.ending(to, to + gone) && seconds <= gone + 2.0 { self.over(Outcome::Ended, now); },
                    Heard::Paused => self.phase = Phase::Paused { place: seconds },
                    Heard::Connecting => if now.saturating_duration_since(sent) >= CONNECTING { self.over(Outcome::Silent, now); },
                    Heard::Quiet => self.quiet(to, to, at, now),
                    Heard::Queue | Heard::Other => self.elsewhere(heard, status, to, to + gone, at, now),
                }
            }
            Phase::Paused { place } => match heard {
                Heard::Playing => self.sounds(if self.ticking { seconds } else { place }, at),
                Heard::Paused => if self.ticking { self.phase = Phase::Paused { place: seconds }; },
                Heard::Connecting => {}
                Heard::Quiet => { self.stopped_at = None; self.phase = Phase::Held { place, since: at }; }
                Heard::Queue | Heard::Other => self.taken(at, now),
            },
            Phase::Held { place, since } => match heard {
                Heard::Playing => self.sounds(seconds, at),
                Heard::Paused => self.phase = Phase::Paused { place: seconds },
                Heard::Quiet if self.dropped && self.stopped_at.is_some() && place < DROPPED && now.saturating_duration_since(since) >= PAIRED => self.over(Outcome::PairedWav, now),
                Heard::Connecting | Heard::Quiet => {}
                Heard::Queue | Heard::Other => self.taken(at, now),
            },
        }
    }
    /// The document calls the address a player gives opaque. One that is not
    /// ours is taken for this track only when it began after the handover
    /// and is as long.
    fn recognise(&mut self, status: &Status, at: Instant) {
        if status.word != Word::Playing || self.ours(status) || self.is_before(status) || self.duration <= 0.0 { return; }
        let began = status.seconds <= at.saturating_duration_since(self.handed).as_secs_f64() + 2.0;
        if began && status.total.is_some_and(|total| (total - self.duration).abs() <= NEAR_END) { self.name = Some(status.url.clone()); }
    }
}

#[cfg(test)]
#[path = "track_tests.rs"]
mod tests;
