//! A lossless track asked converted: the server turns it into Opus at a
//! bitrate, for a network that would not carry the original well.
//!
//! The server sends a conversion as it makes it, without a length, and
//! Chilpa's reader takes only what says how long it is (ADR-017). So the
//! whole conversion is fetched before anything plays it, and whoever asks
//! plays it as a file (`chilpa-api`'s `servers::convert`). Only the kinds
//! whose conversion is asked the same way everywhere offer it; Plex's goes
//! through a session of its own and a media server converts nothing.

use std::time::Duration;

use crate::model::{Credential, Failure, Kind, Server};
use crate::net::{Net, Request};
use crate::text::encode;
use crate::{jellyfin, subsonic};

/// The bitrates a track can be asked at, in kbps.
pub const BITRATES: [u16; 5] = [96, 128, 192, 256, 320];

/// Whether this kind of server converts a track when asked.
pub fn offered(kind: Kind) -> bool {
    matches!(kind, Kind::Subsonic | Kind::Jellyfin)
}

/// Whether a track of this codec is worth converting: only a lossless one.
/// A lossy one converted again only loses, and the library does not keep
/// its bitrate to compare.
pub fn worth_it(codec: Option<&str>) -> bool {
    codec.is_some_and(|codec| {
        matches!(codec.to_ascii_lowercase().as_str(), "flac" | "alac" | "wav" | "aiff" | "aif" | "ape" | "wv" | "wavpack" | "dsf" | "dff" | "dsd" | "pcm")
    })
}

/// The request for the track `id`, converted to Opus at `kbps`, given
/// `within` to arrive whole.
pub fn request(server: &Server, key: &Credential, id: &str, kbps: u16, within: Duration) -> Result<Request, Failure> {
    let (url, headers) = match server.kind {
        Kind::Subsonic => (subsonic::url(server, "stream", Some(key), &format!("&id={}&format=opus&maxBitRate={kbps}", encode(id)))?, Vec::new()),
        Kind::Jellyfin => (
            format!("{}/Audio/{}/stream.ogg?audioCodec=opus&audioBitRate={}&audioChannels=2", server.address, encode(id), u32::from(kbps) * 1000),
            jellyfin::headers(&server.client, Some(key)),
        ),
        Kind::Plex | Kind::Dlna => return Err(Failure::Unexpected(chilpa_i18n::t("this server does not convert tracks for Chilpa"))),
    };
    let mut request = Request::get(url, headers);
    request.timeout = within;
    Ok(request)
}

/// Asks for the conversion and takes it whole: Opus in Ogg, or why not.
/// A server that answers with an error in its own words says it; one that
/// sends something else did not convert.
pub fn fetch(net: &dyn Net, server: &Server, key: &Credential, id: &str, kbps: u16, within: Duration) -> Result<Vec<u8>, Failure> {
    let reply = net.send(&request(server, key, id, kbps, within)?).map_err(Failure::Unreachable)?;
    if (200..300).contains(&reply.status) && reply.body.starts_with(b"OggS") {
        return Ok(reply.body);
    }
    let said = match server.kind {
        Kind::Subsonic => subsonic::answer(&reply, subsonic::error_of).err(),
        _ => jellyfin::read(&reply).err(),
    };
    Err(said.unwrap_or_else(|| Failure::Unexpected(chilpa_i18n::t("the server did not send the track converted"))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Client;
    use crate::net::testing::Canned;

    fn client() -> Client {
        Client { version: "0.0.0".into(), platform: "Linux".into(), device: "desk".into(), id: "c0ffee".into() }
    }

    const WITHIN: Duration = Duration::from_secs(30);

    #[test]
    fn a_lossless_track_is_asked_as_opus_at_the_bitrate_and_taken_only_as_ogg() {
        let server = subsonic::server("http://192.168.1.20:4533", client(), Vec::new(), Vec::new());
        let key = Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false };
        let net = Canned::new().answer(200, b"OggS\0rest of the pages");
        assert_eq!(fetch(&net, &server, &key, "t 1", 192, WITHIN).unwrap(), b"OggS\0rest of the pages");
        let asked = net.asked();
        assert!(asked[0].url.contains("/rest/stream"), "{}", asked[0].url);
        assert!(asked[0].url.contains("&id=t%201&format=opus&maxBitRate=192"), "{}", asked[0].url);
        assert_eq!(asked[0].timeout, WITHIN);

        let refused = Canned::new().answer(200, br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":70,"message":"Not found"}}}"#);
        assert!(matches!(fetch(&refused, &server, &key, "t1", 192, WITHIN), Err(Failure::Unexpected(_))));
        let original = Canned::new().answer(200, b"fLaC\0the file as it is");
        assert!(fetch(&original, &server, &key, "t1", 192, WITHIN).is_err(), "the original is not a conversion");
    }

    #[test]
    fn jellyfin_is_asked_through_its_own_stream_and_plex_and_a_media_server_are_not_asked() {
        let server = jellyfin::server("http://192.168.1.21:8096", client(), Vec::new(), "u1");
        let key = Credential::Token { token: "tok".into() };
        let asked = request(&server, &key, "a1", 320, WITHIN).unwrap();
        assert_eq!(asked.url, "http://192.168.1.21:8096/Audio/a1/stream.ogg?audioCodec=opus&audioBitRate=320000&audioChannels=2");
        assert!(asked.headers.iter().any(|(name, value)| name == "Authorization" && value.contains("Token=\"tok\"")));
        let refused = Canned::new().answer(401, b"");
        assert!(matches!(fetch(&refused, &server, &key, "a1", 320, WITHIN), Err(Failure::Refused(_))));
        for kind in [Kind::Plex, Kind::Dlna] {
            assert!(!offered(kind));
            let server = Server { kind, ..server.clone() };
            assert!(request(&server, &key, "a1", 192, WITHIN).is_err());
        }
        assert!(offered(Kind::Subsonic) && offered(Kind::Jellyfin));
    }

    #[test]
    fn only_lossless_codecs_are_worth_converting() {
        for codec in ["flac", "FLAC", "alac", "wav", "aiff", "ape", "wv", "dsf"] {
            assert!(worth_it(Some(codec)), "{codec}");
        }
        for codec in [Some("mp3"), Some("aac"), Some("opus"), Some("vorbis"), None] {
            assert!(!worth_it(codec), "{codec:?}");
        }
    }
}
