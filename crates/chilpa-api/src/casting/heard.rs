//! The listen of a track played on a receiver: opened when the receiver
//! takes the track, fed by what the receiver says it played, and written
//! when the track ends or is left, the way a listen on this computer is.
//!
//! A track that moves while it plays -- from this computer to a receiver,
//! or from one receiver to another -- is still one hearing. Its listen is
//! carried to the receiver, as one moving to another output on this
//! computer is parked for the play that takes over, and goes on there if
//! the load that took the track there brings it. If another load comes
//! first, or none does, it is written as it would have been had it not
//! been carried.
//!
//! Back the other way, a receiver let go of or lost with its track not over
//! leaves the track where it was, and its listen waits: the play this
//! computer starts next takes it over if it resumes that track from a
//! place. Any other play, a stop, or another receiver writes it cut short,
//! as it was left.
use crate::plays::ledger::Written;
use crate::{Chilpa, InProgress};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The listen of what the receiver plays, one on its way to it, and one
/// left on it that can go on at this computer.
#[derive(Default)]
pub(crate) struct CastListen {
    open: Option<Open>,
    carried: Option<Carried>,
    left: Option<Written<InProgress>>,
}

/// A listen handed over with its track.
struct Carried {
    /// With how it is written if the receiver does not take the track.
    written: Written<InProgress>,
    /// The generation of the load that takes the track to the receiver:
    /// only that load picks the listen up.
    load: Option<u64>,
}

/// The listen of the track the receiver took.
struct Open {
    listen: InProgress,
    /// What was heard of it before this receiver took it.
    before_ms: u64,
    /// Nobody knew how long the track is when it loaded: the receiver's
    /// length is the listen's, once it can be trusted.
    length_from_receiver: bool,
    /// The length the receiver said in its last status, if it had played
    /// some of this load by then.
    said: Option<u64>,
}

impl Open {
    fn new(listen: InProgress, before_ms: u64) -> Self {
        let length_from_receiver = listen.duration_ms == 0;
        Self { listen, before_ms, length_from_receiver, said: None }
    }

    /// The receiver has played `heard_ms` of the track since it took it, and
    /// says the track is `length` seconds long, when it says so.
    fn heard(&mut self, heard_ms: u64, length: Option<f64>) {
        self.listen.carried_ms = self.listen.carried_ms.max(self.before_ms.saturating_add(heard_ms));
        if !self.length_from_receiver {
            return;
        }
        // Right after a load a receiver can still say the previous track's
        // length. A length is taken once the receiver has played some of
        // this load and says the same twice in a row, and followed after.
        let said = length
            .filter(|seconds| heard_ms > 0 && seconds.is_finite() && *seconds > 0.0)
            .map(|seconds| (seconds * 1000.0) as u64);
        let again = said.is_some() && said == self.said;
        self.said = said;
        if let (true, Some(duration_ms)) = (again, said) {
            self.listen.lasts(duration_ms);
        }
    }
}

