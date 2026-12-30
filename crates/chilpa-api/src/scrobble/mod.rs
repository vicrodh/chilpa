//! What the window asks of the services listens are sent to, and what the
//! player tells them. The services, their accounts and what waits to be sent
//! are `chilpa-scrobble`'s.

mod settings;

pub use chilpa_scrobble::{Listen, ScrobbleStatus, Scrobbler};
pub(crate) use chilpa_scrobble::{lastfm, listen_of};

use chilpa_scrobble::{counts, Order};

impl crate::Chilpa {
    /// Starts sending listens, to whichever services have an account. The
    /// window calls it once; nothing else does, so a test never opens the
    /// keyring or the network.
    pub fn start_scrobbling(&mut self) {
        // Not before the library is current: `start_services` starts it then.
        if self.library_upgrading() { return; }
        if self.scrobbler.is_none() {
            self.scrobbler = Some(Scrobbler::start(chilpa_dirs::data(), Self::plugins_dir()));
        }
    }

    /// Where ListenBrainz stands, for Settings.
    pub fn listenbrainz(&self) -> ScrobbleStatus {
        self.scrobbler.as_ref().map(|s| s.listenbrainz().status()).unwrap_or_default()
    }

    /// Checks a user token and, if it is good, keeps it and starts sending.
    pub fn connect_listenbrainz(&mut self, token: &str) {
        self.start_scrobbling();
        if let Some(s) = &self.scrobbler {
            s.listenbrainz().connect(token.trim().to_string());
        }
    }

    pub fn disconnect_listenbrainz(&mut self) {
        if let Some(s) = &self.scrobbler {
            s.listenbrainz().send(Order::Disconnect);
        }
    }

    /// Settings reads the switch back at once: the status says it before
    /// the thread has kept it.
    pub fn enable_listenbrainz(&mut self, on: bool) {
        if let Some(s) = &self.scrobbler {
            s.listenbrainz().enable(on);
        }
    }

    /// Where Last.fm stands, for Settings.
    pub fn lastfm(&self) -> ScrobbleStatus {
        self.scrobbler.as_ref().map(|s| s.lastfm().status()).unwrap_or_default()
    }

    /// Starts connecting a Last.fm account: the status carries the page
    /// where the person allows Chilpa, and the account is kept once they do.
    pub fn connect_lastfm(&mut self) {
        self.start_scrobbling();
        if let Some(s) = &self.scrobbler {
            s.lastfm().connect(String::new());
        }
    }

    pub fn disconnect_lastfm(&mut self) {
        if let Some(s) = &self.scrobbler {
            s.lastfm().send(Order::Disconnect);
        }
    }

    pub fn enable_lastfm(&mut self, on: bool) {
        if let Some(s) = &self.scrobbler {
            s.lastfm().enable(on);
        }
    }

    /// Tells the services the listen of the track that just started in
    /// front of the window, as what is playing now.
    pub(crate) fn announce(&mut self, listen: &Listen) {
        if let Some(s) = &mut self.scrobbler {
            s.announce(listen);
        }
    }

    /// Tells the services when what sounds changes without a track
    /// starting: it stopped, paused, ended or plays again, or more is known
    /// of it -- a length the receiver said. An account that starts sending
    /// announces only a track that sounds, as it is known by then.
    pub(crate) fn follow_what_sounds(&mut self) {
        let Some(scrobbler) = self.scrobbler.as_mut() else { return };
        let listen = if !self.now.playing || self.now.paused {
            None
        } else if self.casting.active() {
            self.casting.sounding()
        } else {
            self.plays.current().and_then(|play| play.ledger.newest()).and_then(|listen| listen.listen.as_ref())
        };
        scrobbler.sounds(listen);
    }
}

