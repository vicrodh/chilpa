//! The listen of a track played on a receiver: opened when the receiver
//! takes the track, fed by what the receiver says it played, and written
//! when the track ends or is left, the way a listen on this computer is.
use crate::plays::ledger::Written;
use crate::{Chilpa, InProgress};
use std::path::PathBuf;

impl Chilpa {
    /// The receiver took the track in front of the window: its listen opens,
    /// named as the window names it, and the services hear it as what plays
    /// now. Nothing of it is heard until the receiver says so.
    pub(super) fn open_cast_listen(&mut self) {
        self.close_cast_listen(false);
        let path = PathBuf::from(&self.now.path);
        let started_at = crate::now_unix();
        let seconds = self.now.total_seconds;
        let duration_ms = if seconds.is_finite() && seconds > 0.0 { (seconds * 1000.0) as u64 } else { 0 };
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
        self.casting.listen = Some(InProgress {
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
        });
    }

    /// The receiver has played `heard_ms` of the track so far: the listen
    /// counts it, and is sent once enough of it was heard.
    pub(super) fn cast_heard(&mut self, heard_ms: u64) {
        let Some(listen) = self.casting.listen.as_mut() else { return };
        listen.carried_ms = listen.carried_ms.max(heard_ms);
        crate::scrobble::if_heard(self.scrobbler.as_ref(), listen);
        crate::servers::report::if_heard(self.servers.reporter.as_ref(), listen);
    }

    /// The track on the receiver ended or was left: its listen is written,
    /// cut short unless it played to its end.
    pub(super) fn close_cast_listen(&mut self, finished: bool) {
        let Some(listen) = self.casting.listen.take() else { return };
        self.record(Written { listen, skipped: !finished }, true);
    }
}
