//! Against Navidrome 0.64.2's own answers, saved on 2026-09-28 from a lab
//! server with a synthetic library (CHD-0060 §4).
//!
//! The `koel/` answers were not captured: they are rebuilt from issue #79,
//! where koel v10.0.0 refused its API key. The anonymous extensions answer
//! is the reporter's body, byte for byte; the others take its shape with the
//! codes the report describes (10 without credentials, 70 for `tokenInfo`).

use super::*;
use crate::net::testing::Canned;

const AT: &str = "http://music.lan:4533";

fn client() -> Client {
    Client { version: "0.0.0".into(), platform: "Linux".into(), device: "desk".into(), id: "c0ffee".into() }
}

fn lab() -> (Server, Credential) {
    (server(AT, client(), Vec::new(), Vec::new()), Credential::Password { user: "lab".into(), password: "lab-password".into() })
}

fn query(url: &str, name: &str) -> Option<String> {
    url.split('?').nth(1)?.split('&').find_map(|pair| pair.strip_prefix(&format!("{name}=")).map(str::to_string))
}

#[test]
fn a_probe_reads_what_the_server_is_before_anyone_signs_in() {
    let net = Canned::new().file("navidrome/subsonic-ping-anonymous.json").file("navidrome/subsonic-extensions.json");
    let found = probe(&net, AT).unwrap();
    assert_eq!(found.product, "Navidrome 0.64.2");
    assert!(!found.api_key, "Navidrome 0.64.2 takes no API key");
    assert!(found.extensions.contains(&"songLyrics".to_string()));
    assert_eq!(found.extension_versions.get("songLyrics"), Some(&vec![1,2]));
    assert!(net.asked().iter().all(|r| query(&r.url, "u").is_none()), "nothing of mine went out");
}