impl Chilpa {
    /// The receiver took the track in front of the window. A listen carried
    /// to it for that track goes on, already announced and started; one for
    /// another track is written as it was left. Otherwise a listen opens,
    /// named as the window names it, and the services hear it as what plays
    /// now. Nothing of it is heard until the receiver says so.
    pub(crate) fn open_cast_listen(&mut self) {
        self.close_cast_listen(false);
        let path = PathBuf::from(&self.now.path);
        let seconds = self.now.total_seconds;
        let duration_ms = if seconds.is_finite() && seconds > 0.0 { (seconds * 1000.0) as u64 } else { 0 };
        if let Some(Carried { written: carried, load }) = self.casting.listen.carried.take() {
            if load == Some(self.casting.generation) && carried.listen.path == path {
                let mut listen = carried.listen;
                // What the receiver does with the bytes is unknown.
                listen.picked_up(self.now.quality.rate_hz.unwrap_or(0), self.now.quality.bits, false);
                if listen.duration_ms == 0 && duration_ms > 0 {
                    listen.lasts(duration_ms);
                }
                let before_ms = listen.carried_ms;
                self.casting.listen.open = Some(Open::new(listen, before_ms));
                return;
            }
            self.record(carried, true);
        }
        let started_at = crate::now_unix();
        let cover = self.now.artwork_path.clone();
        let mut context = self.context_at_start(&path, None, started_at, cover);
        // What the window shows wins over what was captured, as a local
        // track's face does; a title that is only the file's name keeps the
        // one the library holds.
        let stem = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        let shown = [self.now.title.clone(), self.now.artist.clone(), self.now.album.clone()];
        for (at, (saved, shown)) in [&mut context.title, &mut context.artist, &mut context.album].into_iter().zip(shown).enumerate() {
            let from_path = at == 0 && shown == stem && !saved.is_empty();
            if !shown.is_empty() && !from_path {
                *saved = shown;
            }
        }
        let mut listen = crate::scrobble::listen_of(None, &context.title, &context.artist, &context.album, duration_ms, started_at);
        // What the library row says of who it is, as a local play sends it.
        let address = self.now.path.clone();
        let shelved = self.library().and_then(|lib| lib.shelved(&address).ok().flatten());
        if let (Some(listen), Some(row)) = (&mut listen, shelved) {
            listen.track_number = row.track_number;
            if let Some(id) = row.recording_mbid.filter(|id| !id.is_empty()) { listen.recording_mbid = id; }
            if let Some(code) = row.isrc.filter(|code| !code.is_empty()) { listen.isrc = code; }
        }
        if let Some(listen) = &listen {
            self.announce(listen);
        }
        let server_mark = self.server_listen_started(&path, duration_ms, true);
        self.home.changed();
        let listen = InProgress {
            context,
            path,
            carried_ms: 0,
            started_at,
            // The track's own rate when it is known; a receiver does not say
            // what it plays at.
            sample_rate_hz: self.now.quality.rate_hz.unwrap_or(0),
            bit_depth: self.now.quality.bits,
            // What the receiver does with the bytes is unknown.
            bit_perfect: false,
            duration_ms,
            played_frames: 0,
            listen,
            scrobbled: false,
            server_mark,
            server_counted: false,
        };
        self.casting.listen.open = Some(Open::new(listen, 0));
    }

    /// The track in front of the window goes on at the receiver from
    /// `position`: this load, and no other, picks up the listen carried
    /// with it.
    pub(crate) fn cast_hand_over(&mut self, index: usize, position: f64) {
        self.cast_load(index, position, false);
        let generation = self.casting.generation;
        if let Some(carried) = &mut self.casting.listen.carried {
            carried.load = Some(generation);
        }
    }

    /// The receiver has played `heard_ms` of the track since it took it, and
    /// says how long the track is: the listen counts it, and is sent once
    /// enough of it was heard.
    pub(crate) fn cast_heard(&mut self, heard_ms: u64, length: Option<f64>) {
        let Some(open) = self.casting.listen.open.as_mut() else { return };
        open.heard(heard_ms, length);
        crate::scrobble::if_heard(self.scrobbler.as_ref(), &mut open.listen);
        crate::servers::report::if_heard(self.servers.reporter.as_ref(), &mut open.listen);
    }

    /// The track on the receiver ended or was left: its listen is written,
    /// cut short unless it played to its end.
    pub(crate) fn close_cast_listen(&mut self, finished: bool) {
        let Some(open) = self.casting.listen.open.take() else { return };
        self.record(Written { listen: open.listen, skipped: !finished }, true);
    }

    /// Another receiver is taking the track over: its listen goes with it,
    /// and is written cut short if that receiver does not take the track.
    pub(crate) fn carry_cast_listen(&mut self) {
        let Some(open) = self.casting.listen.open.take() else { return };
        self.carry_to_receiver(Written { listen: open.listen, skipped: true });
    }

    /// A listen handed to the receiver with its track, written as `written`
    /// says if the receiver does not take the track. Two cannot wait at
    /// once; the older one is written.
    pub(crate) fn carry_to_receiver(&mut self, written: Written<InProgress>) {
        if let Some(older) = self.casting.listen.carried.replace(Carried { written, load: None }) {
            self.record(older.written, false);
        }
    }

    /// Nothing more plays on the receiver, nor goes on from it here: the
    /// listen of its track is written cut short, and one carried to it or
    /// left on it as it was left.
    pub(crate) fn end_cast_listens(&mut self) {
        self.close_cast_listen(false);
        if let Some(carried) = self.casting.listen.carried.take() {
            self.record(carried.written, true);
        }
        if let Some(left) = self.casting.listen.left.take() {
            self.record(left, true);
        }
    }

