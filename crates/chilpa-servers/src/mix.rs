//! What a server offers to play after one of its tracks: the songs it holds
//! alike, by its own reckoning.
//!
//! - **Subsonic** answers `getSimilarSongs` with an artist, a record or a
//!   song id: songs of that artist and of artists like it. Navidrome draws
//!   them from its agents, so one without any answers none.
//! - **Jellyfin** answers `/Items/{id}/InstantMix`, its own "Instant Mix",
//!   drawn from the genres of the item.
//! - **Plex** and a media server are not asked: Chilpa reads no such list of
//!   theirs.
//!
//! Only ids come back: the tracks are already in the library from the sync,
//! and the caller finds them there.

use serde_json::Value;

use crate::model::{Credential, Failure, Kind, Server};
use crate::net::{Net, Request};
use crate::text::{encode, id, string};
use crate::{jellyfin, subsonic};

/// The most asked for in one request.
const MOST: usize = 100;

/// Whether Chilpa asks this kind of server for songs like one of its own.
pub fn offered(kind: Kind) -> bool {
    matches!(kind, Kind::Subsonic | Kind::Jellyfin)
}

/// Up to `count` ids of the server's tracks it holds like `track`, in its
/// order, never `track` itself. None is an empty list, also from a server
/// that no longer has `track`; an error is that the server could not be
/// asked.
pub fn similar(net: &dyn Net, server: &Server, key: &Credential, track: &str, count: usize) -> Result<Vec<String>, Failure> {
    match asked(net, server, key, track, count.clamp(1, MOST)) {
        Err(Failure::Gone(_)) => Ok(Vec::new()),
        other => other,
    }
}

fn asked(net: &dyn Net, server: &Server, key: &Credential, track: &str, count: usize) -> Result<Vec<String>, Failure> {
    let ids = match server.kind {
        Kind::Subsonic => {
            let url = subsonic::url(server, "getSimilarSongs", Some(key), &format!("&id={}&count={count}", encode(track)))?;
            let found = subsonic::send(net, Request::get(url, Vec::new()), none_known)?;
            listed(found.pointer("/similarSongs/song"), |song| id(song, "id"))
        }
        Kind::Jellyfin => {
            let url = format!(
                "{}/Items/{}/InstantMix?userId={}&limit={count}&EnableImages=false&EnableUserData=false",
                server.address,
                encode(track),
                encode(&server.details.user_id)
            );
            let found = jellyfin::ask(net, Request::get(url, jellyfin::headers(&server.client, Some(key))))?;
            listed(found.get("Items"), |item| string(item, "Type").filter(|t| t == "Audio").and(string(item, "Id")))
        }
        Kind::Plex | Kind::Dlna => Vec::new(),
    };
    let mut seen = std::collections::HashSet::new();
    Ok(ids.into_iter().filter(|id| id != track && seen.insert(id.clone())).take(count).collect())
}

fn listed(list: Option<&Value>, id_of: impl Fn(&Value) -> Option<String>) -> Vec<String> {
    list.and_then(Value::as_array).into_iter().flatten().filter_map(id_of).collect()
}

/// A server that does not know the song (70), or has no such call (0, as
/// koel and an older gonic answer), has nothing like it.
fn none_known(error: &Value) -> Failure {
    match error.get("code").and_then(Value::as_i64) {
        Some(70) | Some(0) => Failure::Gone(String::new()),
        _ => subsonic::error_of(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Client;
    use crate::net::testing::Canned;

    fn client() -> Client {
        Client { version: "0.1.6".into(), platform: "Linux".into(), device: "desk".into(), id: "4f1c9a0b2d3e4f50".into() }
    }

    #[test]
    fn a_subsonic_server_lists_songs_like_one_without_the_one_itself() {
        let server = subsonic::server("http://nd.lan:4533", client(), Vec::new(), Vec::new());
        let key = Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false };
        let similar_songs = br#"{"subsonic-response":{"status":"ok","version":"1.16.1","similarSongs":{"song":[
            {"id":"s2","title":"Two"},{"id":"seed","title":"Seed"},{"id":"s3","title":"Three"},{"id":"s2","title":"Two"}]}}}"#;
        let net = Canned::new()
            .answer(200, similar_songs)
            .answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","similarSongs":{}}}"#)
            .answer(200, br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":70,"message":"not found"}}}"#)
            .answer(200, br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":40,"message":"wrong"}}}"#);
        assert_eq!(similar(&net, &server, &key, "seed", 25).unwrap(), ["s2", "s3"]);
        assert_eq!(similar(&net, &server, &key, "seed", 25).unwrap(), Vec::<String>::new(), "none is empty");
        assert_eq!(similar(&net, &server, &key, "gone", 25).unwrap(), Vec::<String>::new(), "a song it no longer has");
        assert!(matches!(similar(&net, &server, &key, "seed", 25), Err(Failure::Refused(_))), "the sign-in still says so");
        let url = &net.asked()[0].url;
        assert!(url.contains("/rest/getSimilarSongs.view?") && url.contains("&id=seed&count=25"), "{url}");
    }

    #[test]
    fn jellyfin_answers_with_its_instant_mix_and_only_its_audio_counts() {
        let server = jellyfin::server("http://jf.lan:8096", client(), Vec::new(), "u1");
        let key = Credential::Token { token: "t".into() };
        let mix = br#"{"Items":[{"Id":"seed","Type":"Audio"},{"Id":"a1","Type":"Audio"},{"Id":"v1","Type":"MusicVideo"},{"Id":"a2","Type":"Audio"}],"TotalRecordCount":4}"#;
        let net = Canned::new().answer(200, mix);
        assert_eq!(similar(&net, &server, &key, "seed", 2).unwrap(), ["a1", "a2"]);
        assert_eq!(net.asked()[0].url, "http://jf.lan:8096/Items/seed/InstantMix?userId=u1&limit=2&EnableImages=false&EnableUserData=false");
    }

    #[test]
    fn plex_and_a_media_server_are_not_asked() {
        let server = crate::plex::server("http://pms.lan:32400", client(), Vec::new(), Vec::new());
        let net = Canned::new();
        assert!(similar(&net, &server, &Credential::Plex { account: "a".into(), server: "s".into() }, "1", 25).unwrap().is_empty());
        assert!(net.asked().is_empty());
        assert!(offered(Kind::Subsonic) && offered(Kind::Jellyfin) && !offered(Kind::Plex) && !offered(Kind::Dlna));
    }
}
