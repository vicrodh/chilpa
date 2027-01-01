//! A BluOS player as one more renderer: `chilpa-bluos` speaks to it and
//! judges the end of a track; this only puts it in the terms the rest share.
#[cfg(feature = "simulated")]
pub use chilpa_bluos::simulated;
use crate::{Device, Error, Kind, Metadata, RemoteTransport, Result, State, Status};
use chilpa_bluos::{Handed, Session, Word};
use std::{net::SocketAddr, sync::atomic::AtomicBool, time::Duration};

fn error(e: chilpa_bluos::Error) -> Error {
    match e {
        chilpa_bluos::Error::Network => Error::Network,
        chilpa_bluos::Error::Answer => Error::Description,
        chilpa_bluos::Error::Refused(_) => Error::Protocol,
        chilpa_bluos::Error::Unsupported => Error::Unsupported,
        chilpa_bluos::Error::Silent => Error::Silent,
        chilpa_bluos::Error::Taken => Error::Taken,
        chilpa_bluos::Error::PairedWav => Error::PairedWav,
    }
}

/// The player a description address names; None when the address is some
/// other renderer's.
pub(crate) fn described(location: &str, limit: Duration) -> Option<Result<Device>> {
    chilpa_bluos::wire::located(location).map(|address| describe(address, limit))
}
/// The player at `address`, by its own answer.
pub fn describe(address: SocketAddr, limit: Duration) -> Result<Device> {
    let about = chilpa_bluos::describe(address, limit).map_err(error)?;
    let model = [about.brand, about.model].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" ");
    Ok(Device { id: about.id, name: about.name, model, kind: Kind::Bluos, address, description: chilpa_bluos::location(address) })
}
/// The description addresses of the players that answer within `window`.
pub fn players(window: Duration, running: &AtomicBool) -> Result<Vec<String>> {
    Ok(chilpa_bluos::search::players(window, running).map_err(error)?.into_iter().map(chilpa_bluos::location).collect())
}
/// The description address of a player whose address was typed by hand.
pub fn typed(address: &str) -> Option<String> { chilpa_bluos::wire::typed(address).map(chilpa_bluos::location) }

/// The formats a player fetches and decodes by itself. DSD, Opus and
/// Monkey's Audio are not among them.
fn plays(mime: &str) -> bool {
    matches!(crate::media_server::extension(mime), Some("flac" | "mp3" | "wav" | "m4a" | "aac" | "ogg" | "aiff"))
}
/// A player shows one line of what it is sent.
fn line(m: &Metadata) -> String { [m.artist.as_str(), m.title.as_str()].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" – ") }

pub struct Bluos(Session);
impl Bluos {
    pub fn connect(device: &Device) -> Result<Self> { Session::open(device.address).map(Self).map_err(error) }
}
impl RemoteTransport for Bluos {
    fn load(&mut self, url: &str, mime: &str, m: &Metadata) -> Result<()> {
        if !plays(mime) { return Err(Error::Unsupported); }
        let wav = crate::media_server::extension(mime) == Some("wav");
        self.0.load(Handed { url: url.into(), title: line(m), image: m.artwork.clone(), duration: m.duration, wav }).map_err(error)
    }
    fn loaded(&self) -> bool { self.0.loaded() }
    fn play(&mut self) -> Result<()> { self.0.play().map_err(error) }
    fn pause(&mut self) -> Result<()> { self.0.pause().map_err(error) }
    fn stop(&mut self) -> Result<()> { self.0.stop().map_err(error) }
    fn seek(&mut self, seconds: f64) -> Result<()> { self.0.seek(seconds).map_err(error) }
    fn volume(&mut self, level: f64) -> Result<()> { self.0.set_level((level.clamp(0.0, 1.0) * 100.0).round() as u8).map_err(error) }
    fn mute(&mut self, muted: bool) -> Result<()> { self.0.mute(muted).map_err(error) }
    fn status(&mut self) -> Result<Status> {
        let now = self.0.report().map_err(error)?;
        let state = if now.ended { State::Finished } else {
            match now.word { Word::Playing => State::Playing, Word::Connecting => State::Buffering, Word::Paused => State::Paused, Word::Stopped => State::Stopped }
        };
        Ok(Status {
            state, position: Some(now.position), duration: now.duration,
            volume: now.level.percent.map(|p| f64::from(p) / 100.0), muted: Some(now.level.muted), uri: None, transport: None, judged: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_player_is_sent_only_what_it_decodes() {
        for mime in ["audio/flac", "audio/mpeg", "audio/wav", "audio/mp4", "audio/aac", "audio/ogg", "audio/aiff"] { assert!(plays(mime), "{mime}"); }
        for mime in ["audio/x-dsf", "audio/x-dff", "audio/x-ape", "audio/opus", "application/octet-stream"] { assert!(!plays(mime), "{mime}"); }
    }
    #[test]
    fn a_track_never_begun_is_told_from_one_not_sent() {
        assert_eq!((error(chilpa_bluos::Error::Silent), error(chilpa_bluos::Error::Unsupported)), (Error::Silent, Error::Unsupported));
    }
    #[test]
    fn the_one_line_a_player_shows_has_no_stray_dash() {
        let named = |artist: &str, title: &str| line(&Metadata { artist: artist.into(), title: title.into(), ..Default::default() });
        assert_eq!((named("A", "B"), named("", "B")), ("A – B".to_string(), "B".to_string()));
    }
}
