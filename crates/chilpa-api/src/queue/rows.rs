//! The rows of the queue in front of the window, and the two ways they
//! change.
//!
//! A play names its tracks by position: what it says is about the rows it
//! was launched on. Rows put in the place of others make every position
//! another track's, so that is done in one place, which counts it and takes
//! the play in front of the window off it; and rows added behind the ones
//! that stand, which move nothing, are added in another.

use crate::plays::{Fate, Replaced};
use crate::Chilpa;

/// What tells the rows, and the queue, from any others, and what was asked
/// of the queue since a moment somebody noted.
pub(crate) struct Identity {
    /// Counts the times the queue's rows were put in the place of others: a
    /// play is about the rows it was launched on.
    pub epoch: u64,
    /// The count the rows had when this queue began, or zero for one that
    /// was never in front. Rows added to it leave it the same, and so does
    /// what the listener queues once it ran out, which starts as new rows.
    /// It goes with the queue when another is put in front (`Buffer::line`).
    pub line: u64,
    /// Counts what the listener asked for about what plays: a list or a
    /// track started, another queue chosen, a stop, by hand or by the sleep
    /// timer. What ends or fails by itself, what is queued, a pause, and an
    /// output or a receiver chosen are not that. The router's `intent` is
    /// another count: it moves with the output chosen, and not with a stop
    /// at a receiver.
    pub wishes: u64,
    /// Counts the times something queued began to play, as nothing did.
    pub begun: u64,
    /// This queue played to its end, and nothing since says that it should
    /// stay silent: it goes on by itself if more of it comes. Shuffled
    /// since, it waits at a track nobody heard, and goes on from there.
    pub ran_out: bool,
    /// The sleep timer that was left running when this queue ended, for what
    /// was still to come to it. One set since is another.
    pub timer_left: Option<std::time::Instant>,
    /// The track the listener went to with Next, until the window hears of
    /// it: what is shown is still the one they left, and whatever takes the
    /// player away meanwhile goes on from this one.
    pub asked: Option<usize>,
    /// The queues more is still to come to, by their line, once for each
    /// thing that is to come.
    pub awaited: Vec<u64>,
}

/// The queue there is before any rows were put in it is one like the others.
impl Default for Identity {
    fn default() -> Self {
        Self { epoch: 1, line: 1, wishes: 0, begun: 0, ran_out: false, timer_left: None, asked: None, awaited: Vec::new() }
    }
}

impl Chilpa {
    /// Puts other rows in the place of the queue's. The play in front of
    /// the window, if there is one, was launched on the rows that go: it
    /// leaves the window and is told to stop, and nothing is playing until a
    /// launch on the new rows says so.
    pub(crate) fn swap_rows(&mut self, rows: Vec<String>) {
        self.queue = rows;
        self.rows.epoch = self.rows.epoch.wrapping_add(1);
        self.rows.line = self.rows.epoch;
        self.rows.ran_out = false;
        self.rows.asked = None;
        if let Some(play) = self.plays.retire(Fate::Replaced(Replaced::Track)) {
            chilpa_core::trace_playback("facade", "rows_swapped_under_play", format_args!("play={play} epoch={}", self.rows.epoch));
            // As for a hand-off: a launch on the new rows most often follows.
            if let Some(player) = &self.player {
                player.stop_for_handoff();
            }
        }
        self.now.playing = false;
    }

    /// Adds rows behind the ones that stand. No position changes, so the
    /// play in front of the window goes on.
    pub(crate) fn extend_rows(&mut self, added: impl IntoIterator<Item = String>) {
        self.queue.extend(added);
    }

    /// Queues something with nothing playing, which puts other rows in the
    /// place of these. After a queue that ran out they are what it goes on
    /// with, not another queue; after one that was stopped they are. It is
    /// not a list the listener asked to hear in the place of what plays.
    pub(crate) fn queue_after_end<T>(&mut self, queue: impl FnOnce(&mut Self) -> T) -> T {
        let (line, epoch, wishes) = (self.queue_ran_out().then_some(self.rows.line), self.rows.epoch, self.rows.wishes);
        let done = queue(self);
        if let Some(line) = line { self.rows.line = line; }
        if self.rows.epoch != epoch { self.rows.begun += 1; }
        self.rows.wishes = wishes;
        done
    }

    /// Puts in front the rows of a queue that had this line, which it keeps.
    pub(crate) fn bring_rows(&mut self, line: u64, rows: Vec<String>) {
        self.same_queue(line, |api| api.swap_rows(rows));
    }

    /// Runs what puts other rows in the place of these, for the queue of
    /// this line: the one in front with some of its rows gone, or one that
    /// comes back.
    pub(crate) fn same_queue(&mut self, line: u64, change: impl FnOnce(&mut Self)) {
        let ran_out = self.rows.ran_out && line == self.rows.line;
        change(self);
        if line != 0 {
            self.rows.line = line;
            self.rows.ran_out = ran_out;
        }
    }

    /// Whether more is still to come to the queue in front.
    pub(crate) fn more_to_come(&self) -> bool { self.rows.awaited.contains(&self.rows.line) }

    /// The listener pressed Next or Previous, which goes to that track of
    /// the queue. With none to go to, or only the same one again, nothing
    /// else was asked for.
    pub(crate) fn wish_to_move(&mut self, to: Option<usize>) {
        self.routing.new_intent();
        if to.is_some_and(|to| to != self.now.index) { self.rows.wishes += 1; }
    }

