//! A long queue's shuffle, weighed off the window thread. Play starts at
//! once on a plain shuffle; the order that keeps a work's movements
//! together, or chains close tracks, is read on a thread of its own with
//! its own connection, and put on what is not yet played when it is back.
//! It is dropped when the queue's rows changed, shuffle went off, a mix
//! replaced it, a newer shuffle was asked for, or the plain order was
//! changed meanwhile.
//!
//! It goes on only where the window knows which track plays. The player
//! picks the next track by itself and the window hears of it when it
//! opens, so the order waits, kept, while a Next or a Play is still
//! waiting for audio or the player passed over a track and opens another.
//! A track ending on its own is not heard of at all until the next one
//! opens: the next one of the plain order stays where it is, the one the
//! player chose to open ahead.
//!
//! One at a time: asking for another drops this one, and its thread stops
//! at its next step. The thread ends once the order is sent.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

use super::{behind, facts_of, order};
use crate::Chilpa;

/// A shuffle being weighed.
pub(crate) struct Pending {
    /// `rows_epoch` when it was asked for.
    epoch: u64,
    /// Which rows of the queue it orders.
    rows: Vec<bool>,
    /// The order those rows walk meanwhile, the one that opens first.
    plain: Vec<usize>,
    stop: Arc<AtomicBool>,
    /// The order, or why the thread has none.
    done: mpsc::Receiver<Result<Vec<usize>, String>>,
    /// The order once back, kept while it waits to go on.
    weighed: Option<Vec<usize>>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// `walk` with the rows of `pending` it has not reached yet in `weighed`'s
/// order. What stands behind the playing track and the one after it, or
/// behind the row that opened the shuffle, stays, and so does every row the
/// shuffle does not order. `None` when the walk no longer holds the plain
/// order there, or when nothing would change.
fn reordered(walk: &[usize], current: Option<usize>, pending: &Pending, weighed: &[usize]) -> Option<Vec<usize>> {
    let opener = *pending.plain.first()?;
    let opened = walk.iter().position(|&row| row == opener).map_or(0, |at| at + 1);
    // The player chose the one after the playing track as that track
    // started, opened it ahead for gapless, and may be playing it already.
    let ahead_of_it = usize::from(current.is_some_and(|current| walk.contains(&current)));
    let cut = (behind(walk, current) + ahead_of_it).max(opened).min(walk.len());
    let mut ahead = vec![false; walk.len()];
    for &row in &walk[cut..] {
        if pending.rows.get(row).copied().unwrap_or(false) {
            ahead[row] = true;
        }
    }
    let is_ahead = |row: &usize| ahead.get(*row).copied().unwrap_or(false);
    let now: Vec<usize> = walk[cut..].iter().copied().filter(is_ahead).collect();
    if pending.plain.iter().copied().filter(is_ahead).ne(now.iter().copied()) {
        return None;
    }
    let mut weighed = weighed.iter().copied().filter(is_ahead);
    let mut out = walk.to_vec();
    for slot in &mut out[cut..] {
        if is_ahead(slot) {
            *slot = weighed.next()?;
        }
    }
    (out != walk).then_some(out)
}

impl Chilpa {
    /// Weighs `tracks` of the queue on a thread of its own, `plain` (their
    /// positions in `tracks`) walked until it is back. False when the
    /// library has no file a second connection can open, or the thread did
    /// not start: the caller weighs them itself.
    pub(super) fn weigh_later(&mut self, tracks: &[usize], plain: &[usize], works: bool, smooth: bool, seed: u64) -> bool {
        let Some(&opener) = plain.first() else { return false };
        let Some(file) = self.library().and_then(|lib| lib.connection().path().filter(|path| !path.is_empty()).map(std::path::PathBuf::from)) else {
            return false;
        };
        let paths: Vec<String> = tracks.iter().map(|&row| self.queue[row].clone()).collect();
        let rows_of = tracks.to_vec();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let (send, done) = mpsc::sync_channel(1);
        let started = std::thread::Builder::new().name("chilpa-shuffle".into()).spawn(move || {
            let lib = match chilpa_library::Library::open_read_only(&file) {
                Ok(lib) => lib,
                Err(error) => {
                    let _ = send.send(Err(format!("the library did not open: {error}")));
                    return;
                }
            };
            if stopped.load(Ordering::Relaxed) { return; }
            let facts = facts_of(&lib, &paths, smooth);
            drop(lib);
            if stopped.load(Ordering::Relaxed) { return; }
            let weighed = order(&facts, Some(opener), works, smooth, seed);
            let _ = send.send(Ok(weighed.into_iter().map(|at| rows_of[at]).collect()));
        });
        if started.is_err() {
            return false;
        }
        let mut rows = vec![false; self.queue.len()];
        for &row in tracks {
            rows[row] = true;
        }
        let plain = plain.iter().map(|&at| tracks[at]).collect();
        self.shuffle_later = Some(Pending { epoch: self.rows_epoch, rows, plain, stop, done, weighed: None });
        true
    }