/// Sends a track's listen once enough of it has been heard: now, filed
/// under when it started, and not when it ends -- a crash or a closed
/// window after the mark would lose it otherwise.
pub(crate) fn if_heard(scrobbler: Option<&Scrobbler>, current: &mut crate::InProgress) {
    if current.scrobbled || current.heard_ms() == 0 {
        return;
    }
    let played_ms = current.heard_ms();
    if counts(played_ms, current.duration_ms) {
        current.scrobbled = true;
        if let (Some(s), Some(listen)) = (scrobbler, &current.listen) {
            s.listened(listen);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chilpa_scrobble::Handle;

    #[test]
    fn a_switch_reads_back_as_it_was_turned_before_its_thread_keeps_it() {
        let ((listenbrainz, told_listenbrainz), (lastfm, told_lastfm)) = (Handle::idle(), Handle::idle());
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.scrobbler = Some(Scrobbler::of(listenbrainz, lastfm));
        api.enable_listenbrainz(true);
        api.enable_lastfm(true);
        // Settings reloads as soon as the switch moves; a toggle that read
        // the old value would snap back.
        assert!(api.listenbrainz().enabled, "ListenBrainz reads on at once");
        assert!(api.lastfm().enabled, "Last.fm reads on at once");
        assert!(matches!(told_listenbrainz.try_recv(), Ok(Order::Enable(true))), "and its thread is told");
        assert!(matches!(told_lastfm.try_recv(), Ok(Order::Enable(true))), "and its thread is told");
        api.enable_lastfm(false);
        assert!(!api.lastfm().enabled, "off reads off at once too");
    }

    #[test]
    fn the_services_hear_when_what_plays_stops_pauses_or_is_known_better_and_only_then() {
        let ((listenbrainz, told), (lastfm, _)) = (Handle::idle(), Handle::idle());
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.scrobbler = Some(Scrobbler::of(listenbrainz, lastfm));
        // A track starts in front of the window, its length not known yet.
        let play = 1_000_000_411;
        let listen = listen_of(None, "Title", "Artist", "Album", 0, play as i64).unwrap();
        api.launched(play, 0, crate::Relaunch::Track);
        api.plays.get_mut(play).unwrap().ledger.open(1, crate::InProgress {
            context: Default::default(), path: "x".into(), carried_ms: 0, started_at: play as i64,
            sample_rate_hz: 44_100, bit_depth: None, bit_perfect: false, duration_ms: 0,
            played_frames: 0, listen: Some(listen.clone()), scrobbled: false, server_mark: None, server_counted: false, left_with_next: false,
        });
        // A queue an earlier test left in the profile is restored paused.
        api.now.playing = true;
        api.now.paused = false;
        api.announce(&listen);
        assert!(matches!(told.try_recv(), Ok(Order::Playing(_))), "announced");
        api.follow_what_sounds();
        assert!(told.try_recv().is_err(), "nothing changed since");
        // Its length becomes known.
        api.plays.get_mut(play).unwrap().ledger.listen_mut(1).unwrap().lasts(200_000);
        api.follow_what_sounds();
        assert!(matches!(told.try_recv(), Ok(Order::Sounding(Some(now))) if now.duration_ms == 200_000), "the copy with its length");
        // Paused, and playing again.
        api.now.paused = true;
        api.follow_what_sounds();
        assert!(matches!(told.try_recv(), Ok(Order::Sounding(None))), "paused, nothing sounds");
        api.now.paused = false;
        api.follow_what_sounds();
        assert!(matches!(told.try_recv(), Ok(Order::Sounding(Some(_)))), "it sounds again");
        // Stopped.
        api.stop();
        api.follow_what_sounds();
        assert!(matches!(told.try_recv(), Ok(Order::Sounding(None))), "stopped, nothing sounds");
        api.follow_what_sounds();
        assert!(told.try_recv().is_err(), "said once");
    }

    #[test]
    fn a_listen_at_a_rate_nobody_knows_counts_what_was_carried_in() {
        let mut listen = crate::InProgress {
            context: Default::default(), path: "x".into(), carried_ms: 89_000, started_at: 1_764_000_000,
            sample_rate_hz: 0, bit_depth: None, bit_perfect: false, duration_ms: 180_000,
            played_frames: 5_000_000, listen: None, scrobbled: false, server_mark: None, server_counted: false, left_with_next: false,
        };
        assert_eq!(listen.heard_ms(), 89_000, "frames at an unknown rate are no time");
        if_heard(None, &mut listen);
        assert!(!listen.scrobbled, "not yet half");
        listen.carried_ms = 90_000;
        if_heard(None, &mut listen);
        assert!(listen.scrobbled, "half of three minutes, as the receiver counted it");
    }
}
