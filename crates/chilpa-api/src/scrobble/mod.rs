//! Sending what is listened to, as it is listened to: to ListenBrainz and
//! to Last.fm, and to the servers somebody chooses or runs themselves --
//! Koito, Libre.fm, a GNU FM of their own.
//!
//! Each service has a thread of its own that does its network, so the
//! window never waits on it: the facade hands each what started playing and
//! what counted as a listen, and reads back a status for Settings. How a
//! listen waits when it cannot go out is the same for all and lives in
//! `queue`; what differs -- how an account is connected, what a request
//! looks like -- is each service's own module.

mod audioscrobbler;
mod koito;
pub(crate) mod lastfm;
mod listenbrainz;
mod queue;
mod server;
mod settings;

use queue::{Order, Service};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

/// A track that was listened to, or is playing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listen {
    pub artist: String,
    pub track: String,
    #[serde(default)]
    pub release: String,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub track_number: Option<u16>,
    #[serde(default)]
    pub recording_mbid: String,
    #[serde(default)]
    pub isrc: String,
    /// When it started, in unix seconds: the moment a listen is filed under.
    #[serde(default)]
    pub listened_at: i64,
}

/// Why a request did not go through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// The credential is not valid. Nothing goes until it is replaced.
    Token,
    /// Try again in that many seconds: no network, the server failing, its
    /// rate limit -- or, while an account is being connected, not allowed
    /// yet.
    Later(u64),
    /// The service refused what was sent. Sending it again changes nothing.
    Refused(String),
}

/// What kind of submission a request is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// What is playing now: shown on the profile, never counted.
    PlayingNow,
    /// One listen, as it happens.
    Single,
    /// Several listens kept while they could not be sent.
    Import,
}

/// What Settings shows about a service.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScrobbleStatus {
    pub enabled: bool,
    /// Who the account belongs to; empty when there is none.
    pub user: String,
    /// An account is being connected.
    pub checking: bool,
    /// Where the person allows Chilpa on the service's site, while
    /// connecting an account that asks for it.
    pub link: String,
    /// Listens kept until they can be sent.
    pub pending: usize,
    /// The last thing that went wrong, for the person to read.
    pub error: String,
}

/// One service's thread, from the facade's side.
struct Handle {
    orders: Sender<Order>,
    status: Arc<Mutex<ScrobbleStatus>>,
}

impl Handle {
    fn start(service: Service, dir: PathBuf, secrets: PathBuf) -> Self {
        let (orders, status) = queue::start(service, dir, secrets);
        Self { orders, status }
    }

    fn status(&self) -> ScrobbleStatus {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn send(&self, order: Order) {
        let _ = self.orders.send(order);
    }

    fn connect(&self, credential: String) {
        if let Ok(mut s) = self.status.lock() {
            s.checking = true;
            s.error.clear();
        }
        self.send(Order::Connect(credential));
    }

    /// Forgets the account. The status says it is being worked on until the
    /// thread has, so whoever shows it knows to look again.
    fn disconnect(&self) {
        if let Ok(mut s) = self.status.lock() {
            s.checking = true;
        }
        self.send(Order::Disconnect);
    }

    /// Turns sending on or off; the status says so at once, before the
    /// thread has kept it.
    fn enable(&self, on: bool) {
        if let Ok(mut s) = self.status.lock() {
            s.enabled = on;
        }
        self.send(Order::Enable(on));
    }
}

/// A service somebody chooses or runs themselves: its thread starts when an
/// account is connected, or at startup when one was kept, so whoever never
/// uses it pays nothing for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Chosen {
    Koito,
    Librefm,
    Gnufm,
}

impl Chosen {
    const ALL: [Chosen; 3] = [Chosen::Koito, Chosen::Librefm, Chosen::Gnufm];

    /// Its name in a setting's key and in the folder its state is kept in.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Chosen::Koito => "koito",
            Chosen::Librefm => "librefm",
            Chosen::Gnufm => "gnufm",
        }
    }

    fn service(self) -> Service {
        match self {
            Chosen::Koito => koito::SERVICE,
            Chosen::Librefm => audioscrobbler::LIBREFM_SERVICE,
            Chosen::Gnufm => audioscrobbler::GNUFM_SERVICE,
        }
    }
}