#[test]
fn advertised_versions_are_canonical_and_unknown_extensions_are_preserved() {
    let response = serde_json::json!({"openSubsonicExtensions":[
        {"name":"songLyrics","versions":[2,1,2,-1,"3",null,0,4294967296u64]},
        {"name":"futureFeature","versions":[7]},
        {"name":"songLyrics","versions":[1]},
        {"name":"nameOnly"}, {"name":"","versions":[1]}
    ]});
    let found = extensions(&response);
    assert_eq!(found.get("songLyrics"), Some(&vec![1,2]));
    assert_eq!(found.get("futureFeature"), Some(&vec![7]));
    assert_eq!(found.get("nameOnly"), Some(&vec![]));
    let details = crate::Details { extension_versions:found, ..Default::default() };
    assert!(details.supports_extension("songLyrics",2));
    assert!(!details.supports_extension("songLyrics",3));
    let legacy: crate::Details = serde_json::from_str(r#"{"extensions":["songLyrics"]}"#).unwrap();
    assert_eq!(legacy.extensions,["songLyrics"]);
    assert!(!legacy.supports_extension("songLyrics",1));
}

#[test]
fn a_classic_server_or_failed_advertisement_does_not_enable_extensions() {
    for reply in [200,403,503] {
        let net = Canned::new().file("navidrome/subsonic-ping.json").answer(reply,b"{}");
        let signed = sign_in(&net,AT,"lab","lab-password",false).unwrap();
        assert!(signed.extension_versions.is_empty());
        assert!(signed.extensions.is_empty());
    }
}

#[test]
fn advertisement_failures_keep_their_operation_status() {
    for (status,expected) in [(404,ExtensionStatus::Unsupported),(501,ExtensionStatus::Unsupported),
        (401,ExtensionStatus::Refused),(403,ExtensionStatus::Forbidden),(503,ExtensionStatus::Unavailable)] {
        let net = Canned::new().answer(status,b"{}");
        let (result,versions) = advertisement(&net,AT,None);
        assert_eq!(result,expected);
        assert!(versions.is_empty());
    }
    let net = Canned::new().answer(200,br#"{"subsonic-response":{"status":"failed","error":{"code":50}}}"#);
    assert_eq!(advertisement(&net,AT,None).0,ExtensionStatus::Forbidden);
    let net = Canned::new().file("navidrome/subsonic-extensions.json");
    assert_eq!(advertisement(&net,AT,None).0,ExtensionStatus::Known);
}

#[test]
fn a_password_goes_out_only_as_a_salted_token_that_changes_every_time() {
    let net = Canned::new().file("navidrome/subsonic-ping.json").file("navidrome/subsonic-extensions.json");
    let signed = sign_in(&net, AT, "lab", "lab-password", false).unwrap();
    assert_eq!(signed.account, "lab");
    assert_eq!(signed.identity, "http://music.lan:4533|lab");
    assert_eq!(signed.product, "Navidrome 0.64.2");
    let asked = net.asked();
    for request in &asked {
        assert!(!request.url.contains("lab-password"), "{}", request.url);
        let (salt, token) = (query(&request.url, "s").unwrap(), query(&request.url, "t").unwrap());
        assert_eq!(token, format!("{:x}", Md5::digest(format!("lab-password{salt}").as_bytes())));
    }
    assert_ne!(query(&asked[0].url, "s"), query(&asked[1].url, "s"), "a fresh salt per request");
}

#[test]
fn a_wrong_password_is_refused_as_such() {
    let net = Canned::new().file("navidrome/subsonic-ping-wrong.json");
    assert!(matches!(sign_in(&net, AT, "lab", "nope", false), Err(Failure::Refused(_))));
}

#[test]
fn an_api_key_asks_the_server_whose_it_is() {
    let net = Canned::new()
        .answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","type":"lms","serverVersion":"3.81.0","openSubsonic":true}}"#)
        .answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","openSubsonic":true,"tokenInfo":{"username":"Me"}}}"#)
        .answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","openSubsonic":true,"openSubsonicExtensions":[{"name":"apiKeyAuthentication","versions":[1]}]}}"#);
    let signed = sign_in(&net, AT, "", "k3y", true).unwrap();
    assert_eq!((signed.account.as_str(), signed.product.as_str()), ("Me", "Lms 3.81.0"));
    let first = &net.asked()[0].url;
    assert_eq!(query(first, "apiKey").as_deref(), Some("k3y"));
    assert!(query(first, "u").is_none(), "with a key the user must not be sent (error 43)");
}

#[test]
fn an_api_key_without_a_verified_account_cannot_share_an_empty_identity() {
    for identity in [serde_json::Value::Null,serde_json::json!({}),serde_json::json!({"username":""}),
        serde_json::json!({"username":"  "}),serde_json::json!({"username":27})] {
        let reply = serde_json::json!({"subsonic-response":{"status":"ok","tokenInfo":identity}});
        let net = Canned::new().answer(200,br#"{"subsonic-response":{"status":"ok"}}"#)
            .answer(200,&serde_json::to_vec(&reply).unwrap());
        assert!(matches!(sign_in(&net,AT,"","fixture-key",true),Err(Failure::Unexpected(_))));
    }
}

#[test]
fn a_server_that_lists_its_extensions_only_to_a_signed_in_user_may_take_a_key() {
    let net = Canned::new().file("koel/subsonic-ping-anonymous.json").file("koel/subsonic-extensions-anonymous.json");
    let found = probe(&net, AT).unwrap();
    assert_eq!(found.product, "Koel v10.0.0");
    assert!(found.api_key, "an unread list does not say the key is refused: the ping with it decides");
    assert!(net.asked().iter().all(|r| query(&r.url, "u").is_none() && query(&r.url, "apiKey").is_none()), "nothing of mine went out");
    // A server that has no list at all takes no key.
    let net = Canned::new().file("koel/subsonic-ping-anonymous.json").answer(404, b"404 page not found");
    assert!(!probe(&net, AT).unwrap().api_key, "no extensions, no API key");
}

#[test]
fn an_api_key_on_a_server_without_token_info_belongs_to_the_user_typed() {
    let net = Canned::new()
        .file("koel/subsonic-ping.json")
        .file("koel/subsonic-tokeninfo-missing.json")
        .answer(200, br#"{"subsonic-response":{"status":"ok","type":"koel","serverVersion":"v10.0.0","openSubsonic":true,"openSubsonicExtensions":[]}}"#);
    let signed = sign_in(&net, AT, " me ", "k3y", true).unwrap();
    assert_eq!(signed.account, "me");
    assert_eq!(signed.identity, "http://music.lan:4533|me");
    assert_eq!(signed.product, "Koel v10.0.0");
    let asked = net.asked();
    assert_eq!(asked.len(), 3, "ping, tokenInfo, extensions");
    for request in &asked {
        assert_eq!(query(&request.url, "apiKey").as_deref(), Some("k3y"), "{}", request.url);
        assert!(query(&request.url, "u").is_none(), "with a key the user must not be sent (error 43): {}", request.url);
    }
}

#[test]
fn an_api_key_nobody_can_name_asks_for_the_user() {
    let net = Canned::new().file("koel/subsonic-ping.json").file("koel/subsonic-tokeninfo-missing.json");
    let said = sign_in(&net, AT, "  ", "k3y", true).err();
    assert_eq!(said, Some(Failure::Unexpected(chilpa_i18n::t("This server cannot tell whose API key this is. Go back and type your user name with the key."))));
    assert!(net.asked().iter().all(|r| query(&r.url, "u").is_none()), "the empty user is not sent either");
}

#[test]
fn a_server_that_does_not_say_it_is_open_subsonic_keeps_the_key_refused() {
    let refused = br#"{"subsonic-response":{"status":"failed","version":"1.15.0","error":{"code":10,"message":"Required parameter is missing."}}}"#;
    let net = Canned::new().answer(200, refused).answer(200, refused);
    assert!(!probe(&net, AT).unwrap().api_key, "an unread list is no reason to offer a key to a classic server");
}

#[test]
fn a_refused_key_is_said_as_a_key_not_as_a_password() {
    let refusal = |code: u32| format!(r#"{{"subsonic-response":{{"status":"failed","openSubsonic":true,"error":{{"code":{code},"message":"Refused."}}}}}}"#);
    let no_key = "This server does not take an API key. Go back and sign in with your user and password.";
    for (code, said) in [(10, no_key), (41, no_key), (42, no_key), (40, "the server did not accept this API key"), (44, "the server did not accept this API key")] {
        let net = Canned::new().answer(200, refusal(code).as_bytes());
        assert_eq!(sign_in(&net, AT, "me", "k3y", true).err(), Some(Failure::Refused(chilpa_i18n::t(said))), "error {code}");
    }
    let net = Canned::new().answer(200, refusal(40).as_bytes());
    let password = Some(Failure::Refused(chilpa_i18n::t("the server did not accept the user or the password")));
    assert_eq!(sign_in(&net, AT, "me", "secret", false).err(), password, "a password is still refused as one");
}

#[test]
fn only_a_server_without_token_info_lets_the_typed_user_name_the_key() {
    let net = Canned::new().file("koel/subsonic-ping.json").answer(404, b"404 page not found");
    assert_eq!(sign_in(&net, AT, "me", "k3y", true).unwrap().account, "me", "no such endpoint");
    let net = Canned::new().file("koel/subsonic-ping.json")
        .answer(200, br#"{"subsonic-response":{"status":"failed","openSubsonic":true,"error":{"code":10,"message":"Required parameter is missing."}}}"#);
    let no_key = Some(Failure::Refused(chilpa_i18n::t("This server does not take an API key. Go back and sign in with your user and password.")));
    assert_eq!(sign_in(&net, AT, "me", "k3y", true).err(), no_key, "a ping that ignored the key signs nobody in");
}

#[test]
fn the_catalogue_is_read_record_by_record_with_what_each_song_carries() {
    let (server, key) = lab();
    let net = Canned::new()
        .file("navidrome/subsonic-scan.json")
        .file("navidrome/subsonic-albums.json")
        .file("navidrome/subsonic-album-0.json")
        .file("navidrome/subsonic-album-1.json")
        .file("navidrome/subsonic-album-2.json")
        .file("navidrome/subsonic-album-3.json");
    let page = page(&net, &server, &key, None).unwrap();

    assert_eq!(page.tracks.len(), 12);
    assert_eq!(page.next, None, "four records are one page");
    let first = page.tracks.iter().find(|t| t.title == "First Song 1").unwrap();
    assert_eq!((first.artist.as_str(), first.album.as_str(), first.album_artist.as_str()), ("Lab Artist", "Lab Album One", "Lab Artist"));
    assert_eq!((first.codec.as_deref(), first.bits, first.rate, first.channels), (Some("flac"), Some(16), Some(44_100), Some(2)));
    assert_eq!(first.genres, vec!["Rock".to_string(), "Pop".to_string()]);
    assert_eq!(first.isrc.as_deref(), Some("USLAB0100001"));
    assert_eq!(first.recording_mbid.as_deref(), Some("22222221-2222-4222-8222-222222222222"));
    assert_eq!((first.number, first.disc, first.year, first.duration_ms), (Some(1), Some(1), Some(2001), 12_000));
    assert!(first.cover.as_deref().unwrap().starts_with("al-"), "the record's cover, not the disc's");
    assert!(first.complete, "Subsonic says the quality in the listing");

    let compiled = page.tracks.iter().find(|t| t.title == "Comp Track 1").unwrap();
    assert_eq!((compiled.artist.as_str(), compiled.album_artist.as_str()), ("Singer Uno", "Various Artists"));
    assert_eq!(compiled.codec.as_deref(), Some("alac"), "an m4a with a bit depth");
    let hires = page.tracks.iter().find(|t| t.title == "Hi-Res D2 T1").unwrap();
    assert_eq!((hires.bits, hires.rate, hires.disc), (Some(24), Some(96_000), Some(2)));
    let lossy = page.tracks.iter().find(|t| t.title == "Canción ñ 日本").unwrap();
    assert_eq!((lossy.codec.as_deref(), lossy.bits), (Some("opus"), None), "no bit depth: lossy");
    assert_eq!(page.tracks.iter().find(|t| t.title == "Segunda").unwrap().codec.as_deref(), Some("vorbis"));
}

#[test]
fn a_server_reading_its_own_library_is_waited_for() {
    let (server, key) = lab();
    let net = Canned::new().answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","scanStatus":{"scanning":true,"count":10}}}"#);
    assert!(matches!(page(&net, &server, &key, None), Err(Failure::Busy(_))));
}

#[test]
fn chosen_folders_are_walked_one_after_another() {
    let (mut server, key) = lab();
    server.libraries = vec!["1".into(), "7".into()];
    let net = Canned::new().file("navidrome/subsonic-scan.json").file("navidrome/subsonic-albums-end.json");
    let first = page(&net, &server, &key, None).unwrap();
    assert!(net.asked()[1].url.contains("musicFolderId=1"));
    let net = Canned::new().file("navidrome/subsonic-albums-end.json");
    let second = page(&net, &server, &key, first.next.as_deref()).unwrap();
    assert!(net.asked()[0].url.contains("musicFolderId=7"));
    assert_eq!(second.next, None);
}

#[test]
fn an_error_in_json_or_in_xml_is_read_as_what_it_says() {
    let (server, key) = lab();
    let net = Canned::new().file("navidrome/subsonic-album-missing.json");
    assert!(matches!(libraries(&net, &server, &key), Err(Failure::Unexpected(_))));
    let net = Canned::new().answer(200, br#"<?xml version="1.0"?><subsonic-response status="failed"><error code="40" message="Wrong"/></subsonic-response>"#);
    assert!(matches!(ping(&net, &server, &key), Err(Failure::Refused(_))));
    let net = Canned::new().answer(200, b"<html>not a subsonic server</html>");
    assert!(matches!(ping(&net, &server, &key), Err(Failure::Unexpected(_))));
    let net = Canned::new().silence();
    assert!(ping(&net, &server, &key).unwrap_err().is_unreachable());
    let mut moved = crate::net::Reply { status: 308, ..Default::default() };
    moved.headers.insert("location".into(), "https://music.example.org/".into());
    struct Once(crate::net::Reply);
    impl Net for Once {
        fn send(&self, _: &Request) -> Result<crate::net::Reply, String> { Ok(self.0.clone()) }
    }
    assert_eq!(ping(&Once(moved), &server, &key), Err(Failure::Moved("https://music.example.org/".into())));
}

#[test]
fn the_folders_are_its_libraries() {
    let (server, key) = lab();
    let net = Canned::new().file("navidrome/subsonic-folders.json");
    assert_eq!(libraries(&net, &server, &key).unwrap(), vec![Library { id: "1".into(), name: "Music Library".into() }]);
}

#[test]
fn a_stream_asks_for_the_original_and_names_its_extension() {
    let (server, key) = lab();
    let stream = stream(&server, &key, "2FeDG rs/x", Some("alac"));
    assert!(stream.url.starts_with("http://music.lan:4533/rest/stream.view?"));
    assert_eq!(query(&stream.url, "format").as_deref(), Some("raw"));
    assert_eq!(query(&stream.url, "id").as_deref(), Some("2FeDG%20rs%2Fx"));
    assert_eq!(stream.extension.as_deref(), Some("m4a"));
    assert!(!format!("{stream:?}").contains("t="), "its debug form keeps the credential out");
    let cover = cover(&server, &key, "al-1_2", 1200);
    assert_eq!(query(&cover.url, "size").as_deref(), Some("1200"));
}

#[test]
fn a_numeric_id_from_funkwhale_is_an_id_like_any_other() {
    let song = serde_json::json!({"id": 2059, "title": "Numbered", "albumId": 31, "duration": 60, "suffix": "mp3"});
    let t = track(&song, &serde_json::json!({})).unwrap();
    assert_eq!((t.id.as_str(), t.album_id.as_str(), t.codec.as_deref()), ("2059", "31", Some("mp3")));
}

#[test]
fn a_song_s_replaygain_is_what_its_tags_said_and_nothing_else() {
    let song = serde_json::json!({"id": "1", "title": "Song", "replayGain": {
        "trackGain": -7.5, "albumGain": -6.25, "trackPeak": 0.98, "albumPeak": 0, "baseGain": -3.0, "fallbackGain": -8.0}});
    let gain = replay_gain(&song);
    assert_eq!(gain, crate::model::ReplayGain { track: Some(-7.5), track_peak: Some(0.98), album: None, album_peak: None }, "a peak of 0 is no music, and the server's own gains are not the music's");
    let zeros = serde_json::json!({"replayGain": {"trackGain": 0, "trackPeak": 0, "albumGain": 0, "albumPeak": 0}});
    assert_eq!(replay_gain(&zeros), crate::model::ReplayGain::default(), "a server that fills in zeros said nothing");
    let navidrome = serde_json::json!({"replayGain": {"trackGain": -6.5, "albumGain": -6.8}});
    assert_eq!(replay_gain(&navidrome), crate::model::ReplayGain { track: Some(-6.5), album: Some(-6.8), ..Default::default() }, "gains without peaks are still gains");
    assert_eq!(replay_gain(&serde_json::json!({"replayGain": {}})), crate::model::ReplayGain::default(), "Navidrome sends an empty object for a song without tags");
    assert_eq!(replay_gain(&serde_json::json!({})), crate::model::ReplayGain::default());
}
