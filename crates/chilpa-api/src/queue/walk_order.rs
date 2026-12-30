//! The order the queue in front of the window is walked in, and who holds
//! it.
//!
//! A play is launched with its order and keeps it as its own: what is set
//! for the next play is never read by the one on its way out. So an order
//! set while a play is in front of the window goes to that play, and to the
//! queue it plays, which is where the next launch reads it once no play is
//! in front.

use crate::Chilpa;

impl Chilpa {
    /// The order this machine walks the queue in: the play's in front of
    /// the window, or the queue's own when none is. Empty, or of another
    /// length than the queue, when there is none.
    pub(crate) fn local_order(&self) -> Vec<usize> {
        match self.current_launch() {
            Some(launch) => launch.order().into_iter().map(|index| index + self.base).collect(),
            None => self.listen.buffers.iter().find(|b| b.id == self.listen.active).map(|b| b.order.clone()).unwrap_or_default(),
        }
    }

    /// Sets the order the queue is walked in, from the end of the playing
    /// track on. Refused without a player, as the player refused one that
    /// is not a permutation of `0..len`.
    pub(crate) fn set_walk_order(&mut self, order: Vec<usize>, len: usize) -> bool {
        if self.player.is_none() || !chilpa_core::queue_playback::Order::new().set(order.clone(), len) {
            return false;
        }
        if let Some(launch) = self.current_launch() {
            launch.set_order(order.clone(), len);
        }
        if let Some(b) = self.listen.buffers.iter_mut().find(|b| b.id == self.listen.active) {
            b.order = order;
        }
        true
    }

    /// The track a Next goes to from the one in front of the window, as the
    /// player or the receiver goes, or none: at the end of the queue, at a
    /// mark to stop after this one, on a stream from an address, which takes
    /// no skip, and with nothing playing here. It can be the same track
    /// again, where that is all there is to repeat.
    pub(crate) fn track_after(&self) -> Option<usize> {
        let order = self.full_queue_order();
        if self.casting.active() {
            let gone = |index: usize| self.removed.get(index).copied().unwrap_or(false);
            return super::unavailable::walk(&order, self.now.index, false, self.repeat == crate::Repeat::All, None, gone, |_| false).target;
        }
        if self.current_launch().is_none() || self.plays_a_stream() { return None; }
        self.one_after(&order, self.now.index)
    }

    /// The track the listener asked for with Next and the window has not
    /// heard of, or none: as many steps from the one in front as were asked,
    /// by the queue as it stands now, or as far as they go. What an address
    /// or a disc plays is no row to go to.
    pub(crate) fn track_asked_for(&self) -> Option<usize> {
        let play = self.plays.current().filter(|play| play.unanswered > 0)?;
        if self.plays_a_stream() || self.queue.get(play.from).is_some_and(|entry| entry.starts_with("cdda:")) { return None; }
        let order = self.full_queue_order();
        std::iter::successors(Some(self.now.index), |&at| self.one_after(&order, at)).skip(1).take(play.unanswered).last()
    }

    /// The row the player goes to from `at`. None past the end, at a mark
    /// to stop, also one on a row that is passed, and from a place that is
    /// no row of the queue.
    fn one_after(&self, order: &[usize], at: usize) -> Option<usize> {
        if self.stop_after == Some(at) || !order.contains(&at) { return None; }
        let gone = |index: usize| self.removed.get(index).copied().unwrap_or(false) || self.marked_at(index);
        super::unavailable::walk(order, at, false, self.repeat == crate::Repeat::All, self.stop_after, |_| false, gone).target
    }

    /// The track a Previous goes to, or none, and then it only returns to
    /// the start of the one in front.
    pub(crate) fn track_before(&self) -> Option<usize> {
        let order = self.full_queue_order();
        let at = order.iter().position(|&i| i == self.now.index).unwrap_or(0);
        order[..at].iter().rev().copied().find(|&i| !self.removed.get(i).copied().unwrap_or(false))
    }

    /// Goes back to the order things were queued in, with a player or
    /// without one: the queue's own order is what the next launch reads.
    pub(crate) fn clear_walk_order(&mut self) {
        if let Some(launch) = self.current_launch() {
            launch.clear_order();
        }
        if let Some(b) = self.listen.buffers.iter_mut().find(|b| b.id == self.listen.active) {
            b.order.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Chilpa, Relaunch};

    fn rows(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| format!("/nowhere/{name}.flac")).collect()
    }

    /// A facade with a player and a play asked of it on `names`, paused.
    fn playing(names: &[&str], order: Vec<usize>) -> Chilpa {
        playing_rows(rows(names), order)
    }

    fn playing_rows(rows: Vec<String>, order: Vec<usize>) -> Chilpa {
        let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
        // The tests of a process share a profile: a session an earlier one
        // left there is not this one's.
        api.listen = Default::default();
        api.listen.active = 1;
        api.now = Default::default();
        api.player = Some(chilpa_core::spawn_player());
        ask_rows(&mut api, rows, order);
        api
    }

    fn ask(api: &mut Chilpa, names: &[&str], order: Vec<usize>) {
        ask_rows(api, rows(names), order);
    }

    fn ask_rows(api: &mut Chilpa, rows: Vec<String>, order: Vec<usize>) {
        let len = rows.len();
        api.swap_rows(rows);
        api.removed = vec![false; len];
        let spec = chilpa_core::launch::LaunchSpec {
            paths: api.queue.iter().map(std::path::PathBuf::from).collect(), device: "file:capture".into(), paused: true, order,
            ..Default::default()
        };
        api.launch(spec, 0, Relaunch::Track);
    }

