//! Network renderers own their clock; I keep the queue in Chilpa.
pub mod bluos;
pub mod dlna;
pub mod chromecast;
pub mod discovery;
pub mod end;
pub mod manual;
pub mod media_server;
mod near;
pub mod registry;
pub mod trace;

use std::net::SocketAddr;
use serde::Serialize;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Network, Description, Unsupported, Protocol, Fault(u16), Entropy, Asset,
    /// A track cut out of a larger file by a CUE sheet: there is no original
    /// file of its own to send.
    Part,
    /// The renderer failed a track it never asked this computer for: it
    /// could not reach the port the track is served on.
    NotReached(u16),
    /// The renderer took the track and never played it.
    Silent,
    /// The renderer went on to something Chilpa did not send: another app
    /// has it now, and the session lets go of it.
    Taken,
    /// A player in a fixed pair dropped a WAV track right after it began.
    PairedWav,
}
impl Error {
    /// The session is over at the first answer that says this, not after
    /// several that fail.
    pub fn ends_session(&self) -> bool { matches!(self, Self::Taken | Self::PairedWav) }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Network => chilpa_i18n::t("The renderer did not answer. Check its connection."),
            Self::Description => chilpa_i18n::t("The renderer description could not be read."),
            Self::Unsupported | Self::Silent => chilpa_i18n::t("The renderer does not support this format or control. Chilpa does not transcode."),
            Self::Protocol | Self::Fault(_) => chilpa_i18n::t("The renderer refused the command."),
            Self::Entropy => chilpa_i18n::t("A secure cast URL could not be created."),
            Self::Asset => chilpa_i18n::t("Casting needs an original file with a known size and byte ranges."),
            Self::Part => chilpa_i18n::t("This track is part of a larger file cut by a CUE sheet. Chilpa casts original files and does not transcode, so it cannot cast it yet."),
            Self::NotReached(port) => chilpa_i18n::t_args(
                "The renderer could not reach this computer to fetch the track. Allow incoming TCP connections on port {} in this computer's firewall.",
                &[&port.to_string()],
            ),
            Self::Taken => chilpa_i18n::t("Another app is using this player now. Chilpa disconnected from it."),
            Self::PairedWav => chilpa_i18n::t("Players in a stereo pair stop WAV tracks right after they begin. Play this track as FLAC, or undo the pair."),
        };
        f.write_str(&text)
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub enum Kind { Dlna, Chromecast, Bluos }
impl Kind {
    /// The protocol as a menu titles it.
    pub fn title(self) -> String {
        match self { Self::Dlna => "DLNA / UPnP".into(), Self::Chromecast => "Chromecast".into(), Self::Bluos => chilpa_i18n::t("BluOS (experimental)") }
    }
    /// The word the log and the icons know it by.
    pub fn word(self) -> &'static str { match self { Self::Dlna => "dlna", Self::Chromecast => "cast", Self::Bluos => "bluos" } }
}
/// Connects to a renderer over the protocol it was found by.
pub fn connect(device: &Device) -> Result<Box<dyn RemoteTransport>> {
    Ok(match device.kind {
        Kind::Dlna => Box::new(dlna::Dlna::connect(device)?),
        Kind::Chromecast => Box::new(chromecast::Chromecast::connect(device.address)?),
        Kind::Bluos => Box::new(bluos::Bluos::connect(device)?),
    })
}
#[derive(Clone, Debug, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub model: String,
    pub kind: Kind,
    pub address: SocketAddr,
    pub description: String,
}
#[derive(Clone, Debug, Default)]
pub struct Metadata {
    pub title: String, pub artist: String, pub album: String, pub duration: f64,
    /// Where the renderer can fetch the cover, empty without one.
    pub artwork: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum State { Playing, Paused, Buffering, #[default] Stopped, Finished }
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub state: State, pub position: Option<f64>, pub duration: Option<f64>,
    pub volume: Option<f64>, pub muted: Option<bool>,
    /// The renderer's own transport state word, where it has one (DLNA):
    /// the end of a track is judged on it.
    pub transport: Option<String>,
    /// The transport tells the end of the track itself, by `Finished`:
    /// no stop and no position is to be read as one.
    pub judged: bool,
}
/// I exchange only a public URL with the renderer, never origin credentials.
pub trait RemoteTransport {
    fn load(&mut self, url: &str, mime: &str, metadata: &Metadata) -> Result<()>;
    /// Hands over a track at its own address, typed as the server that holds
    /// it types it: the renderer fetches it from there, not from this
    /// computer. A transport that cannot says `Unsupported`.
    fn load_from(&mut self, url: &str, protocol_info: &str, metadata: &Metadata) -> Result<()> {
        let _ = (url, protocol_info, metadata);
        Err(Error::Unsupported)
    }
    /// Starts a queue with this track so a transport that supports preloading
    /// can transition to subsequent tracks without stopping.
    fn load_queue(&mut self, url: &str, mime: &str, metadata: &Metadata, preload_time: f64) -> Result<()> {
        let _ = (url, mime, metadata, preload_time);
        Err(Error::Unsupported)
    }
    /// Appends a track to the active queue with the requested preload lead time
    /// in seconds.
    fn queue_next(&mut self, url: &str, mime: &str, metadata: &Metadata, preload_time: f64) -> Result<()> {
        let _ = (url, mime, metadata, preload_time);
        Err(Error::Unsupported)
    }
    fn play(&mut self) -> Result<()>;
    fn pause(&mut self) -> Result<()>;
    fn stop(&mut self) -> Result<()>;
    fn seek(&mut self, seconds: f64) -> Result<()>;
    fn volume(&mut self, level: f64) -> Result<()>;
    fn mute(&mut self, muted: bool) -> Result<()>;
    fn status(&mut self) -> Result<Status>;
    /// A track was handed over and not stopped since. A transport that cannot
    /// tell says yes, so it is stopped before every load.
    fn loaded(&self) -> bool { true }
    fn disconnect(&mut self) -> Result<()> { self.stop() }
}

/// Byte-range seek and streaming flags, no `DLNA.ORG_PN`: the value the
/// reference player sends on every media response and in the DIDL
/// `protocolInfo`, which strict renderers cross-check.
pub const CONTENT_FEATURES: &str = "DLNA.ORG_OP=01;DLNA.ORG_FLAGS=01700000000000000000000000000000";
