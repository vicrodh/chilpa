//! A long queue's shuffle, weighed off the window thread. Play starts at
//! once on a plain shuffle; the order that keeps a work's movements
//! together, or chains close tracks, is read on a thread of its own with
//! its own connection, and put on what is not yet played when it is back.
//! It is dropped when the queue's rows changed, shuffle went off, a mix
//! replaced it, a newer shuffle was asked for, or the plain order was
//! changed meanwhile.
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
    done: mpsc::Receiver<Vec<usize>>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// `walk` with the rows of `pending` it has not reached yet in `weighed`'s
/// order. What stands behind the playing track, or behind the row that
/// opened the shuffle, stays, and so does every row the shuffle does not
/// order. `None` when the walk no longer holds the plain order there, or
/// when nothing would change.
fn reordered(walk: &[usize], current: Option<usize>, pending: &Pending, weighed: &[usize]) -> Option<Vec<usize>> {
    let opener = *pending.plain.first()?;
    let opened = walk.iter().position(|&row| row == opener).map_or(0, |at| at + 1);
    let cut = behind(walk, current).max(opened);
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
            let Ok(lib) = chilpa_library::Library::open_read_only(&file) else { return };
            if stopped.load(Ordering::Relaxed) { return; }
            let facts = facts_of(&lib, &paths, smooth);
            drop(lib);
            if stopped.load(Ordering::Relaxed) { return; }
            let weighed = order(&facts, Some(opener), works, smooth, seed);
            let _ = send.send(weighed.into_iter().map(|at| rows_of[at]).collect());
        });
        if started.is_err() {
            return false;
        }
        let mut rows = vec![false; self.queue.len()];
        for &row in tracks {
            rows[row] = true;
        }
        let plain = plain.iter().map(|&at| tracks[at]).collect();
        self.shuffle_later = Some(Pending { epoch: self.rows_epoch, rows, plain, stop, done });
        true
    }

    /// Puts a shuffle weighed off the window thread on the queue, once it
    /// is back.
    pub(crate) fn advance_shuffle(&mut self) {
        self.finish_shuffle(None);
    }

    /// Waits up to `wait` for the order, or not at all.
    pub(crate) fn finish_shuffle(&mut self, wait: Option<std::time::Duration>) {
        let Some(pending) = &self.shuffle_later else { return };
        let back = match wait {
            None => pending.done.try_recv().map_err(|e| matches!(e, mpsc::TryRecvError::Disconnected)),
            Some(wait) => pending.done.recv_timeout(wait).map_err(|e| matches!(e, mpsc::RecvTimeoutError::Disconnected)),
        };
        let weighed = match back {
            Ok(weighed) => weighed,
            // Not back yet.
            Err(false) => return,
            // The thread ended without an order: the library did not open.
            Err(true) => {
                self.shuffle_later = None;
                return;
            }
        };
        let Some(pending) = self.shuffle_later.take() else { return };
        if pending.epoch != self.rows_epoch || !self.shuffle || self.mix {
            return;
        }
        let walk = self.full_queue_order();
        let current = (!self.queue_ran_out()).then_some(self.now.index);
        let Some(order) = reordered(&walk, current, &pending, &weighed) else { return };
        let len = self.queue.len();
        self.casting.order = order.clone();
        if let Some(b) = self.listen.buffers.iter_mut().find(|b| b.id == self.listen.active) {
            b.order = order.clone();
        }
        self.set_walk_order(order, len);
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
        Pending { epoch: 0, rows: mask, plain: plain.to_vec(), stop: Arc::new(AtomicBool::new(false)), done }
    }

    #[test]
    fn only_what_is_ahead_of_the_playing_track_takes_the_weighed_order() {
        let job = pending(&[0, 1, 2, 3, 4, 5], 6, &[2, 5, 0, 4, 1, 3]);
        let weighed = [2, 3, 4, 5, 0, 1];
        // The opener plays: all the rest follows the weighed order.
        assert_eq!(reordered(&[2, 5, 0, 4, 1, 3], Some(2), &job, &weighed), Some(vec![2, 3, 4, 5, 0, 1]));
        // Two played already: they stay, and so does the one playing.
        assert_eq!(reordered(&[2, 5, 0, 4, 1, 3], Some(0), &job, &weighed), Some(vec![2, 5, 0, 3, 4, 1]));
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

    #[test]
    fn a_long_shuffle_plays_at_once_and_takes_its_weighed_order_when_still_asked_for() {
        let n = WEIGHED_HERE_AT_MOST + 200;
        let (_dir, mut api, paths) = long_queue(n);
        assert!(api.shuffle_works(), "on by default");

        api.replace_queue_from(paths.clone(), Some(0));
        api.wait_at(0);
        let plain = api.full_queue_order();
        assert_eq!(plain[0], 0, "Play starts at the track asked for");
        assert!(api.shuffle_later.is_some(), "weighed off the window thread");
        assert!(!works_together(&plain));
        api.finish_shuffle(Some(std::time::Duration::from_secs(30)));
        assert!(api.shuffle_later.is_none());
        let weighed = api.full_queue_order();
        assert_eq!(weighed[0], 0);
        assert!(works_together(&weighed), "a work's movements together, in order: {:?}", &weighed[..12]);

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

    #[test]
    fn a_walk_changed_meanwhile_is_left_as_it_is() {
        let job = pending(&[0, 1, 2, 3, 4, 5], 6, &[2, 5, 0, 4, 1, 3]);
        // Dragged by hand: 1 before 4.
        assert_eq!(reordered(&[2, 5, 0, 1, 4, 3], Some(2), &job, &[2, 3, 4, 5, 0, 1]), None);
        // The weighed order is the plain one: nothing to change.
        assert_eq!(reordered(&[2, 5, 0, 4, 1, 3], Some(2), &job, &[2, 5, 0, 4, 1, 3]), None);
    }
}
