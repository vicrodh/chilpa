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
pub mod lastfm;
mod listenbrainz;
mod queue;
mod server;

use queue::Service;
pub use queue::Order;
pub use server::pack;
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
pub enum Failure {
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
pub enum Kind {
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
pub struct Handle {
    orders: Sender<Order>,
    status: Arc<Mutex<ScrobbleStatus>>,
}

impl Handle {
    /// A service with no thread behind it: what it is told waits in the
    /// inbox that comes with it.
    #[cfg(any(test, feature = "idle"))]
    pub fn idle() -> (Self, std::sync::mpsc::Receiver<Order>) {
        let (orders, inbox) = std::sync::mpsc::channel();
        (Self { orders, status: Arc::new(Mutex::new(ScrobbleStatus::default())) }, inbox)
    }

    fn start(service: Service, dir: PathBuf, secrets: PathBuf) -> Self {
        let (orders, status) = queue::start(service, dir, secrets);
        Self { orders, status }
    }

    pub fn status(&self) -> ScrobbleStatus {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn send(&self, order: Order) {
        let _ = self.orders.send(order);
    }

    pub fn connect(&self, credential: String) {
        if let Ok(mut s) = self.status.lock() {
            s.checking = true;
            s.error.clear();
        }
        self.send(Order::Connect(credential));
    }

    /// Forgets the account. The status says it is being worked on until the
    /// thread has, so whoever shows it knows to look again.
    pub fn disconnect(&self) {
        if let Ok(mut s) = self.status.lock() {
            s.checking = true;
        }
        self.send(Order::Disconnect);
    }

    /// Turns sending on or off; the status says so at once, before the
    /// thread has kept it.
    pub fn enable(&self, on: bool) {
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
pub enum Chosen {
    Koito,
    Librefm,
    Gnufm,
}

impl Chosen {
    pub const ALL: [Chosen; 3] = [Chosen::Koito, Chosen::Librefm, Chosen::Gnufm];

    /// Its name in a setting's key and in the folder its state is kept in.
    pub fn id(self) -> &'static str {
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
    /// Starts the services: `dir` holds what each keeps, `secrets` the key
    /// that seals their credentials.
    pub fn start(dir: PathBuf, secrets: PathBuf) -> Self {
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

    /// The two services that always have a thread, handed in.
    #[cfg(any(test, feature = "idle"))]
    pub fn of(listenbrainz: Handle, lastfm: Handle) -> Self {
        Self { listenbrainz, lastfm, chosen: Vec::new(), dir: PathBuf::new(), secrets: PathBuf::new(), told: None }
    }

    pub fn listenbrainz(&self) -> &Handle {
        &self.listenbrainz
    }

    pub fn lastfm(&self) -> &Handle {
        &self.lastfm
    }

    /// The handle of a chosen service, starting its thread if it has none.
    pub fn chosen(&mut self, which: Chosen) -> &Handle {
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
    pub fn running(&self, which: Chosen) -> Option<&Handle> {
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
    pub fn sounds(&mut self, listen: Option<&Listen>) {
        if self.told.as_ref() == listen {
            return;
        }
        self.told = listen.cloned();
        self.all(|| Order::Sounding(listen.cloned()));
    }

    /// The track that just started, told to every service as what is
    /// playing now.
    pub fn announce(&mut self, listen: &Listen) {
        self.told = Some(listen.clone());
        self.all(|| Order::Playing(listen.clone()));
    }

    /// A listen that counted, for every service to send.
    pub fn listened(&self, listen: &Listen) {
        self.all(|| Order::Listened(listen.clone()));
    }
}

/// The listen uses the face's sourced names and the captured identity for
/// absent fields. Tags retain optional recording identifiers.
pub fn listen_of(tags: Option<&chilpa_tags::Tags>, title: &str, artist: &str, release: &str, duration_ms: u64, started_at: i64) -> Option<Listen> {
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

/// Whether a listen that has played for `played_ms` of `duration_ms` counts:
/// half of it or four minutes, whichever comes first, and never a track of
/// half a minute or less, or of unknown length. Every service's rule.
pub fn counts(played_ms: u64, duration_ms: u64) -> bool {
    duration_ms > 30_000 && played_ms >= (duration_ms / 2).min(240_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_service_started_while_a_track_sounds_is_told_what_sounds() {
        let ((listenbrainz, _), (lastfm, _), (koito, told_koito)) = (Handle::idle(), Handle::idle(), Handle::idle());
        let mut scrobbler = Scrobbler::of(listenbrainz, lastfm);
        let listen = listen_of(None, "Title", "Artist", "Album", 180_000, 1_000_000_421).unwrap();
        scrobbler.announce(&listen);
        // Its account is connected in the middle of the track.
        let at = scrobbler.started(Chosen::Koito, koito);
        assert_eq!(scrobbler.chosen[at].0, Chosen::Koito);
        assert!(matches!(told_koito.try_recv(), Ok(Order::Sounding(Some(now))) if now == listen), "told what sounds");
        // With nothing sounding, nothing is said.
        let (gnufm, told_gnufm) = Handle::idle();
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
}
