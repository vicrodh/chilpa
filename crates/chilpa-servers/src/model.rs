//! The words the protocols are translated into.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Duration;

use crate::net::Request;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    Subsonic,
    Jellyfin,
    Plex,
    /// A UPnP AV media server (DLNA) on the LAN.
    Dlna,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Subsonic, Kind::Jellyfin, Kind::Plex, Kind::Dlna];

    /// The provider of its `SourceId`.
    pub fn provider(self) -> &'static str {
        match self {
            Kind::Subsonic => "subsonic",
            Kind::Jellyfin => "jellyfin",
            Kind::Plex => "plex",
            Kind::Dlna => "dlna",
        }
    }

    /// Whether it has a credential to seal. A media server on the LAN has
    /// no sign-in: who may read it is the server's own setting.
    pub fn signs_in(self) -> bool {
        self != Kind::Dlna
    }

    /// Whether it keeps playlists of its own. A media server's protocol has
    /// none: nothing about playlists is asked of it, and it is not offered
    /// as a place to make one.
    pub fn has_playlists(self) -> bool {
        self != Kind::Dlna
    }

    pub fn from_provider(provider: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.provider() == provider)
    }

    /// What the window calls the kind before a server of it says its name.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Subsonic => "OpenSubsonic",
            Kind::Jellyfin => "Jellyfin",
            Kind::Plex => "Plex",
            Kind::Dlna => "DLNA / UPnP",
        }
    }

    /// A controlled directory component for the server's music copies.
    pub fn offline_folder_name(self, product: &str) -> &'static str {
        match self {
            Kind::Subsonic if product.starts_with("Navidrome") => "Navidrome",
            Kind::Subsonic => "OpenSubsonic",
            Kind::Jellyfin => "Jellyfin",
            Kind::Plex => "Plex",
            Kind::Dlna => "DLNA",
        }
    }

    /// Its glyph among the source icons (`tools/icons/sources.txt`), by what
    /// the server says it is: the protocol is shared, the product is not.
    pub fn icon(self, product: &str) -> &'static str {
        match self {
            Kind::Subsonic if product.starts_with("Navidrome") => "navidrome",
            Kind::Subsonic => "opensubsonic",
            Kind::Jellyfin => "jellyfin",
            Kind::Plex => "plex",
            Kind::Dlna => "dlna",
        }
    }
}

/// How Chilpa introduces itself. Plex shows it among the user's
/// authorized devices; Jellyfin keeps one session per device id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    pub version: String,
    /// "Linux", "macOS", "Windows".
    pub platform: String,
    /// This machine's name.
    pub device: String,
    /// Opaque, one per server, kept: Jellyfin replaces the session of a
    /// device id that signs in again, and Plex lists each id as a device.
    pub id: String,
}

impl Client {
    pub const PRODUCT: &'static str = "Chilpa";
}

/// The last attempt to discover the signed-in server's optional operations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionStatus {
    #[default]
    Unknown,
    Known,
    Unsupported,
    Refused,
    Forbidden,
    Unavailable,
}

