//! The listen of a track played on a receiver: opened when the receiver
//! takes the track, fed by what the receiver says it played, and written
//! when the track ends or is left, the way a listen on this computer is.
//!
//! A track that moves while it plays -- from this computer to a receiver,
//! or from one receiver to another -- is still one hearing. Its listen is
//! carried to the receiver, as one moving to another output on this
//! computer is parked for the play that takes over, and goes on there if
//! the same track loads. If another track loads, or none does, it is
//! written as it would have been had it not been carried.
use crate::plays::ledger::Written;
use crate::{Chilpa, InProgress};
use std::path::PathBuf;

/// The listen of what the receiver plays, and one on its way to it.
#[derive(Default)]
pub(crate) struct CastListen {
    open: Option<Open>,
    /// Handed over with its track, with how it is written if the receiver
    /// does not take that track.
    carried: Option<Written<InProgress>>,
}

/// The listen of the track the receiver took.
struct Open {
    listen: InProgress,
    /// What was heard of it before this receiver took it.
    before_ms: u64,
    /// Nobody knew how long the track is when it loaded: the receiver's
    /// length is the listen's.
    length_from_receiver: bool,
}

impl Open {
    /// The receiver has played `heard_ms` of the track since it took it, and
    /// says the track is `length` seconds long, when it says so.
    fn heard(&mut self, heard_ms: u64, length: Option<f64>) {
        self.listen.carried_ms = self.listen.carried_ms.max(self.before_ms.saturating_add(heard_ms));
        if !self.length_from_receiver {
            return;
        }
        // Followed, not taken once: a receiver can say the previous track's
        // length for a while after a load.
        let Some(seconds) = length.filter(|seconds| seconds.is_finite() && *seconds > 0.0) else { return };
        lasts(&mut self.listen, (seconds * 1000.0) as u64);
    }
}

/// The listen's track is `duration_ms` long, for the log and the services.
fn lasts(listen: &mut InProgress, duration_ms: u64) {
    listen.duration_ms = duration_ms;
    if let Some(listen) = &mut listen.listen {
        listen.duration_ms = duration_ms;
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
        if let Some(carried) = self.casting.listen.carried.take() {
            if carried.listen.path == path {
                let mut listen = carried.listen;
                // What the receiver does with the bytes is unknown.
                listen.picked_up(self.now.quality.rate_hz.unwrap_or(0), self.now.quality.bits, false);
                if listen.duration_ms == 0 && duration_ms > 0 {
                    lasts(&mut listen, duration_ms);
                }
                let (before_ms, length_from_receiver) = (listen.carried_ms, listen.duration_ms == 0);
                self.casting.listen.open = Some(Open { listen, before_ms, length_from_receiver });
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
        self.casting.listen.open = Some(Open { listen, before_ms: 0, length_from_receiver: duration_ms == 0 });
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

    /// A listen handed to the receiver with its track, written as `carried`
    /// says if the receiver takes another track or none. Two cannot wait at
    /// once; the older one is written.
    pub(crate) fn carry_to_receiver(&mut self, carried: Written<InProgress>) {
        if let Some(older) = self.casting.listen.carried.replace(carried) {
            self.record(older, false);
        }
    }

    /// Nothing more plays on the receiver: the listen of its track is
    /// written cut short, and one carried to it as it was left.
    pub(crate) fn end_cast_listens(&mut self) {
        self.close_cast_listen(false);
        if let Some(carried) = self.casting.listen.carried.take() {
            self.record(carried, true);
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
        Open { listen, before_ms: 0, length_from_receiver: duration_ms == 0 }
    }

    #[test]
    fn a_length_only_the_receiver_knows_is_the_listens() {
        let mut unknown = open(0);
        unknown.heard(1_000, None);
        assert_eq!(unknown.listen.duration_ms, 0, "nothing said, nothing known");
        // A receiver that still says the previous track's length, and then
        // this one's.
        unknown.heard(2_000, Some(95.0));
        unknown.heard(3_000, Some(240.5));
        assert_eq!(unknown.listen.duration_ms, 240_500, "the listen follows the receiver");
        assert_eq!(unknown.listen.listen.as_ref().map(|listen| listen.duration_ms), Some(240_500), "and so does what the services are sent");
        assert_eq!(unknown.listen.carried_ms, 3_000);
        let mut known = open(200_000);
        known.heard(1_000, Some(240.0));
        assert_eq!(known.listen.duration_ms, 200_000, "a length Chilpa knew stands");
    }
}
