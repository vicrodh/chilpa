//! What renderers built on Linkplay modules (WiiM and others) do that a DLNA
//! renderer should not, and how each is read. They are told apart by a
//! service of their own in the description; no other renderer passes here.
use std::time::{Duration, Instant};

/// The vendor service every one of them describes.
const SERVICE: &str = "schemas-wiimu-com:service:PlayQueue";
pub(super) fn is(service_type: &str) -> bool { service_type.contains(SERVICE) }

/// How long after a track is handed over its position may still be the one
/// of the track before.
const SETTLE: Duration = Duration::from_secs(10);
/// How far ahead of the clock a position may be: two seconds, and the one
/// that whole seconds round away.
const SLACK: f64 = 3.0;
/// A position that runs ahead for this long is not left over: the new file
/// was opened where the old one was.
const MISPLACED: Duration = Duration::from_secs(4);
const NEAR_END: f64 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Look {
    Good,
    /// The position belongs to the track before; this one is about here.
    Stale(f64),
    /// The file was opened in the middle: hand it over again.
    Again,
    /// The renderer went on by itself once the track was over.
    Over,
    /// Something else plays, sent by somebody else.
    Taken,
}
/// One track, from the moment it is handed over.
pub(super) struct Guard { url: String, duration: f64, since: Instant, origin: f64, ahead: Option<(Instant, f64)>, again: bool, seen: bool, furthest: f64, foreign: u8 }
impl Guard {
    pub fn new(url: &str, duration: f64, now: Instant) -> Self { Self { url: url.into(), duration, since: now, origin: 0.0, ahead: None, again: false, seen: false, furthest: 0.0, foreign: 0 } }
    /// The listener went to `seconds`.
    pub fn moved(&mut self, seconds: f64, now: Instant) { self.origin = seconds; self.since = now; self.ahead = None; self.furthest = 0.0; }
    /// `uri` is what the renderer says it plays; it is not always said.
    pub fn look(&mut self, uri: Option<&str>, position: f64, now: Instant) -> Look {
        match uri.filter(|uri| !uri.is_empty()) {
            Some(uri) if uri == self.url => { self.seen = true; self.foreign = 0; }
            Some(_) if self.seen => {
                if self.duration > 0.0 && self.furthest >= (self.duration - NEAR_END).max(1.0) { return Look::Over; }
                self.foreign += 1;
                if self.foreign >= 2 { return Look::Taken; }
                return Look::Stale(self.furthest);
            }
            _ => {}
        }
        let elapsed = now.saturating_duration_since(self.since);
        let expected = self.origin + elapsed.as_secs_f64();
        if elapsed < SETTLE && position > expected + SLACK {
            let (first, from) = *self.ahead.get_or_insert((now, position));
            if !self.again && now.saturating_duration_since(first) >= MISPLACED && position > from + 1.0 {
                (self.again, self.since, self.origin, self.ahead) = (true, now, 0.0, None);
                return Look::Again;
            }
            return Look::Stale(expected);
        }
        self.ahead = None;
        self.furthest = self.furthest.max(position);
        Look::Good
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const OURS: &str = "http://192.0.2.1/audio/a/2.flac";
    fn after(now: Instant, seconds: u64) -> Instant { now + Duration::from_secs(seconds) }

    #[test]
    fn the_position_of_the_track_before_is_not_this_one_s() {
        let now = Instant::now();
        let mut guard = Guard::new(OURS, 200.0, now);
        assert_eq!(guard.look(Some(OURS), 198.0, after(now, 1)), Look::Stale(1.0));
        assert_eq!(guard.look(Some(OURS), 198.0, after(now, 6)), Look::Stale(6.0), "standing still it is left over, however long");
        assert_eq!(guard.look(Some(OURS), 3.0, after(now, 7)), Look::Good);
        assert_eq!(guard.look(Some(OURS), 60.0, after(now, 20)), Look::Good, "later, somebody moved it from the renderer's own app");
    }
    #[test]
    fn a_file_opened_in_the_middle_is_handed_over_again_only_once() {
        let now = Instant::now();
        let mut guard = Guard::new(OURS, 200.0, now);
        for second in 1..5 { assert!(matches!(guard.look(Some(OURS), 90.0 + second as f64, after(now, second)), Look::Stale(_))); }
        assert_eq!(guard.look(Some(OURS), 95.0, after(now, 5)), Look::Again);
        for second in 6..15 { assert!(matches!(guard.look(Some(OURS), 90.0 + second as f64, after(now, second)), Look::Stale(_))); }
        assert_eq!(guard.look(Some(OURS), 105.0, after(now, 15)), Look::Good, "it is followed where it is");
    }
    #[test]
    fn a_position_asked_for_is_not_left_over() {
        let now = Instant::now();
        let mut guard = Guard::new(OURS, 200.0, now);
        guard.moved(120.0, after(now, 2));
        assert_eq!(guard.look(Some(OURS), 121.0, after(now, 3)), Look::Good);
    }
    #[test]
    fn somebody_else_s_track_takes_the_renderer_unless_ours_was_over() {
        let now = Instant::now();
        let mut guard = Guard::new(OURS, 200.0, now);
        assert_eq!(guard.look(Some("http://192.0.2.1/audio/a/1.flac"), 0.0, after(now, 1)), Look::Good, "the address before, until ours shows");
        guard.look(Some(OURS), 50.0, after(now, 50));
        assert!(matches!(guard.look(Some("other:1"), 1.0, after(now, 51)), Look::Stale(_)));
        assert_eq!(guard.look(Some("other:1"), 2.0, after(now, 52)), Look::Taken);
        let mut guard = Guard::new(OURS, 200.0, now);
        guard.look(Some(OURS), 197.0, after(now, 197));
        assert_eq!(guard.look(Some("http://192.0.2.8/next"), 0.0, after(now, 199)), Look::Over);
        for second in 0..5 { assert_eq!(Guard::new(OURS, 200.0, now).look(None, 0.0, after(now, second)), Look::Good, "a renderer that names nothing"); }
    }
}
