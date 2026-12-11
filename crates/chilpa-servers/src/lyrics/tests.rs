//! The answers below follow the shapes the OpenSubsonic documentation and
//! Jellyfin's `LyricDto` give; no live server was asked.

use super::*;
use crate::model::Client;
use crate::net::testing::Canned;
use std::collections::BTreeMap;

const WAIT: Duration = Duration::from_secs(4);

fn client() -> Client {
    Client { version: "0.0.0".into(), platform: "Linux".into(), device: "desk".into(), id: "c0ffee".into() }
}

fn navidrome(versions: Vec<u32>) -> (Server, Credential) {
    let mut server = subsonic::server("http://music.lan:4533", client(), Vec::new(), vec![EXTENSION.into()]);
    server.details.extension_versions = BTreeMap::from([(EXTENSION.to_string(), versions)]);
    (server, Credential::Password { user: "lab".into(), password: "lab-password".into(), legacy: false })
}

fn jellyfin_lab() -> (Server, Credential) {
    (jellyfin::server("http://jf.lan:8096", client(), Vec::new(), "501512e000854c8d832d2f1d2a26a0a0"), Credential::Token { token: "token".into() })
}

fn subsonic_answer(lyrics: serde_json::Value) -> Vec<u8> {
    serde_json::json!({"subsonic-response": {"status": "ok", "version": "1.16.1", "openSubsonic": true, "lyricsList": lyrics}}).to_string().into_bytes()
}

#[test]
fn a_subsonic_server_gives_its_synced_lyrics_shifted_by_their_offset() {
    let (server, key) = navidrome(vec![1]);
    let net = Canned::new().answer(200, &subsonic_answer(serde_json::json!({"structuredLyrics": [
        {"lang": "und", "synced": false, "line": [{"value": "Plain first"}]},
        {"lang": "eng", "synced": true, "offset": -100, "displayTitle": "Song",
         "line": [{"start": 0, "value": "One"}, {"start": 61_500, "value": "Two"}]}
    ]})));
    let found = lyrics(&net, &server, &key, "tr 1", WAIT).unwrap();
    assert_eq!(found, Some(Lyrics::Lrc("[00:00.100]One\n[01:01.600]Two".into())), "a negative offset shows them later");
    let asked = net.asked();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].url.contains("/rest/getLyricsBySongId.view?") && asked[0].url.contains("&id=tr%201"), "{}", asked[0].url);
    assert_eq!(asked[0].timeout, WAIT);
}

#[test]
fn unsynced_subsonic_lyrics_come_as_plain_text() {
    let (server, key) = navidrome(vec![1, 2]);
    let net = Canned::new().answer(200, &subsonic_answer(serde_json::json!({"structuredLyrics": [
        {"lang": "xxx", "synced": false, "line": [{"value": "It's bugging me"}, {"value": "Grating me"}]}
    ]})));
    assert_eq!(lyrics(&net, &server, &key, "1", WAIT).unwrap(), Some(Lyrics::Plain("It's bugging me\nGrating me".into())));
}

#[test]
fn a_song_without_lyrics_is_none_and_a_server_that_does_not_offer_them_is_not_asked() {
    let (server, key) = navidrome(vec![1]);
    let empty = Canned::new().answer(200, &subsonic_answer(serde_json::json!({})));
    assert_eq!(lyrics(&empty, &server, &key, "1", WAIT).unwrap(), None);
    let missing = Canned::new().answer(200, br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":70,"message":"not found"}}}"#);
    assert_eq!(lyrics(&missing, &server, &key, "1", WAIT).unwrap(), None);
    let refused = Canned::new().answer(200, br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":40,"message":"wrong"}}}"#);
    assert!(matches!(lyrics(&refused, &server, &key, "1", WAIT), Err(Failure::Refused(_))), "a failure is not \"none\"");

    let (classic, key) = navidrome(Vec::new());
    let net = Canned::new();
    assert_eq!(lyrics(&net, &classic, &key, "1", WAIT).unwrap(), None);
    assert!(net.asked().is_empty(), "a name alone does not say getLyricsBySongId is there");
}

#[test]
fn jellyfin_gives_its_lyrics_in_ticks_and_404_when_it_has_none() {
    let (server, key) = jellyfin_lab();
    let net = Canned::new().answer(200, br#"{"Metadata":{"IsSynced":true,"Offset":0},"Lyrics":[{"Text":"One","Start":12000000},{"Text":"Two","Start":35500000}]}"#);
    assert_eq!(lyrics(&net, &server, &key, "abc", WAIT).unwrap(), Some(Lyrics::Lrc("[00:01.200]One\n[00:03.550]Two".into())));
    let asked = net.asked();
    assert_eq!(asked[0].url, "http://jf.lan:8096/Audio/abc/Lyrics");
    assert!(asked[0].headers.iter().any(|(k, v)| k == "Authorization" && v.contains("Token=\"token\"")));

    let plain = Canned::new().answer(200, br#"{"Metadata":{"IsSynced":false},"Lyrics":[{"Text":"One"},{"Text":"Two"}]}"#);
    assert_eq!(lyrics(&plain, &server, &key, "abc", WAIT).unwrap(), Some(Lyrics::Plain("One\nTwo".into())));
    let none = Canned::new().answer(404, b"");
    assert_eq!(lyrics(&none, &server, &key, "abc", WAIT).unwrap(), None);
    let off = Canned::new().silence();
    assert!(matches!(lyrics(&off, &server, &key, "abc", WAIT), Err(Failure::Unreachable(_))));
}

#[test]
fn plex_and_media_servers_are_not_asked() {
    let net = Canned::new();
    for kind in [Kind::Plex, Kind::Dlna] {
        let server = Server { kind, address: "http://plex.lan:32400".into(), client: client(), libraries: Vec::new(), details: Default::default() };
        assert_eq!(lyrics(&net, &server, &Credential::Anonymous, "1", WAIT).unwrap(), None);
    }
    assert!(net.asked().is_empty());
}
