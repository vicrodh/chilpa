//! Last.fm: an account allowed on its own site, and scrobbles.
//!
//! Every request to Last.fm is signed with the application's secret, which
//! cannot ship inside a program anyone can read. The requests go through
//! Chilpa's proxy, a Cloudflare Worker at api.chilpa.app, which adds the key
//! and the signature and hands the reply back as it came.
//!
//! Connecting is three steps: a request token and the page where the person
//! allows Chilpa; the person allows it; the token is traded for a session
//! key, which is the account from then on. Until they allow it, Last.fm
//! answers that the token is not authorized, which here means "later".

use super::queue::Service;
use super::{Failure, Kind, Listen};
use serde_json::{json, Map, Value};

/// Released builds carry this address, so it never changes; the worker
/// behind it can. It answers official builds, which sign their requests
/// (`service_signature`). A fork or a build of your own runs its own worker:
/// https://github.com/vicrodh/chilpa-api#forks
const PROXY: &str = "https://api.chilpa.app/lastfm";

/// Scrobbles in one request: Last.fm's own limit.
const BATCH: usize = 50;

/// How long to wait before trying again when the other side does not say.
const LATER_SECONDS: u64 = 60;

/// Last.fm as the scrobbler drives it.
pub(super) const SERVICE: Service = Service { label: "Last.fm", batch: BATCH, begin: Some(begin), check, submit };

/// A request token and the page where the person allows Chilpa.
fn begin(_: &str) -> Result<(String, String), Failure> {
    let reply = call("auth.getToken", Map::new())?;
    let token = reply.get("token").and_then(Value::as_str).unwrap_or_default();
    let link = reply.get("authUrl").and_then(Value::as_str).unwrap_or_default();
    if token.is_empty() || !link.starts_with("https://") {
        return Err(Failure::Later(LATER_SECONDS));
    }
    Ok((token.to_string(), link.to_string()))
}

/// Trades an allowed request token for the account: its user and session key.
fn check(token: &str) -> Result<(String, String), Failure> {
    let mut params = Map::new();
    params.insert("token".into(), json!(token));
    let reply = call("auth.getSession", params)?;
    let session = reply.get("session");
    let user = session.and_then(|s| s.get("name")).and_then(Value::as_str).unwrap_or_default();
    let key = session.and_then(|s| s.get("key")).and_then(Value::as_str).unwrap_or_default();
    if user.is_empty() || key.is_empty() {
        return Err(Failure::Token);
    }
    Ok((user.to_string(), key.to_string()))
}

fn submit(session: &str, kind: Kind, listens: &[Listen]) -> Result<(), Failure> {
    let (method, params) = request(session, kind, listens);
    call(method, params).map(|_| ())
}

/// The method and its parameters for a submission. A scrobble of several
/// numbers each field: `artist[0]`, `artist[1]`...
pub(super) fn request(session: &str, kind: Kind, listens: &[Listen]) -> (&'static str, Map<String, Value>) {
    let mut params = Map::new();
    params.insert("sk".into(), json!(session));
    let playing = kind == Kind::PlayingNow;
    for (i, l) in listens.iter().enumerate() {
        let key = |name: &str| if playing { name.to_string() } else { format!("{name}[{i}]") };
        params.insert(key("artist"), json!(l.artist));
        params.insert(key("track"), json!(l.track));
        if !l.release.is_empty() {
            params.insert(key("album"), json!(l.release));
        }
        if l.duration_ms > 0 {
            params.insert(key("duration"), json!((l.duration_ms / 1000).to_string()));
        }
        if let Some(n) = l.track_number {
            params.insert(key("trackNumber"), json!(n.to_string()));
        }
        if !l.recording_mbid.is_empty() {
            params.insert(key("mbid"), json!(l.recording_mbid));
        }
        if !playing {
            params.insert(key("timestamp"), json!(l.listened_at.to_string()));
        }
    }
    (if playing { "track.updateNowPlaying" } else { "track.scrobble" }, params)
}

/// What an error Last.fm answers with means.
fn failure(code: i64, message: &str) -> Failure {
    match code {
        // Not authorized yet: the person has not allowed it on the page.
        14 => Failure::Later(3),
        // An expired or unknown token, a session that is no longer valid.
        4 | 9 | 15 => Failure::Token,
        // The service is down or busy, or the rate limit.
        11 | 16 => Failure::Later(LATER_SECONDS),
        29 => Failure::Later(5 * 60),
        _ => Failure::Refused(message.to_string()),
    }
}

/// The address of the cover Last.fm shows for a song, the largest it gives.
/// `None` when it does not know the song or has no cover for it; an error when
/// that could not be asked: no network, a limit, the service failing.
pub(crate) fn track_cover(artist: &str, title: &str) -> Result<Option<String>, Failure> {
    let mut params = Map::new();
    params.insert("artist".into(), json!(artist));
    params.insert("track".into(), json!(title));
    params.insert("autocorrect".into(), json!("1"));
    match call("track.getInfo", params) {
        Ok(reply) => Ok(largest_image(&reply)),
        Err(Failure::Refused(_)) => Ok(None),
        Err(failure) => Err(failure),
    }
}

