use super::*;
use crate::model::Client;
use crate::net::testing::Canned;

fn client() -> Client {
    Client { version: "0.1.6".into(), platform: "Linux".into(), device: "desk".into(), id: "4f1c9a0b2d3e4f50".into() }
}

const HOME: &str = "http://192.168.1.20:4533";
const AWAY: &str = "https://music.example.org";
const OK: &[u8] = br#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#;

fn subsonic_at(address: &str) -> Server {
    let mut server = crate::subsonic::server(address, client(), Vec::new(), Vec::new());
    server.details.connections = vec![HOME.into(), AWAY.into()];
    server
}

fn password() -> Credential {
    Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false }
}

#[test]
fn away_from_home_the_other_address_is_used_and_home_again_once_it_answers() {
    let net = Canned::new().answer(200, OK);
    assert_eq!(elsewhere(&net, &subsonic_at(HOME), &password(), ""), Some(AWAY.to_string()));
    assert!(net.asked()[0].url.starts_with("https://music.example.org/rest/ping.view?"), "{}", net.asked()[0].url);
    assert_eq!(net.asked()[0].timeout, QUICK, "an address tried is given little time");

    let net = Canned::new().silence().answer(200, OK);
    let away = subsonic_at(AWAY);
    assert_eq!(back(&net, &away, &password(), ""), None, "home does not answer yet");
    assert_eq!(back(&net, &away, &password(), ""), Some(HOME.to_string()));
    assert!(net.asked().iter().all(|asked| asked.url.starts_with(HOME)), "only home is tried");

    let net = Canned::new();
    assert_eq!(back(&net, &subsonic_at(HOME), &password(), ""), None, "at home already");
    let mut alone = subsonic_at(HOME);
    alone.details.connections.clear();
    assert_eq!(elsewhere(&net, &alone, &password(), ""), None, "one address has nowhere else");
    assert!(net.asked().is_empty());
}

#[test]
fn a_jellyfin_address_gets_the_token_only_once_it_says_it_is_the_same_server() {
    let mut server = crate::jellyfin::server(AWAY, client(), Vec::new(), "u1");
    server.details.connections = vec![HOME.into(), AWAY.into()];
    let token = Credential::Token { token: "t0k".into() };
    let other = br#"{"Id":"someone-else","ProductName":"Jellyfin Server","Version":"10.10.7","ServerName":"Cafe"}"#;
    let ours = br#"{"Id":"ours","ProductName":"Jellyfin Server","Version":"10.10.7","ServerName":"Home"}"#;
    let net = Canned::new().answer(200, other).answer(200, b"false");
    assert_eq!(back(&net, &server, &token, "ours"), None, "another server at that address");
    assert!(net.asked().iter().all(|asked| !asked.headers.iter().any(|(_, value)| value.contains("t0k"))), "it never saw the token");

    let net = Canned::new().answer(200, ours).answer(200, b"false").answer(200, br#"{"Id":"ours"}"#);
    assert_eq!(back(&net, &server, &token, "ours"), Some(HOME.to_string()));
    assert!(net.asked()[2].url.ends_with("/System/Info"), "signed in, at last: {}", net.asked()[2].url);
}

#[test]
fn a_plex_address_that_names_another_machine_is_not_used() {
    let server = crate::plex::server("https://10-0-0-5.abc.plex.direct:32400", client(), Vec::new(), vec!["http://192.168.1.30:32400".into(), "https://10-0-0-5.abc.plex.direct:32400".into()]);
    let key = Credential::Plex { account: "acct".into(), server: "srv".into() };
    let net = Canned::new().answer(200, br#"{"MediaContainer":{"machineIdentifier":"other"}}"#);
    assert_eq!(back(&net, &server, &key, "m1"), None);
    let net = Canned::new().answer(200, br#"{"MediaContainer":{"machineIdentifier":"m1"}}"#).answer(200, br#"{"MediaContainer":{"Directory":[]}}"#);
    assert_eq!(back(&net, &server, &key, "m1"), Some("http://192.168.1.30:32400".to_string()));
}