/// What the protocol needs to remember beyond the address, kept by the
/// library as JSON (`servers.details`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Details {
    /// Subsonic: the OpenSubsonic extensions it announced.
    pub extensions: Vec<String>,
    /// Announced versions, kept separately so old name-only records still load.
    pub extension_versions: BTreeMap<String, Vec<u32>>,
    pub extension_status: ExtensionStatus,
    /// Subsonic: the protocol version the server said it speaks when it was
    /// signed in to ("1.15.0"). Requests never ask for more than it. Empty
    /// for a server kept before it was read, which keeps being asked in
    /// Chilpa's own version: that already worked.
    pub protocol_version: String,
    /// Jellyfin: the user id the token belongs to.
    pub user_id: String,
    /// Every address the server can be reached at, best first: Plex's as
    /// its account lists them; an OpenSubsonic or Jellyfin server's as the
    /// listener gave them, the one at home and the one away from it. The
    /// one in use is `Server::address`; the others are tried when it stops
    /// answering, and the first again once it answers (`reach`).
    pub connections: Vec<String>,
    /// Plex: the server's `machineIdentifier`, which a playlist write names
    /// its tracks by. The library keeps it as the server's identity.
    pub machine: String,
    /// DLNA: where its ContentDirectory takes requests, a path on the
    /// description's host or a whole address when only the port differs.
    pub control: String,
    /// DLNA: it answers `Search` by class, so a library is read without
    /// walking its containers.
    pub search: bool,
    /// DLNA: the containers chosen as its music, each with the way down to
    /// it as the setup showed it ("Music › Library › By Folder"), so editing
    /// the server names them again without opening each level.
    pub folders: Vec<Library>,
    /// DLNA: other names of its host, in lower case: the base its
    /// description names and what its address resolved to. A file or a
    /// cover on one of them is the server's own.
    pub hosts: Vec<String>,
    /// Subsonic, signed in to with the password itself: the networks it was
    /// signed in to from (`network_mark`), the newest last, at most
    /// `NETWORKS`. Over plain http the password goes only on one of them.
    pub password_networks: Vec<String>,
    /// The switch "Send the password only on this network" is off: over
    /// plain http the password goes on any home network, as before it.
    pub password_any_network: bool,
}

/// How many networks a server remembers being signed in to from.
pub const NETWORKS: usize = 8;

/// A server as a request is built for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub kind: Kind,
    /// Scheme and host, no trailing slash: `http://music.lan:4533`.
    pub address: String,
    pub client: Client,
    /// The libraries of it that come in. Empty is all of them.
    pub libraries: Vec<String>,
    pub details: Details,
}

/// What is sealed and kept, one per server. Never logged, never in a URL
/// that is written anywhere.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Credential {
    /// Subsonic's own: every request carries md5(password + salt), or, when
    /// `legacy`, the password itself, hex-encoded (`p=enc:`).
    Password {
        user: String,
        password: String,
        /// The server does not read the salted token: an account it checks
        /// elsewhere (LDAP answers 41), or a server that only reads `p`.
        /// Found at sign-in; a credential sealed before it was asked is not.
        #[serde(default)]
        legacy: bool,
    },
    /// OpenSubsonic's `apiKeyAuthentication`.
    ApiKey { key: String },
    /// Jellyfin's access token. The password never reaches here.
    Token { token: String },
    /// Plex: the account's token, to find the server again, and the
    /// server's own, to talk to it.
    Plex { account: String, server: String },
    /// A kind without a sign-in (`Kind::signs_in`). Never sealed.
    Anonymous,
}

impl std::fmt::Debug for Credential {
    /// Says which kind it is and nothing of what it holds: QBZ derived
    /// `Debug` on its credentials, and any `{:?}` printed them.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self {
            Credential::Password { .. } => "password",
            Credential::ApiKey { .. } => "api key",
            Credential::Token { .. } => "token",
            Credential::Plex { .. } => "plex tokens",
            Credential::Anonymous => "none",
        };
        write!(f, "Credential({kind})")
    }
}

/// A library the server offers: a music folder, a view, a section.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Library {
    pub id: String,
    pub name: String,
}

/// What a server says of itself before anyone signs in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    /// What it is and its version: "Navidrome 0.64.2", "Jellyfin 12.1.0".
    pub product: String,
    /// Its own name, when it has one ("blitzmini").
    pub name: String,
    /// Its own id, to refuse adding it twice. Empty when it has none.
    pub identity: String,
    /// Subsonic: an API key may be tried instead of a password. True when
    /// the extensions it lists include `apiKeyAuthentication`, or when it
    /// says it is OpenSubsonic and lists them only after signing in: then
    /// the ping with the key decides. False when its list leaves the key
    /// out, when it has no list, or when it does not say it is OpenSubsonic.
    pub api_key: bool,
    /// Jellyfin: Quick Connect is on.
    pub quick_connect: bool,
    pub extensions: Vec<String>,
    pub extension_versions: BTreeMap<String, Vec<u32>>,
    pub extension_status: ExtensionStatus,
    /// Subsonic: the protocol version it said it speaks
    /// (`Details::protocol_version`). Empty when it said none.
    pub protocol_version: String,
}