/// The songs Last.fm holds like this one, most alike first, at most
/// `limit`, as artist and title. Empty when it does not know the song;
/// `None` when it could not be asked.
pub(crate) fn similar_tracks(artist: &str, title: &str, limit: usize) -> Option<Vec<(String, String)>> {
    let mut params = Map::new();
    params.insert("artist".into(), json!(artist));
    params.insert("track".into(), json!(title));
    params.insert("autocorrect".into(), json!("1"));
    params.insert("limit".into(), json!(limit.clamp(1, 100).to_string()));
    let reply = match call("track.getSimilar", params) {
        Ok(reply) => reply,
        Err(Failure::Refused(_)) => return Some(Vec::new()),
        Err(_) => return None,
    };
    Some(similar_in(&reply))
}

/// The artist and title of each song a `track.getSimilar` reply lists.
fn similar_in(reply: &Value) -> Vec<(String, String)> {
    reply.pointer("/similartracks/track").and_then(Value::as_array).into_iter().flatten()
        .filter_map(|t| {
            let title = t["name"].as_str()?.trim();
            let artist = t.pointer("/artist/name").and_then(Value::as_str)?.trim();
            (!title.is_empty() && !artist.is_empty()).then(|| (artist.to_string(), title.to_string()))
        })
        .collect()
}

/// What Last.fm says of an artist: a short biography, where it came from,
/// and the artists it holds similar, most alike first. `None` when it does
/// not know the artist; an error when it could not be asked.
pub(crate) fn artist_info(name: &str) -> Result<Option<ArtistInfo>, ()> {
    let mut params = Map::new();
    params.insert("artist".into(), json!(name));
    params.insert("autocorrect".into(), json!("1"));
    let (status, body) = send("artist.getInfo", params).map_err(|_| ())?;
    info_in(status, &body)
}

/// An `artist.getInfo` reply. Error 6 is an artist Last.fm does not know;
/// any other refusal says nothing of the artist.
fn info_in(status: u64, reply: &Value) -> Result<Option<ArtistInfo>, ()> {
    if reply["error"] == 6 { return Ok(None); }
    let Some(artist) = reply.get("artist").filter(|_| (200..300).contains(&status)) else { return Err(()) };
    let summary = artist.pointer("/bio/summary").and_then(Value::as_str).unwrap_or_default();
    // The summary ends in an anchor back to Last.fm; the text is what is
    // before it.
    let bio = summary.split("<a ").next().unwrap_or_default().trim().to_string();
    let similar = artist.pointer("/similar/artist").and_then(Value::as_array).into_iter().flatten()
        .filter_map(|a| a["name"].as_str()).map(str::to_string).collect();
    Ok(Some(ArtistInfo { bio, similar, url: artist["url"].as_str().unwrap_or_default().to_string() }))
}

pub(crate) struct ArtistInfo {
    pub bio: String,
    pub similar: Vec<String>,
    pub url: String,
}

/// The last image of the album a `track.getInfo` reply carries: they come
/// from small to large. An empty address is how Last.fm says "none".
fn largest_image(reply: &Value) -> Option<String> {
    let images = reply.pointer("/track/album/image")?.as_array()?;
    let url = images.iter().rev().find_map(|i| i.get("#text")?.as_str().filter(|u| !u.is_empty()))?;
    // The address with nothing after the size is its placeholder star.
    (!url.contains("2a96cbd8b46e442fc41c2b86b821562f")).then(|| url.to_string())
}

/// One method through the proxy, with its parameters as JSON: the status
/// and the body it came with.
fn send(method: &str, params: Map<String, Value>) -> Result<(u64, Value), Failure> {
    let request = json!({
        "url": format!("{PROXY}/{method}"),
        "method": "POST",
        "headers": { "Content-Type": "application/json", "Accept": "application/json" },
        "body": Value::Object(params).to_string(),
    });
    let raw = chilpa_core::send_request(request.to_string().as_bytes(), None);
    let reply: Value = serde_json::from_slice(&raw).map_err(|_| Failure::Later(LATER_SECONDS))?;
    // No reply at all: the network, not Last.fm.
    if reply.get("error").is_some() {
        return Err(Failure::Later(LATER_SECONDS));
    }
    let status = reply.get("status").and_then(Value::as_u64).unwrap_or(0);
    let body: Value = reply.get("body").and_then(Value::as_str).and_then(|b| serde_json::from_str(b).ok()).unwrap_or_default();
    Ok((status, body))
}