/// The services, as the facade keeps them.
pub struct Scrobbler {
    listenbrainz: Handle,
    lastfm: Handle,
    chosen: Vec<(Chosen, Handle)>,
    dir: PathBuf,
    secrets: PathBuf,
    /// What the services were last told sounds now: the latest copy of the
    /// track while it plays, none once it stopped, paused or ended.
    told: Option<Listen>,
}

impl Scrobbler {
    fn start(dir: PathBuf, secrets: PathBuf) -> Self {
        let mut scrobbler = Self {
            listenbrainz: Handle::start(listenbrainz::SERVICE, dir.join("listenbrainz"), secrets.clone()),
            lastfm: Handle::start(lastfm::SERVICE, dir.join("lastfm"), secrets.clone()),
            chosen: Vec::new(),
            dir,
            secrets,
            told: None,
        };
        for which in Chosen::ALL {
            // A folder of its own is an account connected some time ago.
            if scrobbler.dir.join(which.id()).is_dir() {
                scrobbler.chosen(which);
            }
        }
        scrobbler
    }

    /// The handle of a chosen service, starting its thread if it has none.
    fn chosen(&mut self, which: Chosen) -> &Handle {
        let at = match self.chosen.iter().position(|(have, _)| *have == which) {
            Some(at) => at,
            None => {
                let handle = Handle::start(which.service(), self.dir.join(which.id()), self.secrets.clone());
                self.started(which, handle)
            }
        };
        &self.chosen[at].1
    }

    /// A chosen service whose thread just started joins the others, told
    /// what sounds now: an account allowed while that track plays announces
    /// it, as the others do. Returns where it is kept.
    fn started(&mut self, which: Chosen, handle: Handle) -> usize {
        if let Some(told) = &self.told {
            handle.send(Order::Sounding(Some(told.clone())));
        }
        self.chosen.push((which, handle));
        self.chosen.len() - 1
    }

    /// The handle of a chosen service, if its thread runs.
    fn running(&self, which: Chosen) -> Option<&Handle> {
        self.chosen.iter().find(|(have, _)| *have == which).map(|(_, handle)| handle)
    }

    fn all(&self, order: impl Fn() -> Order) {
        self.listenbrainz.send(order());
        self.lastfm.send(order());
        for (_, handle) in &self.chosen {
            handle.send(order());
        }
    }

    /// What sounds now, told to every service when it changed: kept for an
    /// account that starts sending, and sent nowhere by itself.
    fn sounds(&mut self, listen: Option<&Listen>) {
        if self.told.as_ref() == listen {
            return;
        }
        self.told = listen.cloned();
        self.all(|| Order::Sounding(listen.cloned()));
    }
}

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
        self.scrobbler.as_ref().map(|s| s.listenbrainz.status()).unwrap_or_default()
    }

    /// Checks a user token and, if it is good, keeps it and starts sending.
    pub fn connect_listenbrainz(&mut self, token: &str) {
        self.start_scrobbling();
        if let Some(s) = &self.scrobbler {
            s.listenbrainz.connect(token.trim().to_string());
        }
    }

    pub fn disconnect_listenbrainz(&mut self) {
        if let Some(s) = &self.scrobbler {
            s.listenbrainz.send(Order::Disconnect);
        }
    }

    /// Settings reads the switch back at once: the status says it before
    /// the thread has kept it.
    pub fn enable_listenbrainz(&mut self, on: bool) {
        if let Some(s) = &self.scrobbler {
            s.listenbrainz.enable(on);
        }
    }

    /// Where Last.fm stands, for Settings.
    pub fn lastfm(&self) -> ScrobbleStatus {
        self.scrobbler.as_ref().map(|s| s.lastfm.status()).unwrap_or_default()
    }

    /// Starts connecting a Last.fm account: the status carries the page
    /// where the person allows Chilpa, and the account is kept once they do.
    pub fn connect_lastfm(&mut self) {
        self.start_scrobbling();
        if let Some(s) = &self.scrobbler {
            s.lastfm.connect(String::new());
        }
    }

    pub fn disconnect_lastfm(&mut self) {
        if let Some(s) = &self.scrobbler {
            s.lastfm.send(Order::Disconnect);
        }
    }

    pub fn enable_lastfm(&mut self, on: bool) {
        if let Some(s) = &self.scrobbler {
            s.lastfm.enable(on);
        }
    }

    /// Tells the services the listen of the track that just started in
    /// front of the window, as what is playing now.
    pub(crate) fn announce(&mut self, listen: &Listen) {
        if let Some(s) = &mut self.scrobbler {
            s.told = Some(listen.clone());
            s.all(|| Order::Playing(listen.clone()));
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

/// The listen uses the face's sourced names and the captured identity for
/// absent fields. Tags retain optional recording identifiers.
pub(crate) fn listen_of(tags: Option<&chilpa_tags::Tags>, title: &str, artist: &str, release: &str, duration_ms: u64, started_at: i64) -> Option<Listen> {
    let listen = Listen {
        artist: artist.to_string(),
        track: title.to_string(),
        release: release.to_string(),
        duration_ms,
        track_number: tags.and_then(|tags| tags.track_number),
        recording_mbid: tags.and_then(|tags| tags.musicbrainz_recording_id.clone()).unwrap_or_default(),
        isrc: tags.and_then(|tags| tags.isrc.clone()).unwrap_or_default(),
        listened_at: started_at,
    };
    (!listen.artist.is_empty() && !listen.track.is_empty()).then_some(listen)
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
            s.all(|| Order::Listened(listen.clone()));
        }
    }
}

