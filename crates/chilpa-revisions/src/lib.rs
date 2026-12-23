//! When the window is told that what the sources hold changed.
//!
//! The window polls two numbers. `content` makes every screen, the sidebar
//! and the library read again; `art` only the rows and covers on screen.
//! A playlist with songs nobody has read yet asks for them one by one, and
//! telling `content` for each answer kept the window busy until the last.
//! So answers that come one after another move `art`, once a second at
//! most, and `content` once when they are all in.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The least time between two `art` changes while answers keep coming.
const ART_EVERY: Duration = Duration::from_secs(1);
/// The longest `content` waits for the last answer, which may never come.
const CONTENT_WITHIN: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Revision {
    value: i32,
    told: Option<Instant>,
    due: Option<Instant>,
}

impl Revision {
    fn tell(&mut self, now: Instant) {
        self.value = self.value.wrapping_add(1);
        self.told = Some(now);
        self.due = None;
    }

    /// Now when the last one is `every` old, and otherwise once it is.
    fn tell_spaced(&mut self, now: Instant, every: Duration) {
        match self.told.map(|told| told + every).filter(|due| *due > now) {
            Some(due) => self.due = Some(due),
            None => self.tell(now),
        }
    }

    fn read(&mut self, now: Instant) -> i32 {
        if self.due.is_some_and(|due| due <= now) { self.tell(now); }
        self.value
    }
}

#[derive(Default)]
pub struct Revisions(Mutex<(Revision, Revision)>);

impl Revisions {
    fn lock(&self) -> MutexGuard<'_, (Revision, Revision)> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A listing, a record or a name changed: said at once.
    pub fn content(&self) { self.lock().0.tell(Instant::now()); }

    /// The listener chose covers: said at once.
    pub fn art(&self) { self.lock().1.tell(Instant::now()); }

    /// A cover arrived, likely one of many.
    pub fn cover(&self) { self.lock().1.tell_spaced(Instant::now(), ART_EVERY); }

    /// One song was answered; `more` says others are still being asked for.
    pub fn song(&self, more: bool) { self.song_at(more, Instant::now()); }

    fn song_at(&self, more: bool, now: Instant) {
        let (content, art) = &mut *self.lock();
        if !more { return content.tell(now); }
        art.tell_spaced(now, ART_EVERY);
        content.due.get_or_insert(now + CONTENT_WITHIN);
    }

    /// `content` and `art`. The window's poll is what lets a held one out.
    pub fn read(&self) -> (i32, i32) { self.read_at(Instant::now()) }

    fn read_at(&self, now: Instant) -> (i32, i32) {
        let (content, art) = &mut *self.lock();
        (content.read(now), art.read(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_answered_one_by_one_read_the_library_again_once() {
        let (revisions, start) = (Revisions::default(), Instant::now());
        // 28 songs, 280 ms apart, polled after each: under 8 seconds.
        for n in 0..28 {
            let now = start + Duration::from_millis(280 * n);
            revisions.song_at(true, now);
            assert_eq!(revisions.read_at(now).0, 0, "song {n}");
        }
        let now = start + Duration::from_millis(280 * 28);
        assert!((5..=9).contains(&revisions.read_at(now).1), "the rows fill in meanwhile");
        revisions.song_at(false, now);
        assert_eq!(revisions.read_at(now).0, 1);
        assert_eq!(revisions.read_at(now + CONTENT_WITHIN * 2).0, 1, "nothing is left over");
    }

    #[test]
    fn a_song_asked_for_alone_is_said_at_once() {
        let revisions = Revisions::default();
        revisions.song(false);
        assert_eq!(revisions.read(), (1, 0));
    }

    #[test]
    fn a_last_answer_that_never_comes_does_not_hold_the_rest() {
        let (revisions, start) = (Revisions::default(), Instant::now());
        revisions.song_at(true, start);
        revisions.song_at(true, start + CONTENT_WITHIN / 2);
        assert_eq!(revisions.read_at(start + CONTENT_WITHIN - Duration::from_millis(1)).0, 0);
        assert_eq!(revisions.read_at(start + CONTENT_WITHIN).0, 1);
    }

    #[test]
    fn a_change_said_at_once_carries_the_held_one() {
        let (revisions, start) = (Revisions::default(), Instant::now());
        revisions.song_at(true, start);
        revisions.content();
        assert_eq!(revisions.read_at(start + CONTENT_WITHIN * 2).0, 1);
    }

    #[test]
    fn the_last_of_many_covers_is_never_lost() {
        let revisions = Revisions::default();
        for _ in 0..50 { revisions.cover(); }
        assert!(revisions.read().1 < 50);
        let later = Instant::now() + ART_EVERY;
        let told = revisions.read_at(later).1;
        assert_eq!(told, 2);
        assert_eq!(revisions.read_at(later + ART_EVERY).1, told);
    }
}