    /// Stops whatever is playing, asked by the listener or by the timer they
    /// set: nothing starts by itself after it.
    pub fn stop(&mut self) {
        self.rows.wishes += 1;
        self.rows.ran_out = false;
        self.halt();
    }

    /// Makes `rows` the queue's when they are the rows that stand with more
    /// behind them, which is all an edit of the playing queue may do. Rows
    /// that are not are swapped in instead, and what plays stops.
    pub(crate) fn grow_rows_to(&mut self, rows: &[String]) {
        if rows.starts_with(&self.queue) {
            let standing = self.queue.len();
            self.extend_rows(rows[standing..].iter().cloned());
        } else {
            debug_assert!(false, "an edit of the playing queue moved rows that stand");
            chilpa_core::trace_playback("facade", "rows_not_a_prefix", format_args!("standing={} given={}", self.queue.len(), rows.len()));
            self.swap_rows(rows.to_vec());
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::plays::{Fate, Replaced};
    use crate::{Chilpa, Relaunch};

    fn playing(play: u64, rows: &[&str]) -> Chilpa {
        let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
        api.swap_rows(rows.iter().map(|row| row.to_string()).collect());
        api.launched(play, 0, Relaunch::Track);
        api.now.playing = true;
        api
    }

    #[test]
    fn swapping_rows_counts_it_and_takes_the_play_off_the_window() {
        let mut api = playing(1, &["/a", "/b"]);
        let epoch = api.rows.epoch;
        api.swap_rows(vec!["/c".into()]);
        assert_eq!(api.rows.epoch, epoch + 1);
        assert_eq!(api.plays.get(1).map(|play| play.fate), Some(Fate::Replaced(Replaced::Track)));
        assert!(api.plays.current().is_none());
        assert!(!api.now.playing, "nothing plays until a launch says so");
    }

    #[test]
    fn adding_rows_behind_keeps_the_play_and_the_count() {
        let mut api = playing(2, &["/a", "/b"]);
        let epoch = api.rows.epoch;
        api.extend_rows(["/c".to_string()]);
        api.grow_rows_to(&["/a".into(), "/b".into(), "/c".into(), "/d".into()]);
        assert_eq!(api.queue, ["/a", "/b", "/c", "/d"]);
        assert_eq!(api.rows.epoch, epoch, "no position changed");
        assert_eq!(api.plays.current().map(|play| play.id), Some(2));
        assert!(api.now.playing);
    }

    #[test]
    fn what_is_queued_goes_on_with_a_queue_that_ran_out_and_not_with_one_stopped() {
        let mut api = playing(1, &["/a"]);
        let line = api.rows.line;
        api.extend_rows(["/b".to_string()]);
        assert_eq!(api.rows.line, line, "added while it plays");
        api.now = crate::NowPlaying { ended: true, index: 1, queue_len: 2, ..Default::default() };
        api.queue_after_end(|api| api.swap_rows(vec!["/c".into()]));
        assert_eq!(api.rows.line, line);
        api.now.path = "/c".into();
        api.queue_after_end(|api| api.swap_rows(vec!["/d".into()]));
        assert_ne!(api.rows.line, line, "stopped at its track, it is over");
        let line = api.rows.line;
        api.now = Default::default();
        api.swap_rows(vec!["/e".into()]);
        assert_ne!(api.rows.line, line, "played, not queued: another queue");
    }

    #[test]
    fn a_play_launched_on_rows_that_went_is_not_in_front_of_the_window() {
        let mut api = playing(3, &["/a"]);
        // Its rows change without it being retired, which only this file can do.
        api.rows.epoch += 1;
        api.apply_player_event(3, chilpa_core::player::PlayerEvent::Progress { frames: 9, played: 9 }, &mut false);
        assert_eq!(api.now.frames, 0, "what it says is about rows that are gone");
    }

    /// The queue's rows are written in this file and nowhere else.
    #[test]
    fn nothing_else_writes_the_rows() {
        let writes = ["self.queue = ", "self.queue.clear()", "self.queue.extend", "self.queue.push", "self.queue.insert", "self.queue.remove", "self.queue.truncate", "self.queue.drain", "self.queue.retain", "self.queue.swap", "mem::take(&mut self.queue)", "&mut self.queue)", "&mut self.queue,", "&mut self.queue;"];
        // Files whose `queue` is another thing: a list of jobs of their own.
        let other = ["now_about/memory.rs", "servers/offline/worker/queue.rs", "queue/rows.rs"];
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut pending = vec![root.clone()];
        let mut found = Vec::new();
        while let Some(folder) = pending.pop() {
            for entry in std::fs::read_dir(&folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                    continue;
                }
                let name = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                if !name.ends_with(".rs") || name.ends_with("_tests.rs") || name.ends_with("/tests.rs") || other.contains(&name.as_str()) {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                // What a file's own tests set up is not the facade writing.
                let code = text.split("#[cfg(test)]").next().unwrap_or_default();
                for (number, line) in code.lines().enumerate() {
                    if writes.iter().any(|write| line.contains(write)) {
                        found.push(format!("{name}:{}", number + 1));
                    }
                }
            }
        }
        assert!(found.is_empty(), "rows written outside queue/rows.rs: {found:?}");
    }
}