impl Details {
    /// A name alone does not establish which version of an operation is safe.
    pub fn supports_extension(&self, name: &str, version: u32) -> bool {
        self.extension_versions.get(name).is_some_and(|versions| versions.contains(&version))
    }

    /// Takes in a new reading of what the server announces: one that was
    /// read, or that says the server has none, replaces what was kept; a
    /// reading that failed keeps it.
    pub fn announced(&mut self, status: ExtensionStatus, versions: BTreeMap<String, Vec<u32>>) {
        self.extension_status = status;
        if matches!(status, ExtensionStatus::Known | ExtensionStatus::Unsupported) {
            self.extensions = versions.keys().cloned().collect();
            self.extension_versions = versions;
        }
    }

    /// Remembers `mark` as a network the password itself was taken on. One
    /// seen again moves to the end, and past `NETWORKS` the oldest goes.
    pub fn remember_network(&mut self, mark: &str) {
        self.password_networks.retain(|known| known != mark);
        self.password_networks.push(mark.to_string());
        let over = self.password_networks.len().saturating_sub(NETWORKS);
        self.password_networks.drain(..over);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_pcm_a_server_names_by_its_sample_format_has_its_container_s_extension() {
        assert_eq!(extension_of("pcm_s24le"), Some("wav"));
        assert_eq!(extension_of("pcm_f32le"), Some("wav"));
        assert_eq!(extension_of("pcm_s16be"), Some("aiff"));
        assert_eq!(extension_of("pcm"), Some("wav"));
    }

    #[test]
    fn a_server_remembers_the_last_eight_networks_it_was_signed_in_to_from() {
        let mut details: Details = serde_json::from_str(NAMES_ONLY).unwrap();
        assert!(details.password_networks.is_empty() && !details.password_any_network, "a record from before keeps the switch on, with no network");
        for at in 0..10 {
            details.remember_network(&format!("mac:00:00:00:00:00:0{at}"));
        }
        assert_eq!(details.password_networks.len(), NETWORKS);
        assert_eq!(details.password_networks.first().map(String::as_str), Some("mac:00:00:00:00:00:02"), "the oldest went");
        details.remember_network("mac:00:00:00:00:00:04");
        assert_eq!(details.password_networks.len(), NETWORKS, "one seen again is not twice");
        assert_eq!(details.password_networks.last().map(String::as_str), Some("mac:00:00:00:00:00:04"), "and is the newest");
    }

    /// A server added before 2026-11-10, as its row in `servers.details` holds it.
    const NAMES_ONLY: &str = r#"{"extensions":["transcodeOffset","formPost","songLyrics","indexBasedQueue","transcoding","playbackReport"],"user_id":"","connections":[],"machine":""}"#;

    #[test]
    fn a_new_reading_gives_a_record_of_names_its_versions() {
        let mut details: Details = serde_json::from_str(NAMES_ONLY).unwrap();
        assert!(!details.supports_extension("songLyrics", 1), "names alone offer nothing");
        details.announced(ExtensionStatus::Known, BTreeMap::from([("songLyrics".into(), vec![1, 2]), ("formPost".into(), vec![1])]));
        assert!(details.supports_extension("songLyrics", 1));
        assert_eq!(details.extensions, ["formPost", "songLyrics"]);
        assert_eq!(details.connections, Vec::<String>::new(), "the rest of the record stays");
    }

    #[test]
    fn a_reading_that_failed_keeps_what_was_known_and_one_with_none_clears_it() {
        let known = BTreeMap::from([("songLyrics".to_string(), vec![1])]);
        let mut details = Details::default();
        details.announced(ExtensionStatus::Known, known.clone());
        for failed in [ExtensionStatus::Unavailable, ExtensionStatus::Refused, ExtensionStatus::Forbidden] {
            details.announced(failed, BTreeMap::new());
            assert_eq!((details.extension_status, &details.extension_versions), (failed, &known));
            assert!(details.supports_extension("songLyrics", 1), "{failed:?}");
        }
        details.announced(ExtensionStatus::Unsupported, BTreeMap::new());
        assert!(details.extensions.is_empty() && !details.supports_extension("songLyrics", 1));
    }
}

/// A track as a server describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    /// The artists apart, when the server gives them so and `artist` joins
    /// several. Empty when it gives one line.
    pub artists: Vec<String>,
    pub album: String,
    pub album_artist: String,
    pub album_id: String,
    pub cover: Option<String>,
    pub disc: Option<u16>,
    pub discs: Option<u16>,
    pub number: Option<u16>,
    pub year: Option<u32>,
    pub genres: Vec<String>,
    pub duration_ms: u64,
    /// The audio codec in lower case ("flac", "alac", "mp3"). Its file's
    /// extension follows from it.
    pub codec: Option<String>,
    pub bits: Option<u8>,
    pub rate: Option<u32>,
    pub channels: Option<u16>,
    pub isrc: Option<String>,
    pub recording_mbid: Option<String>,
    /// What changes when the server's copy of it does.
    pub revision: Option<String>,
    pub added_at: Option<i64>,
    /// Whether this description carries the quality. A listing that does not
    /// is completed by `details`.
    pub complete: bool,
    /// What the server says about its loudness, when it says anything.
    pub gain: ReplayGain,
    /// The folders that hold it, outermost first, when the server names no
    /// record for it and it sits in a folder of the server's own: what the
    /// library reads a record from (`chilpa_library::from_path::from_folders`).
    /// Empty otherwise.
    pub folder: Vec<String>,
    /// Who it credits besides the artists, and the work it names.
    pub credits: Credits,
    /// Its parental advisory: explicit, clean, or nothing said.
    pub explicit: Option<bool>,
    /// The bitrate the server states, in kbps, whatever the codec.
    pub kbps: Option<u32>,
}

