//! The play queue a server keeps for its user, to pick up on another
//! device: Subsonic's `savePlayQueue` and `getPlayQueue`. Only the server's
//! own tracks go in it, by id, with the one playing and where in it.
//! Jellyfin, Plex and a media server keep none Chilpa reads.
//!
//! The ids go in the body when the server takes a form (`formPost`), as a
//! playlist's do; otherwise in the address, and a queue that does not fit
//! there is refused before it goes out.

use serde_json::Value;

use crate::model::{Credential, Failure, Kind, Server};
use crate::net::{Net, Request};
use crate::subsonic::{self, playlists};
use crate::text::{id, number, string};

/// The most tracks sent or taken in.
pub const MOST: usize = 1_000;

/// A queue as the server keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    /// Its tracks' ids, in order.
    pub ids: Vec<String>,
    /// The one playing, when it says.
    pub current: Option<String>,
    /// Where in it, in milliseconds.
    pub position_ms: u64,
    /// The program that kept it, when it says.
    pub by: String,
}

/// Whether Chilpa keeps the queue on this kind of server.
pub fn offered(kind: Kind) -> bool {
    kind == Kind::Subsonic
}

/// The queue the server keeps; `None` when it keeps none, or has no such
/// call. An error is that it could not be asked.
pub fn kept(net: &dyn Net, server: &Server, key: &Credential) -> Result<Option<Kept>, Failure> {
    if !offered(server.kind) {
        return Ok(None);
    }
    let url = subsonic::url(server, "getPlayQueue", Some(key), "")?;
    let found = match subsonic::send(net, Request::get(url, Vec::new()), none_kept) {
        Err(Failure::Gone(_)) => return Ok(None),
        other => other?,
    };
    let Some(queue) = found.get("playQueue") else { return Ok(None) };
    let ids: Vec<String> = queue.get("entry").and_then(Value::as_array).into_iter().flatten().filter_map(|song| id(song, "id")).take(MOST).collect();
    if ids.is_empty() {
        return Ok(None);
    }
    Ok(Some(Kept {
        current: id(queue, "current").filter(|current| ids.contains(current)),
        position_ms: number(queue, "position").unwrap_or(0),
        by: string(queue, "changedBy").unwrap_or_default(),
        ids,
    }))
}

/// Keeps `ids` as the user's queue on the server, in place of what it kept.
/// `current` is the one playing, at `position_ms`. An empty queue is not
/// sent: the server would take it as clearing the one it keeps.
pub fn keep(net: &dyn Net, server: &Server, key: &Credential, ids: &[String], current: Option<&str>, position_ms: u64) -> Result<(), Failure> {
    if !offered(server.kind) || ids.is_empty() {
        return Err(Failure::Unexpected(chilpa_i18n::t("the queue has none of this server's tracks")));
    }
    let ids: Vec<String> = ids.iter().take(MOST).cloned().collect();
    let mut params = playlists::each("id", &ids);
    if let Some(current) = current.filter(|current| ids.iter().any(|id| id == current)) {
        params.push_str(&playlists::each("current", &[current.to_string()]));
        params.push_str(&format!("&position={position_ms}"));
    }
    subsonic::send(net, playlists::request(server, key, "savePlayQueue", &params)?, subsonic::error_of).map(|_| ())
}

/// Nothing kept (70), or no such call (0, as an older server answers).
fn none_kept(error: &Value) -> Failure {
    match error.get("code").and_then(Value::as_i64) {
        Some(0) | Some(70) => Failure::Gone(String::new()),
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

    fn key() -> Credential {
        Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false }
    }

    #[test]
    fn the_kept_queue_comes_back_with_the_one_playing_and_where() {
        let server = subsonic::server("http://nd.lan:4533", client(), Vec::new(), Vec::new());
        let kept_queue = br#"{"subsonic-response":{"status":"ok","version":"1.16.1","playQueue":{
            "current":"s2","position":61500,"changed":"2026-12-15T10:00:00Z","changedBy":"Another player",
            "entry":[{"id":"s1","title":"One"},{"id":"s2","title":"Two"},{"title":"No id"}]}}}"#;
        let net = Canned::new()
            .answer(200, kept_queue)
            .answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","playQueue":{}}}"#)
            .answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#)
            .answer(200, br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":70,"message":"none"}}}"#)
            .answer(200, br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":40,"message":"wrong"}}}"#);
        assert_eq!(
            kept(&net, &server, &key()).unwrap(),
            Some(Kept { ids: vec!["s1".into(), "s2".into()], current: Some("s2".into()), position_ms: 61_500, by: "Another player".into() })
        );
        assert_eq!(kept(&net, &server, &key()).unwrap(), None, "an empty queue is none");
        assert_eq!(kept(&net, &server, &key()).unwrap(), None, "nothing kept");
        assert_eq!(kept(&net, &server, &key()).unwrap(), None, "none, as an error");
        assert!(matches!(kept(&net, &server, &key()), Err(Failure::Refused(_))));
        assert!(net.asked()[0].url.contains("/rest/getPlayQueue.view?"), "{}", net.asked()[0].url);
    }

    #[test]
    fn a_queue_is_kept_in_the_address_or_in_a_form_as_the_server_takes_it() {
        let ok = br#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#;
        let plain = subsonic::server("http://nd.lan:4533", client(), Vec::new(), Vec::new());
        let net = Canned::new().answer(200, ok);
        keep(&net, &plain, &key(), &["s1".into(), "s 2".into()], Some("s 2"), 1_000).unwrap();
        let asked = &net.asked()[0];
        assert!(asked.url.contains("/rest/savePlayQueue.view?") && asked.url.ends_with("&id=s1&id=s%202&current=s%202&position=1000"), "{}", asked.url);

        let forms = subsonic::server("http://nd.lan:4533", client(), Vec::new(), vec!["formPost".into()]);
        let net = Canned::new().answer(200, ok);
        keep(&net, &forms, &key(), &["s1".into()], Some("elsewhere"), 1_000).unwrap();
        let asked = &net.asked()[0];
        assert_eq!(asked.method, "POST");
        assert_eq!(asked.body.as_ref().map(|(_, body)| body.as_slice()), Some(b"id=s1".as_slice()), "a playing track it does not hold is not named");

        let net = Canned::new();
        assert!(keep(&net, &plain, &key(), &[], None, 0).is_err(), "an empty queue would clear the server's");
        assert!(net.asked().is_empty());
    }
}