    /// Puts a shuffle weighed off the window thread on the queue, once it
    /// is back.
    pub(crate) fn advance_shuffle(&mut self) {
        self.finish_shuffle(None);
    }

    /// Waits up to `wait` for the order, or not at all, and puts it on the
    /// queue once the window knows which track plays. Answers the line
    /// logged when the thread came back without an order.
    pub(crate) fn finish_shuffle(&mut self, wait: Option<std::time::Duration>) -> Option<String> {
        let pending = self.shuffle_later.as_mut()?;
        if pending.weighed.is_none() {
            let back = match wait {
                None => pending.done.try_recv().map_err(|e| matches!(e, mpsc::TryRecvError::Disconnected)),
                Some(wait) => pending.done.recv_timeout(wait).map_err(|e| matches!(e, mpsc::RecvTimeoutError::Disconnected)),
            };
            let why = match back {
                Ok(Ok(weighed)) => {
                    pending.weighed = Some(weighed);
                    None
                }
                Ok(Err(why)) => Some(why),
                // Not back yet.
                Err(false) => return None,
                Err(true) => Some("the thread that weighs it stopped without an order".to_string()),
            };
            if let Some(why) = why {
                self.shuffle_later = None;
                let line = format!("shuffle: the queue stays in its plain order: {why}");
                eprintln!("{line}");
                return Some(line);
            }
        }
        if self.shuffle_later.as_ref().is_some_and(|pending| pending.epoch != self.rows_epoch) || !self.shuffle || self.mix {
            self.shuffle_later = None;
            return None;
        }
        // The player opens a track the window has not heard of: a Next or a
        // Play waiting for audio, or the one after a track it passed over.
        // Kept for the next tick.
        if self.plays.waiting() || self.plays.passing() {
            return None;
        }
        let pending = self.shuffle_later.take()?;
        let weighed = pending.weighed.as_deref()?;
        let walk = self.full_queue_order();
        let current = (!self.queue_ran_out()).then_some(self.now.index);
        let order = reordered(&walk, current, &pending, weighed)?;
        let len = self.queue.len();
        self.casting.order = order.clone();
        if let Some(b) = self.listen.buffers.iter_mut().find(|b| b.id == self.listen.active) {
            b.order = order.clone();
        }
        self.set_walk_order(order, len);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::shuffle::WEIGHED_HERE_AT_MOST;

    fn pending(rows: &[usize], len: usize, plain: &[usize]) -> Pending {
        let mut mask = vec![false; len];
        for &row in rows {
            mask[row] = true;
        }
        let (_, done) = mpsc::sync_channel(1);
        Pending { epoch: 0, rows: mask, plain: plain.to_vec(), stop: Arc::new(AtomicBool::new(false)), done, weighed: None }
    }

    #[test]
    fn only_what_is_ahead_of_the_playing_track_takes_the_weighed_order() {
        let job = pending(&[0, 1, 2, 3, 4, 5], 6, &[2, 5, 0, 4, 1, 3]);
        let weighed = [2, 3, 4, 5, 0, 1];
        // The opener plays: the one after it stays, opened ahead, and the
        // rest follows the weighed order.
        assert_eq!(reordered(&[2, 5, 0, 4, 1, 3], Some(2), &job, &weighed), Some(vec![2, 5, 3, 4, 0, 1]));
        // Two played already: they stay, and so do the one playing and the
        // one after it.
        assert_eq!(reordered(&[2, 5, 0, 4, 1, 3], Some(0), &job, &weighed), Some(vec![2, 5, 0, 4, 3, 1]));
        // Nothing plays: what stands up to the opener stays.
        assert_eq!(reordered(&[2, 5, 0, 4, 1, 3], None, &job, &weighed), Some(vec![2, 3, 4, 5, 0, 1]));
    }

    #[test]
    fn rows_the_shuffle_does_not_order_keep_their_place() {
        // Row 6 was queued to play next after the shuffle was asked for.
        let job = pending(&[0, 1, 2, 3, 4, 5], 7, &[2, 5, 0, 4, 1, 3]);
        let got = reordered(&[2, 6, 5, 0, 4, 1, 3], Some(2), &job, &[2, 3, 4, 5, 0, 1]);
        assert_eq!(got, Some(vec![2, 6, 3, 4, 5, 0, 1]));
    }

    /// A facade on a library file of `n` tracks, works of four movements
    /// in a row, shuffle on: more than the window thread weighs.
    fn long_queue(n: usize) -> (tempfile::TempDir, Chilpa, Vec<String>) {
        let dir = tempfile::tempdir().unwrap();
        let lib = chilpa_library::Library::open(&dir.path().join("library.db")).unwrap();
        let paths: Vec<String> = (0..n).map(|row| format!("/music/{row:05}.flac")).collect();
        let source = lib.source_id("local", "default").unwrap();
        lib.connection().execute_batch("BEGIN").unwrap();
        for (row, path) in paths.iter().enumerate() {
            lib.connection().execute(
                "INSERT INTO tracks (id, source_id, external_id, title, artist, work, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)",
                rusqlite::params![row as i64 + 1, source, path, format!("Movement {}", row % 4 + 1), format!("Artist {}", row % 30), format!("Work {}", row / 4)],
            ).unwrap();
            lib.set_track_composers(row as i64 + 1, &["Composer".into()]).unwrap();
        }
        lib.settle_composers().unwrap();
        lib.connection().execute_batch("COMMIT").unwrap();
        let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
        api.library = Some(lib);
        api.shuffle = true;
        (dir, api, paths)
    }

    /// Whether each work's movements follow one another, in order.
    fn works_together(order: &[usize]) -> bool {
        order.chunks(4).all(|work| work.windows(2).all(|pair| pair[1] == pair[0] + 1) && work[0] % 4 == 0)
    }

    /// Whether what follows the first two of `walk` keeps each work that
    /// neither of them belongs to whole and in order.
    fn works_together_after_two(walk: &[usize]) -> bool {
        let touched = [walk[0] / 4, walk[1] / 4];
        let rest: Vec<usize> = walk[2..].iter().copied().filter(|row| !touched.contains(&(row / 4))).collect();
        works_together(&rest)
    }

    #[test]
    fn a_long_shuffle_plays_at_once_and_takes_its_weighed_order_when_still_asked_for() {
        if !own_profile("a_long_shuffle_plays_at_once_and_takes_its_weighed_order_when_still_asked_for") { return; }
        let n = WEIGHED_HERE_AT_MOST + 200;
        let (_dir, mut api, paths) = long_queue(n);
        api.remember_preference(crate::queue::shuffle::WORKS, "true");

        api.replace_queue_from(paths.clone(), Some(0));
        api.wait_at(0);
        let plain = api.full_queue_order();
        assert_eq!(plain[0], 0, "Play starts at the track asked for");
        assert!(api.shuffle_later.is_some(), "weighed off the window thread");
        assert!(!works_together(&plain));
        api.finish_shuffle(Some(std::time::Duration::from_secs(30)));
        assert!(api.shuffle_later.is_none());
        let weighed = api.full_queue_order();
        assert_eq!(weighed[..2], plain[..2], "the opener, then the track opened ahead of it");
        assert!(works_together_after_two(&weighed), "a work's movements together, in order: {:?}", &weighed[..12]);

        // The rows changed under it: the order is left as it was.
        api.replace_queue_from(paths.clone(), Some(0));
        api.wait_at(0);
        let plain = api.full_queue_order();
        api.rows_epoch += 1;
        api.finish_shuffle(Some(std::time::Duration::from_secs(30)));
        assert!(api.shuffle_later.is_none(), "dropped");
        assert_eq!(api.full_queue_order(), plain);

        // Shuffle went off before it was back.
        api.replace_queue_from(paths, Some(0));
        api.wait_at(0);
        let plain = api.full_queue_order();
        api.shuffle = false;
        api.finish_shuffle(Some(std::time::Duration::from_secs(30)));
        assert!(api.shuffle_later.is_none(), "dropped");
        assert_eq!(api.full_queue_order(), plain);
    }

    /// Runs `test` of this file again in a child with a profile of its own:
    /// what the shuffle weighs is read from the settings.
    fn own_profile(test: &str) -> bool {
        crate::library_upgrade::tests::in_own_profile(&format!("queue::shuffle::later::tests::{test}"), "CHILPA_TEST_SHUFFLE_LATER_PROFILE")
    }

    const WAIT: std::time::Duration = std::time::Duration::from_secs(30);

    /// What the player says as the track at `index` opens, as its
    /// `attempt`th in the play.
    fn started(path: &str, attempt: u64, index: usize, len: usize) -> chilpa_core::player::PlayerEvent {
        use chilpa_core::output_evidence::{Delivery, Route, SampleFormat, StreamFormat};
        let opened = StreamFormat::new(SampleFormat::S16, 44_100, 2);
        chilpa_core::player::PlayerEvent::Started {
            path: path.into(), opened,
            route: Route { revision: 1, device: "file:capture".into(), delivery: Delivery { requested: opened, opened, transforms: Vec::new() },
                planned_processing: Vec::new(), exclusive_requested: false, observation: Default::default() },
            channels: 2, bits: Some(16), bit_perfect: false, total_frames: None, tags: None, artwork: None,
            attempt, index, queue_len: len, dsd_multiple: None, dsd_passthrough: false,
        }
    }

    /// The track at `index` opens and sends audio out, in play `play`.
    fn sounds(api: &mut Chilpa, play: u64, paths: &[String], attempt: u64, index: usize) {
        api.apply_player_event(play, started(&paths[index], attempt, index, paths.len()), &mut false);
        api.apply_player_event(play, chilpa_core::player::PlayerEvent::Progress { frames: 4_410, played: 4_410 }, &mut false);
    }

    /// Play with shuffle on a queue longer than the window thread weighs:
    /// the opener sounds, and the plain order the queue walks meanwhile.
    fn playing_long(n: usize) -> (tempfile::TempDir, Chilpa, Vec<String>, Vec<usize>) {
        let (dir, mut api, paths) = long_queue(n);
        api.remember_preference(crate::queue::shuffle::WORKS, "true");
        api.replace_queue_from(paths.clone(), Some(0));
        api.wait_at(0);
        api.launched(1, 0, crate::Relaunch::Track);
        sounds(&mut api, 1, &paths, 1, 0);
        assert!(api.shuffle_later.is_some(), "weighed off the window thread");
        let plain = api.full_queue_order();
        (dir, api, paths, plain)
    }

    #[test]
    fn a_next_taken_before_the_weighed_order_lands_skips_nothing() {
        if !own_profile("a_next_taken_before_the_weighed_order_lands_skips_nothing") { return; }
        let (_dir, mut api, paths, plain) = playing_long(WEIGHED_HERE_AT_MOST + 200);
        // Next, as `next_track` asks it; the player opens the plain next.
        api.skip_awaited();
        let next = plain[1];
        // The order is back while that track opens.
        api.finish_shuffle(Some(WAIT));
        sounds(&mut api, 1, &paths, 2, next);
        api.finish_shuffle(None);
        let walk = api.full_queue_order();
        assert_eq!(walk[..2], [0, next], "nothing between the opener and the track Next reached");
        assert!(api.shuffle_later.is_none(), "put on the queue once that track sounded");
        assert_ne!(walk, plain, "the weighed order went on");
    }

    #[test]
    fn a_track_ending_on_its_own_before_the_weighed_order_lands_skips_nothing() {
        if !own_profile("a_track_ending_on_its_own_before_the_weighed_order_lands_skips_nothing") { return; }
        let (_dir, mut api, paths, plain) = playing_long(WEIGHED_HERE_AT_MOST + 200);
        // The opener ended and the player opens the plain next, read ahead
        // for gapless when the opener started; the window has not heard.
        let next = plain[1];
        api.finish_shuffle(Some(WAIT));
        sounds(&mut api, 1, &paths, 2, next);
        api.finish_shuffle(None);
        let walk = api.full_queue_order();
        assert_eq!(walk[..2], [0, next], "the track opened ahead stays next");
        assert!(api.shuffle_later.is_none());
        assert_ne!(walk, plain, "the weighed order went on");
        assert!(works_together_after_two(&walk), "the weighed order after it: {:?}", &walk[..12]);
    }

    #[test]
    fn a_track_passed_over_before_the_weighed_order_lands_skips_nothing() {
        if !own_profile("a_track_passed_over_before_the_weighed_order_lands_skips_nothing") { return; }
        let (_dir, mut api, paths, plain) = playing_long(WEIGHED_HERE_AT_MOST + 200);
        // The opener ended, the plain next would not open, and the player
        // opens the one after it.
        let (passed, next) = (plain[1], plain[2]);
        let skipped = chilpa_core::player::PlayerEvent::Skipped { attempt: 2, index: passed, path: paths[passed].clone().into(), message: "gone".into() };
        api.apply_player_event(1, skipped, &mut false);
        api.finish_shuffle(Some(WAIT));
        sounds(&mut api, 1, &paths, 3, next);
        api.finish_shuffle(None);
        let walk = api.full_queue_order();
        assert_eq!(walk[..3], [0, passed, next], "nothing between the opener and the track that opened");
        assert!(api.shuffle_later.is_none());
    }

    #[test]
    fn an_order_kept_for_a_track_not_heard_yet_is_still_dropped_when_the_queue_changed() {
        if !own_profile("an_order_kept_for_a_track_not_heard_yet_is_still_dropped_when_the_queue_changed") { return; }
        let changes: [fn(&mut Chilpa); 3] = [|api| api.mix = true, |api| api.rows_epoch += 1, |api| api.shuffle = false];
        for change in changes {
            let (_dir, mut api, _, plain) = playing_long(WEIGHED_HERE_AT_MOST + 200);
            api.skip_awaited();
            api.finish_shuffle(Some(WAIT));
            assert!(api.shuffle_later.as_ref().is_some_and(|pending| pending.weighed.is_some()), "back, and kept");
            assert_eq!(api.full_queue_order(), plain, "not on the queue yet");
            change(&mut api);
            api.finish_shuffle(None);
            assert!(api.shuffle_later.is_none(), "dropped");
            assert_eq!(api.full_queue_order(), plain);
        }
    }

    #[test]
    fn a_track_queued_next_before_the_order_lands_stays_next() {
        if !own_profile("a_track_queued_next_before_the_order_lands_stays_next") { return; }
        let n = WEIGHED_HERE_AT_MOST + 200;
        let (_dir, mut api, _, plain) = playing_long(n);
        api.insert_queued(&[std::path::PathBuf::from("/music/queued.flac")], crate::QueuePlacement::Next);
        let before = api.full_queue_order();
        assert_eq!(before[..3], [0, n, plain[1]]);
        api.finish_shuffle(Some(WAIT));
        assert!(api.shuffle_later.is_none());
        let walk = api.full_queue_order();
        assert_eq!(walk[..2], [0, n], "queued next, it plays next");
        let mut sorted = walk.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..=n).collect::<Vec<_>>(), "every row once");
        assert_ne!(walk, before, "what follows took the weighed order");
    }