    fn kept(api: &Chilpa) -> Vec<usize> {
        api.listen.buffers.iter().find(|b| b.id == api.listen.active).map(|b| b.order.clone()).unwrap_or_default()
    }

    #[test]
    fn an_order_goes_to_the_play_in_front_of_the_window_and_to_its_queue() {
        let mut api = playing(&["a", "b", "c"], vec![0, 1, 2]);
        assert_eq!(api.full_queue_order(), [0, 1, 2], "the order it was launched with");
        assert!(api.set_walk_order(vec![2, 1, 0], 3));
        assert_eq!(api.current_launch().unwrap().order(), [2, 1, 0]);
        assert_eq!(kept(&api), [2, 1, 0]);
        assert_eq!(api.full_queue_order(), [2, 1, 0]);
        assert!(!api.set_walk_order(vec![0, 0, 1], 3), "one that is no permutation is refused");
        assert_eq!(api.full_queue_order(), [2, 1, 0]);
        api.clear_walk_order();
        assert!(api.current_launch().unwrap().order().is_empty());
        assert_eq!(api.full_queue_order(), [0, 1, 2], "the queue's own");
    }

    /// The order was the player's, one for every play: what was set for the
    /// queue that replaced a play was read by that play while it unwound.
    #[test]
    fn an_order_set_after_a_play_left_the_window_does_not_reach_it() {
        let mut api = playing(&["a", "b", "c"], vec![2, 1, 0]);
        let old = api.current_launch().unwrap().clone();
        // Other rows take the queue: the play is on its way out.
        api.swap_rows(rows(&["d", "e", "f"]));
        assert!(api.set_walk_order(vec![1, 0, 2], 3));
        assert_eq!(old.order(), [2, 1, 0], "it keeps the order it had");
        assert_eq!(api.full_queue_order(), [1, 0, 2], "the queue keeps it for the play that follows");
        api.clear_walk_order();
        assert_eq!(old.order(), [2, 1, 0]);
        // And the play that follows is asked with its own.
        ask(&mut api, &["d", "e", "f"], vec![1, 2, 0]);
        assert_eq!(api.current_launch().unwrap().order(), [1, 2, 0]);
        assert_eq!(old.order(), [2, 1, 0]);
    }

    #[test]
    fn what_is_asked_with_no_play_in_front_reaches_no_play() {
        // Files that open: the paused play holds the first one and never
        // reaches the third. Missing ones are passed over and taken out of
        // its queue by the play itself, which could beat the check below.
        let music = tempfile::tempdir().unwrap();
        let rows = ["a", "b", "c"].iter().map(|name| {
            let path = music.path().join(format!("{name}.wav"));
            crate::test_support::wave(&path, 4_410);
            path.display().to_string()
        }).collect();
        let mut api = playing_rows(rows, Vec::new());
        let old = api.current_launch().unwrap().clone();
        api.stop();
        assert!(api.current_launch().is_none());
        api.seek(1.0);
        api.next_track();
        assert!(api.set_stop_after(Some(1)));
        // A row taken out of a queue nothing plays is marked, once.
        assert!(api.remove_from_queue(2));
        assert!(!api.remove_from_queue(2));
        assert!(api.removed[2]);
        assert_eq!(old.queue_len(), 3);
        assert!(old.remove(2), "its own queue was not asked");
    }

    /// One that goes nowhere starts nothing else, so it takes the place of
    /// nothing that still waits to play.
    #[test]
    fn a_next_or_a_previous_is_a_wish_only_with_another_track_to_go_to() {
        type Do = fn(&mut Chilpa);
        let counts = |at: usize, first: Do, press: Do| {
            // Files that open, as above: one passed over is no longer a
            // track to go to.
            let music = tempfile::tempdir().unwrap();
            let rows = ["a", "b"].iter().map(|name| {
                let path = music.path().join(format!("{name}.wav"));
                crate::test_support::wave(&path, 4_410);
                path.display().to_string()
            }).collect();
            let mut api = playing_rows(rows, vec![0, 1]);
            (api.now.index, api.now.playing) = (at, true);
            first(&mut api);
            let (wishes, intent) = (api.rows.wishes, api.routing.intent());
            press(&mut api);
            assert!(api.routing.intent() != intent, "a play that waits for a listing goes either way");
            api.rows.wishes != wishes
        };
        let (next, previous): (Do, Do) = (|api| api.next_track(), |api| api.previous_track("file:capture", false));
        assert!(counts(0, |_| {}, next) && counts(1, |_| {}, previous));
        assert!(counts(1, |api| api.repeat = crate::Repeat::All, next), "the first comes round");
        assert!(counts(1, |api| api.stop(), previous), "it starts with nothing playing too");
        let nowhere: [(usize, Do, Do, &str); 8] = [
            (1, |_| {}, next, "the last track"),
            (0, |_| {}, previous, "the first one only starts over"),
            (0, |api| api.removed[1] = true, next, "what follows was taken out"),
            (1, |api| api.removed[0] = true, previous, "and what goes before"),
            (0, |api| api.stop_after = Some(0), next, "it stops after this one"),
            (0, |api| api.queue[0] = "http://127.0.0.1/radio".into(), next, "a stream takes no skip"),
            (0, |api| api.stop(), next, "nothing plays"),
            (0, |api| { api.removed[1] = true; api.repeat = crate::Repeat::All; }, next, "the same one comes round"),
        ];
        for (at, first, press, why) in nowhere { assert!(!counts(at, first, press), "{why}"); }
    }

    #[test]
    fn an_order_is_refused_without_a_player_as_it_was() {
        let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
        api.listen = Default::default();
        api.swap_rows(rows(&["a", "b"]));
        assert!(!api.set_walk_order(vec![1, 0], 2));
        assert!(kept(&api).is_empty());
    }
}