/// Who a server credits a track to besides its artists, and the work the
/// track records with its place in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Credits {
    pub composers: Vec<String>,
    /// Who plays which part, as (role, name) in the server's own words. The
    /// library keeps the roles it knows.
    pub roles: Vec<(String, String)>,
    pub work: Option<String>,
    pub work_mbid: Option<String>,
    pub movement: Option<String>,
    pub movement_number: Option<u16>,
    pub movement_total: Option<u16>,
}

impl Track {
    /// The track as a DLNA revision reads it: what it printed before it
    /// carried a loudness, an advisory or a bitrate, and its folders when it
    /// has any. Every revision written then stays the same,
    /// and so do the offline copies checked against it.
    pub(crate) fn described(&self) -> String {
        let bare = Track {
            gain: ReplayGain::default(),
            folder: Vec::new(),
            credits: Credits::default(),
            explicit: None,
            kbps: None,
            ..self.clone()
        };
        let whole = format!("{bare:?}");
        let tail = format!(", gain: {:?}, folder: [], credits: {:?}, explicit: None, kbps: None }}", ReplayGain::default(), Credits::default());
        let Some(before) = whole.strip_suffix(&tail) else { return whole };
        if self.folder.is_empty() {
            format!("{before} }}")
        } else {
            format!("{before}, folder: {:?} }}", self.folder)
        }
    }
}

/// A track's loudness as a server gives it, ReplayGain 2.0's way: the gain
/// in dB that brings it to -18 LUFS, and the peak as a fraction of full
/// scale; the track's and its album's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReplayGain {
    pub track: Option<f32>,
    pub track_peak: Option<f32>,
    pub album: Option<f32>,
    pub album_peak: Option<f32>,
}

