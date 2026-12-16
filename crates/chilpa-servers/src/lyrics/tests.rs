//! The answers below follow the shapes the OpenSubsonic documentation and
//! Jellyfin's `LyricDto` give; no live server was asked. The saved ones with
//! words (`handmade-lyrics-*`) follow what Navidrome 0.64 and Jellyfin 10.11
//! build, in their sources, from a file whose lines carry word stamps.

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
    assert!(!asked[0].url.contains("enhanced"), "a server of version 1 is not asked for what it does not know: {}", asked[0].url);
    assert_eq!(asked[0].timeout, WAIT);
}

#[test]
fn a_subsonic_server_that_times_words_is_asked_for_them_and_gives_them_as_word_stamps() {
    let (server, key) = navidrome(vec![1, 2]);
    let net = Canned::new().file("navidrome/handmade-lyrics-enhanced.json");
    let found = lyrics(&net, &server, &key, "tr 1", WAIT).unwrap();
    let expected = [
        "[00:12.100]<00:12.100>Stay <00:12.700>until <00:13.300>morning",
        "[00:15.100]<00:15.100>A <00:15.400>naïve<00:16.000> <00:16.200>heart<00:17.100>",
        "[00:18.100]A line timed as a whole",
        "[00:21.100]These cues do not fit",
        "[00:24.100]<00:24.100>夜明け<00:24.700>まで",
    ];
    // The translation that comes first is not the lyrics sung; the backing
    // voice of the second line is left out, and the line whose cues run past
    // its text keeps its line timing.
    assert_eq!(found, Some(Lyrics::Lrc(expected.join("\n"))));
    let asked = net.asked();
    assert!(asked[0].url.contains("&id=tr%201&enhanced=true"), "{}", asked[0].url);
}

#[test]
fn a_space_timed_on_its_own_and_a_word_left_untimed_stay_in_the_line() {
    let (server, key) = navidrome(vec![1, 2]);
    let net = Canned::new().answer(200, &subsonic_answer(serde_json::json!({"structuredLyrics": [
        {"kind": "main", "lang": "eng", "synced": true,
         "line": [{"start": 0, "value": "Oh love you"}, {"start": 3000, "value": "Oh love love me"}],
         "cueLine": [
            {"index": 0, "start": 0, "end": 1400, "value": "Oh love you", "cue": [
                {"start": 0, "end": 300, "value": "Oh", "byteStart": 0, "byteEnd": 1},
                {"start": 300, "end": 500, "value": " ", "byteStart": 2, "byteEnd": 2},
                {"start": 500, "end": 700, "value": "lo", "byteStart": 3, "byteEnd": 4},
                {"start": 700, "end": 900, "value": "ve", "byteStart": 5, "byteEnd": 6},
                {"start": 900, "end": 1000, "value": " ", "byteStart": 7, "byteEnd": 7},
                {"start": 1000, "end": 1400, "value": "you", "byteStart": 8, "byteEnd": 10}]},
            {"index": 1, "start": 3000, "end": 4600, "value": "Oh love love me", "cue": [
                {"start": 3000, "end": 3300, "value": "Oh", "byteStart": 0, "byteEnd": 1},
                {"start": 3900, "end": 4300, "value": "love", "byteStart": 8, "byteEnd": 11},
                {"start": 4300, "end": 4600, "value": "me", "byteStart": 13, "byteEnd": 14}]}]}
    ]})));
    let expected = [
        "[00:00.000]<00:00.000>Oh<00:00.300> <00:00.500>lo<00:00.700>ve<00:00.900> <00:01.000>you<00:01.400>",
        "[00:03.000]<00:03.000>Oh<00:03.300> love <00:03.900>love <00:04.300>me<00:04.600>",
    ];
    assert_eq!(lyrics(&net, &server, &key, "1", WAIT).unwrap(), Some(Lyrics::Lrc(expected.join("\n"))));
}

#[test]
fn cues_that_do_not_fit_their_text_leave_the_line_timed_as_a_whole() {
    let cue = |from, to, start| Cue { from, to, start, end: None };
    assert_eq!(stamped("夜明け", &[cue(0, 1, 0)]), None, "through the middle of a character");
    assert_eq!(stamped("one two", &[cue(4, 7, 0), cue(0, 3, 500)]), None, "out of order");
    assert_eq!(stamped("one two", &[cue(0, 3, 500), cue(4, 7, 100)]), None, "back in time");
    assert_eq!(stamped("one", &[cue(0, 9, 0)]), None, "past the end");
    assert_eq!(stamped("one two", &[cue(3, 4, 0)]), None, "nothing but a space");
    assert_eq!(stamped("one two", &[cue(4, 7, 900)]).as_deref(), Some("one <00:00.900>two"), "an untimed word before the first stays");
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
fn jellyfin_gives_the_words_it_timed_and_a_line_without_cues_stays_timed_as_a_whole() {
    let (server, key) = jellyfin_lab();
    let net = Canned::new().file("jellyfin/handmade-lyrics-cues.json");
    let expected = [
        "[00:06.840]<00:06.840>Every<00:07.200> <00:07.560>night<00:07.870> <00:08.190>between<00:09.590>",
        "[00:09.590]<00:09.590>A <00:09.650>naïve<00:09.720> <00:09.750>heart<00:11.000>",
        "[00:11.000]A line timed as a whole",
        "[00:12.000]<00:12.000>夜明け<00:12.600>まで",
    ];
    assert_eq!(lyrics(&net, &server, &key, "abc", WAIT).unwrap(), Some(Lyrics::Lrc(expected.join("\n"))));
}

#[test]
fn a_jellyfin_position_counts_utf16_units() {
    // The clef takes two units and four bytes.
    let text = "\u{1D11E} la";
    assert_eq!(byte_of(text, 3), Some(5));
    assert_eq!(byte_of(text, 5), Some(7), "the end of the text");
    assert_eq!(byte_of(text, 1), None, "inside the clef");
    assert_eq!(byte_of(text, 6), None, "past the end");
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