    /// The receiver is let go of, or lost, with its track not over: the
    /// listen of the track waits for this computer to go on with it. One
    /// carried to the receiver and never taken is written as it was left.
    pub(crate) fn leave_cast_listens(&mut self) {
        if let Some(carried) = self.casting.listen.carried.take() {
            self.record(carried.written, true);
        }
        let Some(open) = self.casting.listen.open.take() else { return };
        if let Some(older) = self.casting.listen.left.replace(Written { listen: open.listen, skipped: true }) {
            self.record(older, false);
        }
    }

    /// A play went out at this computer from the queue's row `from`, at
    /// `start_at`. The listen left on a receiver goes on in it when it
    /// resumes that track from a place, as one carried in from another
    /// output does (`plays/ledger.rs`); it is written as it was left
    /// otherwise.
    pub(crate) fn listen_back_from_receiver(&mut self, from: usize, start_at: Option<Duration>) {
        let Some(left) = self.casting.listen.left.take() else { return };
        let resumes = start_at.is_some() && self.queue.get(from).is_some_and(|path| left.listen.path.as_path() == Path::new(path));
        // Only the play that just went out: with no player none did.
        let play = self.plays.current().filter(|play| resumes && play.from == from && !play.started).map(|play| play.id);
        let unpicked = match play.and_then(|id| self.plays.get_mut(id)) {
            Some(play) => play.ledger.carry(left.listen),
            None => Some(left),
        };
        if let Some(written) = unpicked {
            self.record(written, false);
        }
    }

    /// The listen of the track on the receiver.
    #[cfg(test)]
    pub(crate) fn cast_listen_mut(&mut self) -> Option<&mut InProgress> {
        self.casting.listen.open.as_mut().map(|open| &mut open.listen)
    }
}

#[cfg(test)]
mod tests {
    use super::Open;
    use crate::InProgress;
    use std::path::PathBuf;

    fn open(duration_ms: u64) -> Open {
        let listen = InProgress {
            context: Default::default(),
            path: PathBuf::from("/music/length-from-the-receiver.flac"),
            carried_ms: 0,
            started_at: 0,
            sample_rate_hz: 0,
            bit_depth: None,
            bit_perfect: false,
            duration_ms,
            played_frames: 0,
            listen: crate::scrobble::listen_of(None, "Title", "Artist", "Album", duration_ms, 0),
            scrobbled: false,
            server_mark: None,
            server_counted: false,
        };
        Open::new(listen, 0)
    }

    #[test]
    fn a_length_only_the_receiver_knows_is_the_listens_once_it_plays_this_track_and_says_it_twice() {
        let mut unknown = open(0);
        unknown.heard(0, None);
        assert_eq!(unknown.listen.duration_ms, 0, "nothing said, nothing known");
        // Right after the load, nothing of it played yet: what the receiver
        // says may be the previous track's, however often it says it.
        unknown.heard(0, Some(95.0));
        unknown.heard(0, Some(95.0));
        assert_eq!(unknown.listen.duration_ms, 0, "said before anything of this load played");
        // Playing it, the receiver says its length: once is not enough.
        unknown.heard(1_000, Some(240.5));
        assert_eq!(unknown.listen.duration_ms, 0, "said once");
        unknown.heard(2_000, Some(240.5));
        assert_eq!(unknown.listen.duration_ms, 240_500, "said twice while it plays");
        assert_eq!(unknown.listen.listen.as_ref().map(|listen| listen.duration_ms), Some(240_500), "and so does what the services are sent");
        // A length that moves at every status is never taken.
        unknown.heard(3_000, Some(300.0));
        unknown.heard(4_000, Some(301.0));
        assert_eq!(unknown.listen.duration_ms, 240_500);
        assert_eq!(unknown.listen.carried_ms, 4_000);
        let mut known = open(200_000);
        known.heard(1_000, Some(240.0));
        known.heard(2_000, Some(240.0));
        assert_eq!(known.listen.duration_ms, 200_000, "a length Chilpa knew stands");
    }
}
