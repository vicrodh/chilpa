//! What the window shows once a queue has played to its end.
//!
//! The player reports `Finished` when its order is done, which is also how a
//! "stop after this track" mark ends. Only the first is the queue running
//! out: the last track of the queue finished, with nothing left to play and
//! no mark asking to stop sooner; what is left but cannot be played
//! (`unavailable.rs`) does not count. Then nothing is playing, and the player
//! says so instead of keeping the last track on its face with a position.
//! The queue itself stays, and Play starts its last track again. Shuffle
//! turned on shuffles it whole instead, and the queue waits at the first
//! of the shuffle (`set_shuffle`). A receiver that plays the queue to its
//! end leaves it the same way (`cast_next`), and so does a restart
//! (`Buffer::ran_out`).

use crate::{Chilpa, NowPlaying};

impl Chilpa {
    /// The player's order finished. Clears what was playing when the queue
    /// ran out, and the stop marks either way. A mark keeps the track it
    /// stopped on in view, the last one too. The end is saved at once, so a
    /// restart finds it.
    pub(crate) fn finish_queue(&mut self) {
        self.finish_queue_as(true, true);
    }

    /// As `finish_queue`, after a launch none of whose tracks could play:
    /// the queue is over, and the track it stands at was never heard.
    pub(crate) fn finish_unheard_queue(&mut self) {
        self.finish_queue_as(false, true);
    }

    /// As `finish_queue`, after a Next at a receiver that was stopped. The
    /// silence was asked for: what is still to come to the queue goes in
    /// without a sound, and no timer waits for it.
    pub(crate) fn finish_stopped_queue(&mut self) {
        self.finish_queue_as(true, false);
    }

    /// `heard` is whether its last track was, and `goes_on` whether what is
    /// still to come to it is played.
    fn finish_queue_as(&mut self, heard: bool, goes_on: bool) {
        let ran_out = self.stop_after.is_none() && !self.tracks_left_after(self.now.index);
        self.stop_after = None;
        // The listener's timer lasts while more of the queue is to come.
        self.sleep_until = self.sleep_until.filter(|_| ran_out && goes_on && self.more_to_come());
        self.rows.timer_left = self.sleep_until;
        self.rows.ran_out = ran_out && goes_on;
        if ran_out {
            self.show_nothing_playing();
            self.now.ended = heard;
            self.persist_progress(true);
        }
    }

    /// Whether a track the queue would still play stands after `index` in
    /// the order it is heard in. One found unavailable this run will not.
    fn tracks_left_after(&self, index: usize) -> bool {
        let order = self.full_queue_order();
        let Some(at) = order.iter().position(|&i| i == index) else { return false };
        order[at + 1..].iter().any(|&i| !self.removed.get(i).copied().unwrap_or(false) && !self.marked_at(i))
    }

    /// Whether the queue played to its end and nothing stands in front of
    /// it. Shuffle then leaves only the track that played last behind
    /// (`set_shuffle`).
    pub(crate) fn queue_ran_out(&self) -> bool {
        !self.now.playing && self.now.path.is_empty()
    }

    /// Whether nothing stands in front because the queue played to its end,
    /// not because nothing was played yet: the track at `now.index` is the
    /// one heard last.
    pub(crate) fn queue_ended(&self) -> bool {
        self.now.ended && self.queue_ran_out()
    }

    /// The queue waits at `index`, as a restored one does: the track on its
    /// face, paused at its start, and Play starts it.
    pub(crate) fn wait_at(&mut self, index: usize) {
        if index >= self.queue.len() { return; }
        self.stand_at(index);
        (self.now.playing, self.now.paused) = (true, true);
        // A player left from the play that ended would say it is not paused,
        // and the window reads it on every tick. The next launch resets it.
        if let Some(player) = &self.player { player.set_paused(true); }
        self.restored_at = Some(0.0);
    }

    /// The window is at the start of the track at `index`, on its face, and
    /// plays, waits or is stopped as it was.
    pub(crate) fn stand_at(&mut self, index: usize) {
        let Some(path) = self.queue.get(index).cloned() else { return };
        let NowPlaying { playing, paused, lyrics_revision, .. } = self.now;
        self.now = NowPlaying { path, index, queue_len: self.queue.len(), playing, paused, lyrics_revision: lyrics_revision + 1, ..NowPlaying::default() };
        self.describe_waiting();
    }

    /// The window as before anything was played, but for the queue: where
    /// it stands and how long it is. What was skipped on the way is still
    /// said.
    fn show_nothing_playing(&mut self) {
        let NowPlaying { index, queue_len, lyrics_revision, .. } = self.now;
        let error = if self.skipped_any() { std::mem::take(&mut self.now.error) } else { String::new() };
        self.now = NowPlaying { index, queue_len, ended: true, lyrics_revision: lyrics_revision + 1, error, ..NowPlaying::default() };
    }
}