    #[test]
    fn a_thousand_tracks_are_weighed_at_once_and_one_more_off_the_window_thread() {
        if !own_profile("a_thousand_tracks_are_weighed_at_once_and_one_more_off_the_window_thread") { return; }
        let (_dir, mut api, paths) = long_queue(WEIGHED_HERE_AT_MOST);
        api.remember_preference(crate::queue::shuffle::WORKS, "true");
        api.replace_queue_from(paths, Some(0));
        assert!(api.shuffle_later.is_none(), "weighed on the window thread");
        assert!(works_together(&api.full_queue_order()));

        let (_dir, mut api, paths) = long_queue(WEIGHED_HERE_AT_MOST + 1);
        api.remember_preference(crate::queue::shuffle::WORKS, "true");
        api.replace_queue_from(paths, Some(0));
        assert!(api.shuffle_later.is_some(), "weighed off the window thread");
    }

    #[test]
    fn a_library_the_thread_cannot_open_leaves_the_plain_order_and_says_so() {
        if !own_profile("a_library_the_thread_cannot_open_leaves_the_plain_order_and_says_so") { return; }
        let (dir, mut api, paths) = long_queue(WEIGHED_HERE_AT_MOST + 200);
        api.remember_preference(crate::queue::shuffle::WORKS, "true");
        // A second connection refuses a library of another version.
        rusqlite::Connection::open(dir.path().join("library.db")).unwrap().execute_batch("PRAGMA user_version = 1").unwrap();
        api.replace_queue_from(paths, Some(0));
        let plain = api.full_queue_order();
        let said = api.finish_shuffle(Some(WAIT)).unwrap_or_default();
        assert!(said.contains("stays in its plain order") && said.contains("did not open"), "{said:?}");
        assert!(api.shuffle_later.is_none());
        assert_eq!(api.full_queue_order(), plain);
    }

    #[test]
    fn a_thread_that_ends_without_an_order_leaves_the_plain_order_and_says_so() {
        let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
        api.shuffle = true;
        // Its sender is gone, as when the thread panicked.
        api.shuffle_later = Some(pending(&[0, 1, 2], 3, &[0, 2, 1]));
        let said = api.finish_shuffle(None).unwrap_or_default();
        assert!(said.contains("stays in its plain order") && said.contains("without an order"), "{said:?}");
        assert!(api.shuffle_later.is_none());
    }

    #[test]
    fn a_walk_changed_meanwhile_is_left_as_it_is() {
        let job = pending(&[0, 1, 2, 3, 4, 5], 6, &[2, 5, 0, 4, 1, 3]);
        // Dragged by hand: 1 before 4.
        assert_eq!(reordered(&[2, 5, 0, 1, 4, 3], Some(2), &job, &[2, 3, 4, 5, 0, 1]), None);
        // The weighed order is the plain one: nothing to change.
        assert_eq!(reordered(&[2, 5, 0, 4, 1, 3], Some(2), &job, &[2, 5, 0, 4, 1, 3]), None);
    }
}