/// The same, with what Last.fm or the proxy refused as a failure.
fn call(method: &str, params: Map<String, Value>) -> Result<Value, Failure> {
    let (status, body) = send(method, params)?;
    if let Some(code) = body.get("error").and_then(Value::as_i64) {
        let message = body.get("message").and_then(Value::as_str).unwrap_or_default();
        return Err(failure(code, message));
    }
    // The proxy's own refusal carries its reason as text.
    if let Some(why) = body.get("error").and_then(Value::as_str) {
        return Err(if status == 429 { Failure::Later(LATER_SECONDS) } else { Failure::Refused(why.to_string()) });
    }
    if status >= 500 || status == 0 {
        return Err(Failure::Later(LATER_SECONDS));
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listen(track: &str, at: i64) -> Listen {
        Listen {
            artist: "Aimer".into(),
            track: track.into(),
            release: "Sun Dance".into(),
            duration_ms: 263_400,
            track_number: Some(3),
            listened_at: at,
            ..Listen::default()
        }
    }

    #[test]
    fn only_an_artist_not_known_is_an_answer_without_one() {
        assert!(matches!(info_in(404, &json!({"error": 6, "message": "The artist you supplied could not be found"})), Ok(None)));
        for (status, body) in [(200, json!({"error": 8})), (403, json!({"error": "bad signature"})), (404, Value::Null), (200, Value::Null)] {
            assert!(info_in(status, &body).is_err(), "{status} {body}");
        }
        let found = info_in(200, &json!({"artist": {"bio": {"summary": "Singer. <a href=\"x\">More</a>"}}}));
        assert_eq!(found.ok().flatten().map(|info| info.bio).as_deref(), Some("Singer."));
    }

    #[test]
    fn a_scrobble_of_several_numbers_every_field() {
        let (method, p) = request("key", Kind::Import, &[listen("A", 10), listen("B", 20)]);
        assert_eq!(method, "track.scrobble");
        assert_eq!(p["sk"], "key");
        assert_eq!(p["track[1]"], "B");
        assert_eq!(p["timestamp[0]"], "10");
        assert_eq!(p["duration[0]"], "263", "in seconds");
        assert!(p.get("mbid[0]").is_none(), "an empty one is left out");
    }

    #[test]
    fn what_is_playing_is_named_plainly_and_has_no_moment() {
        let (method, p) = request("key", Kind::PlayingNow, &[listen("A", 10)]);
        assert_eq!(method, "track.updateNowPlaying");
        assert_eq!(p["track"], "A");
        assert!(p.get("timestamp").is_none());
    }

    #[test]
    #[ignore = "goes out to the proxy and Last.fm"]
    fn the_proxy_hands_out_a_request_token_and_the_page_to_allow_it() {
        let (token, link) = begin("").expect("the proxy answered");
        assert!(!token.is_empty());
        assert!(link.starts_with("https://www.last.fm/api/auth/"), "{link}");
        // Asking for the account before it is allowed is "not yet".
        assert_eq!(check(&token), Err(Failure::Later(3)));
    }

    #[test]
    fn not_allowed_yet_is_later_and_a_dead_session_is_the_account() {
        assert_eq!(failure(14, ""), Failure::Later(3));
        assert_eq!(failure(9, ""), Failure::Token);
        assert_eq!(failure(29, ""), Failure::Later(300));
        assert_eq!(failure(6, "Invalid parameters"), Failure::Refused("Invalid parameters".into()));
    }

    #[test]
    fn the_cover_of_a_song_is_the_largest_one_and_a_placeholder_is_none() {
        let reply = json!({"track": {"album": {"image": [
            {"#text": "https://a.b/34s/x.png", "size": "small"},
            {"#text": "https://a.b/300x300/x.png", "size": "extralarge"}]}}});
        assert_eq!(largest_image(&reply).as_deref(), Some("https://a.b/300x300/x.png"));
        let empty = json!({"track": {"album": {"image": [{"#text": "", "size": "small"}]}}});
        assert_eq!(largest_image(&empty), None);
        assert_eq!(largest_image(&json!({"track": {"name": "No album"}})), None);
        let star = json!({"track": {"album": {"image": [
            {"#text": "https://a.b/300x300/2a96cbd8b46e442fc41c2b86b821562f.png"}]}}});
        assert_eq!(largest_image(&star), None);
    }

    /// The shape of a `track.getSimilar` reply, trimmed to two songs and one
    /// without an artist.
    #[test]
    fn similar_songs_come_as_artist_and_title() {
        let reply = json!({"similartracks": {"track": [
            {"name": "Brave Shine", "match": 1.0, "artist": {"name": "Aimer"}},
            {"name": "Lemon ", "match": 0.8, "artist": {"name": " Kenshi Yonezu"}},
            {"name": "No one", "match": 0.5, "artist": {}}
        ], "@attr": {"artist": "Aimer"}}});
        assert_eq!(similar_in(&reply), [("Aimer".to_string(), "Brave Shine".to_string()), ("Kenshi Yonezu".to_string(), "Lemon".to_string())]);
        assert!(similar_in(&json!({"similartracks": {"track": []}})).is_empty());
    }
}