/// Whether a listen that has played for `played_ms` of `duration_ms` counts:
/// half of it or four minutes, whichever comes first, and never a track of
/// half a minute or less, or of unknown length. Every service's rule.
pub(crate) fn counts(played_ms: u64, duration_ms: u64) -> bool {
    duration_ms > 30_000 && played_ms >= (duration_ms / 2).min(240_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A service's handle with no thread behind it: what it is told waits
    /// in the inbox that comes with it.
    fn idle() -> (Handle, std::sync::mpsc::Receiver<Order>) {
        let (orders, inbox) = std::sync::mpsc::channel();
        (Handle { orders, status: Arc::new(Mutex::new(ScrobbleStatus::default())) }, inbox)
    }

    #[test]
    fn a_switch_reads_back_as_it_was_turned_before_its_thread_keeps_it() {
        let ((listenbrainz, told_listenbrainz), (lastfm, told_lastfm)) = (idle(), idle());
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.scrobbler = Some(Scrobbler { listenbrainz, lastfm, chosen: Vec::new(), dir: PathBuf::new(), secrets: PathBuf::new(), told: None });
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
        let ((listenbrainz, told), (lastfm, _)) = (idle(), idle());
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.scrobbler = Some(Scrobbler { listenbrainz, lastfm, chosen: Vec::new(), dir: PathBuf::new(), secrets: PathBuf::new(), told: None });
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
    fn a_chosen_service_started_while_a_track_sounds_is_told_what_sounds() {
        let ((listenbrainz, _), (lastfm, _), (koito, told_koito)) = (idle(), idle(), idle());
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.scrobbler = Some(Scrobbler { listenbrainz, lastfm, chosen: Vec::new(), dir: PathBuf::new(), secrets: PathBuf::new(), told: None });
        let listen = listen_of(None, "Title", "Artist", "Album", 180_000, 1_000_000_421).unwrap();
        api.announce(&listen);
        // Its account is connected in the middle of the track.
        let scrobbler = api.scrobbler.as_mut().unwrap();
        let at = scrobbler.started(Chosen::Koito, koito);
        assert_eq!(scrobbler.chosen[at].0, Chosen::Koito);
        assert!(matches!(told_koito.try_recv(), Ok(Order::Sounding(Some(now))) if now == listen), "told what sounds");
        // With nothing sounding, nothing is said.
        let (gnufm, told_gnufm) = idle();
        scrobbler.told = None;
        scrobbler.started(Chosen::Gnufm, gnufm);
        assert!(told_gnufm.try_recv().is_err());
    }

    #[test]
    fn a_listen_counts_at_half_or_four_minutes() {
        assert!(!counts(89_000, 180_000));
        assert!(counts(90_000, 180_000), "half of three minutes");
        assert!(counts(240_000, 1_200_000), "four minutes of twenty");
        assert!(!counts(239_000, 1_200_000));
        assert!(!counts(30_000, 30_000), "half a minute is not enough to count");
        assert!(!counts(500_000, 0), "a length nobody knows never counts");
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