/// A page of the catalogue.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub tracks: Vec<Track>,
    /// Where the next page starts. `None`: this was the last.
    pub next: Option<String>,
    /// How many tracks the library being read (`scope`) has, when the
    /// server says. The caller adds up one per scope and compares it with
    /// what it saw: paging without a tie-breaker can repeat or skip a track,
    /// and a sync that missed some must not take them out.
    pub total: Option<u64>,
    /// Which of the server's libraries this page is from.
    pub scope: String,
    /// Something the page listed could not be read: a record without its
    /// songs, an item that is not a track as it should be, a count that was
    /// not said. The sync then takes nothing out.
    pub partial: bool,
    /// Containers of a media server that could not be read and were left
    /// out, so the walk went on past them. Such a page is partial too.
    pub skipped: u64,
    /// The listener's ratings of what the page listed, on the server's own
    /// scale, for a kind that keeps them (`Kind::rating_scale`); 0 is
    /// unrated. Empty for one that keeps none.
    pub ratings: Vec<crate::rating::RatingRead>,
    /// The songs the server counted before this first page, when it says no
    /// total and cannot say whether it is reading its own library (a
    /// Subsonic server without `getScanStatus`). The caller compares it
    /// with `census` after the last page: a count that moved is a library
    /// that changed while it was read, and nothing is taken out.
    pub counted: Option<u64>,
}

/// Where a track's bytes are read from.
#[derive(Clone, PartialEq, Eq)]
pub struct Stream {
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// The file's extension, for the decoder: the address has none.
    pub extension: Option<String>,
}

impl std::fmt::Debug for Stream {
    /// Without the query or the headers: both carry credentials.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let path = self.url.split('?').next().unwrap_or("");
        write!(f, "Stream({path}, {:?})", self.extension)
    }
}

/// Why something a server was asked did not work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Nothing came back: it is off, or not where it was.
    Unreachable(String),
    /// It answered that the credential is not good.
    Refused(String),
    /// It moved: the address it points to.
    Moved(String),
    /// It is busy with its own library and asks to wait.
    Busy(String),
    /// It answered, with something this does not understand.
    Unexpected(String),
    /// It answered that this account may not do that there.
    Forbidden(String),
    /// It answered that what was asked about is not there.
    Gone(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Unreachable(why) | Failure::Refused(why) | Failure::Busy(why) | Failure::Unexpected(why) | Failure::Forbidden(why) | Failure::Gone(why) => {
                write!(f, "{why}")
            }
            Failure::Moved(to) => write!(f, "{}", chilpa_i18n::t_args("the server moved to {}; use that address", &[to])),
        }
    }
}

impl Failure {
    /// Where a redirect points, without what could carry a credential: a
    /// Subsonic request has it in the query, and a proxy may repeat it, or
    /// put a user in front of the host. The error is shown and logged.
    pub fn moved(location: &str) -> Failure {
        let bare = location.split(['?', '#']).next().unwrap_or("");
        let bare = match bare.split_once("://") {
            Some((scheme, rest)) => {
                let (authority, path) = match rest.split_once('/') {
                    Some((authority, path)) => (authority, format!("/{path}")),
                    None => (rest, String::new()),
                };
                let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
                format!("{scheme}://{host}{path}")
            }
            None => bare.to_string(),
        };
        Failure::Moved(bare)
    }
}

impl Failure {
    /// Whether this says the server stopped answering, which leaves its
    /// records listed and unplayable.
    pub fn is_unreachable(&self) -> bool {
        matches!(self, Failure::Unreachable(_))
    }
}

/// The extension a codec's file usually has, for the decoder's hint and
/// the type a receiver is sent. A server may name plain PCM by its sample
/// format ("pcm_s24le"): little endian travels in a WAV, big in an AIFF.
pub(crate) fn extension_of(codec: &str) -> Option<&'static str> {
    Some(match codec {
        pcm if pcm.starts_with("pcm_") && pcm.ends_with("be") => "aiff",
        pcm if pcm.starts_with("pcm_") => "wav",
        "flac" => "flac",
        "alac" | "aac" | "m4a" | "mp4" => "m4a",
        "mp3" => "mp3",
        "vorbis" | "ogg" => "ogg",
        "opus" => "opus",
        "wav" | "pcm" => "wav",
        "aiff" | "aif" => "aiff",
        "wavpack" | "wv" => "wv",
        "ape" => "ape",
        "dsf" => "dsf",
        "dff" | "dsdiff" => "dff",
        _ => return None,
    })
}

/// A request the facade sends as it is, for a cover.
pub(crate) fn image(url: String, headers: Vec<(String, String)>) -> Request {
    let mut request = Request::get(url, headers);
    request.timeout = Duration::from_secs(30);
    request
}
