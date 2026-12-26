//! Against Navidrome 0.64.2's own answers, saved on 2026-09-28 from a lab
//! server with a synthetic library (CHD-0060 §4).
//!
//! The `koel/` answers were not captured: they are rebuilt from issue #79,
//! where koel v10.0.0 refused its API key. The anonymous extensions answer
//! is the reporter's body, byte for byte; the others take its shape with the
//! codes the report describes (10 without credentials, 70 for `tokenInfo`).
//!
//! The `handmade-` answers were not captured either: each is written from
//! the server's own source, read on 2026-12-11.
//!
//! - `koel/`: the envelope of `SubsonicResponse::buildEnvelope`; 70 for any
//!   endpoint koel has no route for (`SubsonicAwareErrorRenderer`), such as
//!   `getScanStatus`; records, songs and playlists as `AlbumResource`,
//!   `SongResource` and `PlaylistResource` write them, the owner being the
//!   account's email. The record's songs go under `song`, as the protocol
//!   has them: koel's `GetAlbumController` was not read.
//! - `airsonic-advanced/`: version 1.15.0 (`subsonic-rest-api.xsd`) in every
//!   answer (`JAXBWriter::createResponse`); 10 when the credentials are
//!   missing, then 30 for a client whose minor version is higher, both
//!   before signing in (`RESTRequestParameterProcessingFilter`).
//! - `supysonic/`: version 1.12.0 (`API_VERSION`); `authorize` reads `u` and
//!   `p` only, so a token without `p` is a missing parameter (10).
//!
//! Outside koel, the error messages are the protocol's words, not read from
//! the servers.

use super::*;
use crate::net::testing::Canned;
use crate::network_mark::tests::{cafe, from_overlay_network, home, home_from, knocks, nowhere, router_silent, HOME};
use crate::network_mark::use_system;

const AT: &str = "http://music.lan:4533";

fn client() -> Client {
    Client { version: "0.0.0".into(), platform: "Linux".into(), device: "desk".into(), id: "c0ffee".into() }
}

fn lab() -> (Server, Credential) {
    names();
    (server(AT, client(), Vec::new(), Vec::new()), Credential::Password { user: "lab".into(), password: "lab-password".into(), legacy: false })
}

/// The names of the LAN these tests sign in to, which no resolver is asked
/// about.
fn names() {
    use crate::network_mark::test_names::resolve;
    resolve("music.lan", 4533, vec!["192.168.1.20:4533".parse().unwrap()]);
    resolve("nas", 4533, vec!["192.168.1.30:4533".parse().unwrap()]);
    resolve("music.home.arpa", 80, vec!["192.168.1.31:80".parse().unwrap()]);
}

/// One sign-in through [`signed_in`] at a time.
static SIGNING_IN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Signs in as the window does when the user, asked, lets the password
/// itself go on any network: the token first, and the password itself only
/// when the server reads no token. The sign-in is not kept: what holds
/// the server is what the test builds its requests with.
fn signed_in(net: &dyn Net, address: &str, version: &str, user: &str, secret: &str, api_key: bool) -> Result<SignedIn, Failure> {
    // The servers and users a sign-in holds are one table for the whole
    // process (`password::HOLDS`), and these tests sign in as the same user
    // to the same server: one test's drop undid the hold another was
    // sending under. They take turns.
    let _turn = SIGNING_IN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    names();
    let attempt = Attempt::default();
    let anywhere = Itself::Send { networks: Vec::new(), any: true, attempt: attempt.clone() };
    match sign_in(net, address, version, user, secret, api_key, Itself::Ask)? {
        SignIn::Signed(signed) => Ok(signed),
        SignIn::TakesThePasswordItself => {
            let signed = sign_in(net, address, version, user, secret, api_key, anywhere);
            sign_in_dropped(address, user, &attempt);
            match signed? {
                SignIn::Signed(signed) => Ok(signed),
                SignIn::TakesThePasswordItself => panic!("the password itself was asked about once it was let go"),
            }
        }
    }
}

/// Why a request to `uri` does not go, as the program's gate asks (`pins`).
fn holds_back(uri: &str) -> Option<Failure> {
    pins(uri).err()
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
        let signed = signed_in(&net,AT,"","lab","lab-password",false).unwrap();
        assert!(signed.extension_versions.is_empty());
        assert!(signed.extensions.is_empty());
    }
}

#[test]
fn advertisement_failures_keep_their_operation_status() {
    for (status,expected) in [(404,ExtensionStatus::Unsupported),(501,ExtensionStatus::Unsupported),
        (401,ExtensionStatus::Refused),(403,ExtensionStatus::Forbidden),(503,ExtensionStatus::Unavailable)] {
        let net = Canned::new().answer(status,b"{}");
        let (result,versions) = advertisement(&net,AT,"",None);
        assert_eq!(result,expected);
        assert!(versions.is_empty());
    }
    let net = Canned::new().answer(200,br#"{"subsonic-response":{"status":"failed","error":{"code":50}}}"#);
    assert_eq!(advertisement(&net,AT,"",None).0,ExtensionStatus::Forbidden);
    let net = Canned::new().file("navidrome/subsonic-extensions.json");
    assert_eq!(advertisement(&net,AT,"",None).0,ExtensionStatus::Known);
}

#[test]
fn a_password_goes_out_only_as_a_salted_token_that_changes_every_time() {
    let net = Canned::new().file("navidrome/subsonic-ping.json").file("navidrome/subsonic-extensions.json");
    let signed = signed_in(&net, AT, "", "lab", "lab-password", false).unwrap();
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
    // An OpenSubsonic server's 40 is a mistyped password: it is not sent
    // again as itself, even inside the LAN.
    let net = Canned::new().file("navidrome/subsonic-ping-wrong.json");
    assert!(matches!(signed_in(&net, AT, "", "lab", "nope", false), Err(Failure::Refused(_))));
    assert_eq!(net.asked().len(), 1);
}

#[test]
fn an_api_key_asks_the_server_whose_it_is() {
    let net = Canned::new()
        .answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","type":"lms","serverVersion":"3.81.0","openSubsonic":true}}"#)
        .answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","openSubsonic":true,"tokenInfo":{"username":"Me"}}}"#)
        .answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","openSubsonic":true,"openSubsonicExtensions":[{"name":"apiKeyAuthentication","versions":[1]}]}}"#);
    let signed = signed_in(&net, AT, "", "", "k3y", true).unwrap();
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
        assert!(matches!(signed_in(&net,AT,"","","fixture-key",true),Err(Failure::Unexpected(_))));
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
    let signed = signed_in(&net, AT, "", " me ", "k3y", true).unwrap();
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
    let said = signed_in(&net, AT, "", "  ", "k3y", true).err();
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
        assert_eq!(signed_in(&net, AT, "", "me", "k3y", true).err(), Some(Failure::Refused(chilpa_i18n::t(said))), "error {code}");
    }
    let net = Canned::new().answer(200, refusal(40).as_bytes());
    let password = Some(Failure::Refused(chilpa_i18n::t("the server did not accept the user or the password")));
    assert_eq!(signed_in(&net, AT, "", "me", "secret", false).err(), password, "a password is still refused as one");
}

#[test]
fn only_a_server_without_token_info_lets_the_typed_user_name_the_key() {
    let net = Canned::new().file("koel/subsonic-ping.json").answer(404, b"404 page not found");
    assert_eq!(signed_in(&net, AT, "", "me", "k3y", true).unwrap().account, "me", "no such endpoint");
    let net = Canned::new().file("koel/subsonic-ping.json")
        .answer(200, br#"{"subsonic-response":{"status":"failed","openSubsonic":true,"error":{"code":10,"message":"Required parameter is missing."}}}"#);
    let no_key = Some(Failure::Refused(chilpa_i18n::t("This server does not take an API key. Go back and sign in with your user and password.")));
    assert_eq!(signed_in(&net, AT, "", "me", "k3y", true).err(), no_key, "a ping that ignored the key signs nobody in");
}

/// The `v` of every request a fake server was asked.
fn versions(net: &Canned) -> Vec<String> {
    net.asked().iter().map(|r| query(&r.url, "v").unwrap_or_default()).collect()
}

#[test]
fn a_server_older_than_the_version_asked_is_asked_in_its_own_from_then_on() {
    let net = Canned::new()
        .file("airsonic-advanced/handmade-ping-too-new.json")
        .file("airsonic-advanced/handmade-ping.json")
        .answer(404, b"");
    let signed = signed_in(&net, AT, "", "lab", "lab-password", false).unwrap();
    assert_eq!(versions(&net), ["1.16.1", "1.15.0", "1.15.0"], "refused as too new, asked again in its own, and the extensions in it too");
    assert_eq!(signed.protocol_version, "1.15.0");

    let (mut server, key) = lab();
    server.details.protocol_version = signed.protocol_version.clone();
    let net = Canned::new().file("airsonic-advanced/handmade-ping.json").file("navidrome/subsonic-folders.json");
    ping(&net, &server, &key).unwrap();
    libraries(&net, &server, &key).unwrap();
    assert_eq!(versions(&net), ["1.15.0", "1.15.0"]);
    assert_eq!(query(&stream(&server, &key, "1", None).unwrap().url, "v").as_deref(), Some("1.15.0"));
    assert_eq!(query(&cover(&server, &key, "1", 300).unwrap().url, "v").as_deref(), Some("1.15.0"));

    // A server kept before its version was read, or one that speaks more
    // than Chilpa, is asked in Chilpa's own.
    let kept: crate::Details = serde_json::from_str(r#"{"extensions":["songLyrics"]}"#).unwrap();
    assert_eq!(kept.protocol_version, "");
    server.details = kept;
    assert_eq!(query(&stream(&server, &key, "1", None).unwrap().url, "v").as_deref(), Some("1.16.1"));
    server.details.protocol_version = "1.17.0".into();
    assert_eq!(query(&stream(&server, &key, "1", None).unwrap().url, "v").as_deref(), Some("1.16.1"));
}

#[test]
fn a_probe_asks_in_the_version_the_server_said_even_when_it_refused() {
    // Airsonic-Advanced says its version in the refusal of a bare ping.
    let net = Canned::new().file("airsonic-advanced/handmade-ping-anonymous.json").answer(404, b"");
    probe(&net, AT).unwrap();
    assert_eq!(versions(&net), ["1.16.1", "1.15.0"]);
    // A server that checks the version before anything else is asked again.
    let net = Canned::new()
        .file("airsonic-advanced/handmade-ping-too-new.json")
        .file("airsonic-advanced/handmade-ping-anonymous.json")
        .answer(404, b"");
    probe(&net, AT).unwrap();
    assert_eq!(versions(&net), ["1.16.1", "1.15.0", "1.15.0"]);
    assert!(net.asked().iter().all(|r| query(&r.url, "u").is_none()), "nothing of mine went out");
}

#[test]
fn a_server_that_reads_no_token_is_signed_in_to_with_the_password_itself_once_the_user_says_so() {
    use_system(Some(home()));
    let net = Canned::new().file("supysonic/handmade-ping-token.json").file("supysonic/handmade-ping.json").answer(404, b"");
    // Not without asking: the token alone went, and the user is asked.
    let asked = sign_in(&net, LAN, "", " supy ", "lab-password", false, Itself::Ask).unwrap();
    assert!(matches!(asked, SignIn::TakesThePasswordItself));
    assert_eq!(net.asked().len(), 1);
    assert!(query(&net.asked()[0].url, "p").is_none(), "no password itself before the user says so");
    // Said, held to this network: it goes to the address it was read for.
    let here = network_here(LAN).unwrap();
    assert_eq!(here, HOME);
    let SignIn::Signed(signed) = sign_in(&net, LAN, "", " supy ", "lab-password", false, Itself::Send { networks: vec![here], any: false, attempt: Attempt::default() }).unwrap() else {
        panic!("the password itself was let go");
    };
    assert_eq!(pins(&net.asked()[1].url), Ok(Some(vec!["192.168.1.20:4533".parse().unwrap()])), "the sign-in goes where the network was read");
    assert_eq!(signed.key, Credential::Password { user: "supy".into(), password: "lab-password".into(), legacy: true });
    assert_eq!(signed.network.as_deref(), Some(HOME), "the network it was taken on");
    assert_eq!(signed.protocol_version, "1.12.0");
    let asked = net.asked();
    assert!(query(&asked[0].url, "t").is_some() && query(&asked[0].url, "p").is_none(), "the token first");
    for request in &asked[1..] {
        assert_eq!(query(&request.url, "p").as_deref(), Some("enc:6c61622d70617373776f7264"), "{}", request.url);
        assert!(query(&request.url, "t").is_none() && query(&request.url, "s").is_none(), "{}", request.url);
    }
    // Kept, every request after it goes the same way.
    let (mut server, _) = lab();
    server.address = LAN.into();
    server.details.protocol_version = signed.protocol_version.clone();
    server.details.password_networks = signed.network.into_iter().collect();
    let address = stream(&server, &signed.key, "1", None).unwrap().url;
    assert_eq!(query(&address, "p").as_deref(), Some("enc:6c61622d70617373776f7264"));
    assert!(query(&address, "t").is_none() && query(&address, "s").is_none());
    assert_eq!(query(&address, "v").as_deref(), Some("1.12.0"));
    // A password sealed before the form was asked goes as the token.
    let sealed: Credential = serde_json::from_str(r#"{"type":"password","user":"lab","password":"lab-password"}"#).unwrap();
    assert_eq!(sealed, Credential::Password { user: "lab".into(), password: "lab-password".into(), legacy: false });
}

#[test]
fn only_a_token_the_server_does_not_read_is_followed_by_the_password_and_the_clearer_refusal_is_said() {
    let failed = |code: u32| format!(r#"{{"subsonic-response":{{"status":"failed","version":"1.16.1","error":{{"code":{code},"message":"Refused."}}}}}}"#);
    let wrong = Some(Failure::Refused(chilpa_i18n::t("the server did not accept the user or the password")));
    for code in [10, 41, 42] {
        let net = Canned::new().answer(200, failed(code).as_bytes()).answer(200, failed(40).as_bytes());
        assert_eq!(signed_in(&net, AT, "", "lab", "nope", false).err(), wrong, "error {code}: the password itself was read and refused");
        assert_eq!(net.asked().len(), 2, "error {code}");
        assert!(query(&net.asked()[1].url, "p").is_some(), "error {code}");
    }
    let net = Canned::new().answer(200, failed(41).as_bytes()).answer(200, failed(41).as_bytes());
    let this_way = Some(Failure::Refused(chilpa_i18n::t("the server does not accept this way of signing in")));
    assert_eq!(signed_in(&net, AT, "", "lab", "pw", false).err(), this_way, "refused both ways: the token's refusal says why");
    // A bad key, a user without the right: the password would go out for
    // nothing.
    for code in [44, 50] {
        let net = Canned::new().answer(200, failed(code).as_bytes());
        assert!(matches!(signed_in(&net, AT, "", "lab", "nope", false), Err(Failure::Refused(_))), "error {code}");
        assert_eq!(net.asked().len(), 1, "error {code}: never with the password itself");
    }
    // An API key is never followed by a password.
    let net = Canned::new().answer(200, failed(41).as_bytes());
    assert!(signed_in(&net, AT, "", "lab", "k3y", true).is_err());
    assert_eq!(net.asked().len(), 1);
}

#[test]
fn a_token_called_wrong_is_followed_by_the_password_and_its_refusal_said_as_such() {
    // Airsonic-Advanced refuses an LDAP account's token as a wrong password.
    let wrong = br#"{"subsonic-response":{"status":"failed","version":"1.15.0","error":{"code":40,"message":"Wrong username or password."}}}"#;
    let net = Canned::new().answer(200, wrong).file("airsonic-advanced/handmade-ping.json").answer(404, b"");
    let signed = signed_in(&net, AT, "", "lab", "lab-password", false).unwrap();
    assert_eq!(signed.key, Credential::Password { user: "lab".into(), password: "lab-password".into(), legacy: true });
    assert_eq!(query(&net.asked()[1].url, "p").as_deref(), Some("enc:6c61622d70617373776f7264"));
    // Refused both ways: what the password itself was answered says why.
    let refusals: [(&[u8], &str); 2] = [
        (br#"{"subsonic-response":{"status":"failed","version":"1.15.0","error":{"code":40}}}"#, "the server did not accept the user or the password"),
        (br#"{"subsonic-response":{"status":"failed","version":"1.15.0","error":{"code":50}}}"#, "this user may not do that on the server"),
    ];
    for (second, said) in refusals {
        let net = Canned::new().answer(200, wrong).answer(200, second);
        assert_eq!(signed_in(&net, AT, "", "lab", "nope", false).err(), Some(Failure::Refused(chilpa_i18n::t(said))));
        assert_eq!(net.asked().len(), 2);
    }
}

#[test]
fn the_password_itself_goes_only_over_https_or_inside_the_lan() {
    // Plain http to the internet: anyone on the way could read it back,
    // and the sign-in says why it stops there.
    let wrong_pair = br#"{"subsonic-response":{"status":"failed","version":"1.15.0","error":{"code":40,"message":"Wrong username or password."}}}"#;
    let maybe = "The server did not accept the user or the password. If it takes only the password itself, Chilpa sends that only over https or inside your home network.";
    for address in ["http://music.example.org:4533", "http://203.0.113.4"] {
        let net = Canned::new().file("supysonic/handmade-ping-token.json").file("supysonic/handmade-ping.json");
        assert_eq!(signed_in(&net, address, "", "lab", "lab-password", false).err(), Some(password_held_back()), "{address}");
        assert_eq!(net.asked().len(), 1, "{address}");
        let net = Canned::new().answer(200, wrong_pair).file("airsonic-advanced/handmade-ping.json");
        assert_eq!(signed_in(&net, address, "", "lab", "lab-password", false).err(), Some(Failure::Refused(chilpa_i18n::t(maybe))), "{address}");
        assert_eq!(net.asked().len(), 1, "{address}");
    }
    for address in ["https://music.example.org", "http://192.168.0.69:4533", "http://[fd12::5]:4533", "http://nas:4533", "http://music.home.arpa"] {
        let net = Canned::new().file("supysonic/handmade-ping-token.json").file("supysonic/handmade-ping.json").answer(404, b"");
        let signed = signed_in(&net, address, "", "lab", "lab-password", false).unwrap();
        assert!(matches!(signed.key, Credential::Password { legacy: true, .. }), "{address}");
    }
}

#[test]
fn a_password_kept_as_itself_is_held_back_before_anything_goes_where_anyone_on_the_way_reads_it() {
    let key = Credential::Password { user: "kept-as-itself".into(), password: "lab-password".into(), legacy: true };
    let (mut server, _) = lab();
    use_system(Some(home()));
    server.address = LAN.into();
    server.details.password_networks = vec![HOME.into()];
    // Kept inside the LAN, it goes as it was signed in with.
    let net = Canned::new().file("supysonic/handmade-ping.json");
    ping(&net, &server, &key).unwrap();
    assert_eq!(query(&net.asked()[0].url, "p").as_deref(), Some("enc:6c61622d70617373776f7264"));
    // The same server reached at a plain http address outside: every use
    // of it says it needs a new sign-in, and nothing is asked.
    server.address = "http://music.example.org:4533".into();
    let (net, held) = (Canned::new(), Some(password_held_back()));
    assert_eq!(ping(&net, &server, &key).err(), held);
    assert_eq!(libraries(&net, &server, &key).err(), held);
    assert_eq!(page(&net, &server, &key, None).err(), held);
    assert_eq!(census(&net, &server, &key).err(), held);
    assert_eq!(playlists::playlists(&net, &server, &key, "lab").err(), held);
    assert_eq!(stream(&server, &key, "1", None).err(), held);
    assert_eq!(cover(&server, &key, "1", 300).err(), held);
    assert_eq!(crate::favorite::favor(&net, &server, &key, Rated::Track, "1", true).err(), held);
    assert_eq!(crate::rating::rate(&net, &server, &key, Rated::Track, "1", Some(4.0)).err(), held);
    assert_eq!(crate::report::count(&net, &server, &key, "1", 0).err(), held);
    assert_eq!(announcement(&net, &server, &key).0, ExtensionStatus::Unavailable);
    assert!(net.asked().is_empty(), "{:?}", net.asked());
}

/// A server's address in the LAN, which no resolver is asked about.
const LAN: &str = "http://192.168.1.20:4533";

/// A server at a plain http address in the LAN that takes only the password
/// itself, signed in to from `HOME`, as `user`. The holds are the
/// program's, so each test holds a user of its own.
fn at_home(user: &str) -> (Server, Credential) {
    let (mut server, _) = lab();
    server.address = LAN.into();
    server.details.password_networks = vec!["02:00:5e:10:00:01".into(), HOME.into()];
    (server, Credential::Password { user: user.into(), password: "lab-password".into(), legacy: true })
}

/// Every request a sync, a play, a cover and the watch make, with how each
/// went, after `net` was asked nothing else.
fn every_use(net: &Canned, server: &Server, key: &Credential) -> Vec<Option<Failure>> {
    vec![
        ping(net, server, key).err(),
        libraries(net, server, key).err(),
        page(net, server, key, None).err(),
        census(net, server, key).err(),
        playlists::playlists(net, server, key, "lab").err(),
        stream(server, key, "1", None).err(),
        cover(server, key, "1", 300).err(),
        crate::favorite::favor(net, server, key, Rated::Track, "1", true).err(),
        crate::report::count(net, server, key, "1", 0).err(),
    ]
}

#[test]
fn on_a_network_it_was_signed_in_from_the_password_itself_goes() {
    let (server, key) = at_home("home");
    use_system(Some(home()));
    let net = Canned::new().file("supysonic/handmade-ping.json");
    ping(&net, &server, &key).unwrap();
    assert_eq!(query(&net.asked()[0].url, "p").as_deref(), Some("enc:6c61622d70617373776f7264"));
    let address = stream(&server, &key, "1", None).unwrap().url;
    assert_eq!(query(&address, "p").as_deref(), Some("enc:6c61622d70617373776f7264"));
}

#[test]
fn on_another_network_the_password_itself_is_held_back_and_a_new_sign_in_is_asked_for() {
    let (server, key) = at_home("cafe");
    use_system(Some(cafe()));
    let net = Canned::new();
    let elsewhere = Failure::Refused(chilpa_i18n::t("This server takes the password itself, and Chilpa sends it only on the networks where you signed in. If this is your network, sign in again from it to add it."));
    for (at, failure) in every_use(&net, &server, &key).into_iter().enumerate() {
        assert_eq!(failure.as_ref(), Some(&elsewhere), "use {at}");
    }
    assert_eq!(announcement(&net, &server, &key).0, ExtensionStatus::Unavailable);
    assert!(net.asked().is_empty(), "nothing was asked: {:?}", net.asked());
}

#[test]
fn a_network_that_cannot_be_told_holds_the_password_itself_back() {
    let (server, key) = at_home("untold");
    use_system(None);
    let net = Canned::new();
    let unknown = Failure::Refused(chilpa_i18n::t("This server takes the password itself, and Chilpa cannot tell which network this computer is on, so it did not send it. If you trust this network, turn off “Send the password only on this network” for this server; it then goes on every network."));
    for (at, failure) in every_use(&net, &server, &key).into_iter().enumerate() {
        assert_eq!(failure.as_ref(), Some(&unknown), "use {at}");
    }
    assert!(net.asked().is_empty(), "nothing was asked: {:?}", net.asked());
    // A record from before the networks were kept has none: held back too.
    let (mut before, _) = lab();
    before.address = LAN.into();
    before.details = serde_json::from_str(r#"{"protocol_version":"1.12.0"}"#).unwrap();
    use_system(Some(home()));
    let key = Credential::Password { user: "kept-before-networks".into(), password: "lab-password".into(), legacy: true };
    assert!(matches!(ping(&net, &before, &key), Err(Failure::Refused(_))));
    assert!(net.asked().is_empty());
}

#[test]
fn with_the_switch_off_or_over_https_the_password_itself_goes_as_before() {
    let (mut server, key) = at_home("switched-off");
    use_system(None);
    server.details.password_any_network = true;
    let net = Canned::new().file("supysonic/handmade-ping.json");
    ping(&net, &server, &key).unwrap();
    assert_eq!(query(&net.asked()[0].url, "p").as_deref(), Some("enc:6c61622d70617373776f7264"), "any network in the LAN");
    // Outside the LAN over plain http it still never goes.
    server.address = "http://music.example.org:4533".into();
    assert_eq!(ping(&Canned::new(), &server, &key).err(), Some(password_held_back()));
    // Over https the switch is not asked.
    server.details.password_any_network = false;
    server.address = "https://music.example.org".into();
    let net = Canned::new().file("supysonic/handmade-ping.json");
    ping(&net, &server, &key).unwrap();
    assert_eq!(query(&net.asked()[0].url, "p").as_deref(), Some("enc:6c61622d70617373776f7264"));
    // A token is never held back for the network.
    let (server, token) = lab();
    let net = Canned::new().file("supysonic/handmade-ping.json");
    ping(&net, &server, &token).unwrap();
    assert!(query(&net.asked()[0].url, "t").is_some());
}

#[test]
fn where_the_networks_are_not_read_a_password_held_to_them_goes_as_with_the_switch_off() {
    use crate::network_mark::test_names::{read_nothing, resolve};
    // Judged as macOS and Windows are, at names of this test's own. The
    // network read is the café's, where a password held to home's would
    // never go.
    resolve("unread.lan", 4533, vec!["192.168.1.20:4533".parse().unwrap()]);
    resolve("unread-outside.lan", 4533, vec!["203.0.113.40:4533".parse().unwrap()]);
    read_nothing("unread.lan", 4533);
    read_nothing("unread-outside.lan", 4533);
    use_system(Some(cafe()));
    let (mut server, key) = at_home("unread");
    server.address = "http://unread.lan:4533".into();
    assert!(!server.details.password_any_network, "kept with the switch on");
    let net = Canned::new().file("supysonic/handmade-ping.json");
    ping(&net, &server, &key).unwrap();
    assert_eq!(pins(&net.asked()[0].url), Ok(Some(vec!["192.168.1.20:4533".parse().unwrap()])), "inside the LAN, as with the switch off");
    // A name of the LAN that resolves outside it: the password never goes.
    server.address = "http://unread-outside.lan:4533".into();
    assert_eq!(ping(&Canned::new(), &server, &key).err(), Some(password_held_back()));
    // A sign-in with the switch on keeps no network: none is read.
    assert!(network_here("http://unread.lan:4533").is_err(), "the window is told none");
    let attempt = Attempt::default();
    let net = Canned::new().file("supysonic/handmade-ping.json").answer(404, b"");
    let held = Itself::Send { networks: Vec::new(), any: false, attempt: attempt.clone() };
    let SignIn::Signed(signed) = sign_in(&net, "http://unread.lan:4533", "", "unread-sign-in", "lab-password", false, held).unwrap() else {
        panic!("the password itself was let go");
    };
    sign_in_dropped("http://unread.lan:4533", "unread-sign-in", &attempt);
    assert_eq!(signed.network, None, "no network is kept");
    assert_eq!(query(&net.asked()[0].url, "p").as_deref(), Some("enc:6c61622d70617373776f7264"));
}

#[test]
fn a_sign_in_keeps_the_network_only_for_the_password_itself_over_plain_http() {
    use_system(Some(home()));
    let net = Canned::new().file("navidrome/subsonic-ping.json").answer(404, b"");
    assert_eq!(signed_in(&net, LAN, "", "lab", "lab-password", false).unwrap().network, None, "a token");
    let net = Canned::new().file("supysonic/handmade-ping-token.json").file("supysonic/handmade-ping.json").answer(404, b"");
    assert_eq!(signed_in(&net, "https://music.example.org", "", "lab", "lab-password", false).unwrap().network, None, "over https");
}

#[test]
fn a_stream_is_asked_about_again_before_each_window() {
    // A stream asks with the same address for every window and every seek:
    // paused at home and played again at a café, it must not send the
    // password to whatever answers at that address there.
    let (mut server, key) = at_home("walker");
    use_system(Some(home()));
    let playing = stream(&server, &key, "1", None).unwrap();
    assert_eq!(holds_back(&playing.url), None, "at home it goes");
    use_system(Some(cafe()));
    let elsewhere = Failure::Refused(chilpa_i18n::t("This server takes the password itself, and Chilpa sends it only on the networks where you signed in. If this is your network, sign in again from it to add it."));
    assert_eq!(holds_back(&playing.url), Some(elsewhere), "the window after the move is held back");
    use_system(Some(home_from(nowhere)));
    assert!(matches!(holds_back(&playing.url), Some(Failure::Unreachable(_))), "no way to the server");
    use_system(Some(home()));
    assert_eq!(holds_back(&playing.url), None, "back home it goes again");
    // Only a stream that sends the password itself is asked about.
    use_system(Some(cafe()));
    let token = Credential::Password { user: "walker".into(), password: "lab-password".into(), legacy: false };
    assert_eq!(holds_back(&stream(&server, &token, "1", None).unwrap().url), None, "a token");
    assert!(holds_back(&playing.url.replace("/stream.view?", "/getCoverArt.view?")).is_some(), "every request with the password itself, not only a stream's");
    // With the switch turned off and kept, the stream at that address is
    // let go.
    server.details.password_any_network = true;
    settings_changed(LAN, "walker", &server.details);
    assert_eq!(holds_back(&playing.url), None, "the switch was turned off");
}

#[test]
fn a_password_held_to_a_network_goes_to_the_address_that_network_was_read_for() {
    let key = Credential::Password { user: "pinned".into(), password: "lab-password".into(), legacy: true };
    let (mut server, _) = lab();
    server.address = "http://localhost:4533/music".into();
    server.details.password_networks = vec!["loopback".into()];
    use_system(Some(home()));
    // The server is asked by its name; the connection goes to this
    // machine, by every address the name has for it, IPv4 first.
    let playing = stream(&server, &key, "1", None).unwrap();
    assert!(playing.url.starts_with("http://localhost:4533/music/rest/stream.view?"), "{}", playing.url);
    assert!(playing.headers.is_empty());
    let Ok(Some(to)) = pins(&playing.url) else { panic!("held to this machine") };
    assert!(to.iter().all(|to| to.ip().is_loopback() && to.port() == 4533), "{to:?}");
    assert!(to.windows(2).all(|pair| pair[0].is_ipv4() || pair[1].is_ipv6()), "IPv4 first: {to:?}");
    let net = Canned::new().file("supysonic/handmade-ping.json");
    ping(&net, &server, &key).unwrap();
    assert_eq!(pins(&net.asked()[0].url), Ok(Some(to)), "every request, as the stream");
    // A name with no IPv4 address is held back, and no new sign-in is asked.
    server.address = "http://[fd12::5]:4533".into();
    let net = Canned::new();
    let Err(Failure::Refused(why)) = ping(&net, &server, &key) else { panic!("an IPv6 address is held back") };
    assert!(why.contains("IPv4") && !why.contains("sign in"), "{why}");
    assert!(net.asked().is_empty());
}

#[test]
fn what_holds_the_password_back_is_said_as_it_is() {
    let (server, key) = at_home("said");
    let said = |system| {
        use_system(system);
        ping(&Canned::new(), &server, &key).unwrap_err()
    };
    // A server asleep, or no way to it, is a server that does not answer,
    // and nothing tells the user to turn the protection off.
    let down = said(Some(home_from(nowhere)));
    assert!(matches!(down, Failure::Unreachable(_)), "{down:?}");
    assert!(!down.to_string().contains("turn off"), "{down}");
    // Only a network that was read and is another one asks for a sign-in.
    let elsewhere = said(Some(cafe()));
    assert!(matches!(&elsewhere, Failure::Refused(why) if why.contains("If this is your network") && !why.contains("turn off")), "{elsewhere:?}");
    // A tunnel's far end cannot be told: held back, and the switch is
    // named, with what turning it off does.
    let tunnel = said(Some(home_from(from_overlay_network)));
    assert!(matches!(&tunnel, Failure::Refused(why) if why.contains("VPN") && why.contains("turn off") && why.contains("every network")), "{tunnel:?}");
    for mark in [crate::network_mark::Mark::NoIpv4, crate::network_mark::Mark::Unreadable] {
        let Failure::Refused(why) = password::why(mark.clone()) else { panic!("{mark:?} is held back") };
        assert!(why.contains("turn off") && why.contains("every network"), "{why}");
    }
}

#[test]
fn a_server_kept_with_a_token_is_never_moved_to_the_password_itself_by_an_answer() {
    // Whoever answers at the address can answer that the token is not read.
    let failed = |code: u32| format!(r#"{{"subsonic-response":{{"status":"failed","version":"1.16.1","error":{{"code":{code},"message":"Refused."}}}}}}"#);
    for address in [LAN, "https://music.example.org"] {
        for code in [10, 41, 42] {
            let net = Canned::new().answer(200, failed(code).as_bytes()).file("supysonic/handmade-ping.json");
            let said = sign_in(&net, address, "", "lab", "lab-password", false, Itself::Never).unwrap();
            assert!(matches!(said, SignIn::TakesThePasswordItself), "{address}, error {code}");
            assert_eq!(net.asked().len(), 1, "{address}, error {code}: nothing more is sent");
            assert!(query(&net.asked()[0].url, "p").is_none(), "{address}, error {code}");
        }
        // Its 40 is a mistyped password, said as one.
        let net = Canned::new().answer(200, failed(40).as_bytes()).file("supysonic/handmade-ping.json");
        let wrong = Failure::Refused(chilpa_i18n::t("the server did not accept the user or the password"));
        assert_eq!(sign_in(&net, address, "", "lab", "nope", false, Itself::Never).err(), Some(wrong), "{address}");
        assert_eq!(net.asked().len(), 1, "{address}");
    }
}

#[test]
fn a_password_itself_over_plain_http_goes_only_as_the_user_said() {
    use_system(Some(home()));
    let token_refused = Canned::new().file("supysonic/handmade-ping-token.json");
    assert!(matches!(sign_in(&token_refused, LAN, "", "lab", "lab-password", false, Itself::Ask).unwrap(), SignIn::TakesThePasswordItself));
    assert!(token_refused.asked().iter().all(|request| query(&request.url, "p").is_none()), "a fallback no one said yes to sends nothing more");
    // Said yes for a network this is not: nothing goes.
    let net = Canned::new().file("supysonic/handmade-ping.json");
    let attempt = Attempt::default();
    let elsewhere = Itself::Send { networks: vec!["0c:c4:7a:99:88:77".into()], any: false, attempt: attempt.clone() };
    assert!(matches!(sign_in(&net, LAN, "", "said-elsewhere", "lab-password", false, elsewhere), Err(Failure::Refused(_))));
    sign_in_dropped(LAN, "said-elsewhere", &attempt);
    // Nor where anyone on the way reads it, whatever was said.
    let anywhere = Itself::Send { networks: Vec::new(), any: true, attempt: Attempt::default() };
    assert_eq!(sign_in(&net, "http://203.0.113.4", "", "lab", "lab-password", false, anywhere).err(), Some(password_held_back()));
    assert!(net.asked().is_empty(), "{:?}", net.asked());
    // Over https it goes as before: nothing on the way reads it.
    let net = Canned::new().file("supysonic/handmade-ping-token.json").file("supysonic/handmade-ping.json").answer(404, b"");
    let SignIn::Signed(signed) = sign_in(&net, "https://music.example.org", "", "lab", "lab-password", false, Itself::Ask).unwrap() else { panic!("over https") };
    assert!(matches!(signed.key, Credential::Password { legacy: true, .. }));
}

#[test]
fn a_request_with_the_password_itself_goes_only_where_its_server_and_user_were_held() {
    use_system(Some(home()));
    let (mut server, key) = at_home("held");
    let playing = stream(&server, &key, "1", None).unwrap();
    assert_eq!(holds_back(&playing.url), None);
    let not_held = Some(password_held_back());
    // Built by nothing that holds it: the same address, another user; the
    // same user, another name for the address; or a literal address.
    assert_eq!(holds_back(&playing.url.replace("u=held", "u=other")), not_held, "another user");
    assert_eq!(holds_back(&playing.url.replace(LAN, "http://nas.lan:4533")), not_held, "another name");
    assert_eq!(holds_back("http://10.0.0.7:4533/rest/stream.view?u=held&p=enc:00&id=1"), not_held, "an address nothing holds");
    // With the switch off it is still held, and goes on any network.
    server.address = "http://192.168.1.21:4533".into();
    server.details.password_any_network = true;
    let anywhere = stream(&server, &key, "1", None).unwrap();
    use_system(Some(cafe()));
    assert_eq!(holds_back(&anywhere.url), None, "the switch is off");
    assert_eq!(pins(&anywhere.url), Ok(Some(vec!["192.168.1.21:4533".parse().unwrap()])), "and it goes to the address in the LAN");
    // A second stream of the same server lets go of nothing of the first.
    use_system(Some(home()));
    stream(&at_home("held").0, &key, "2", None).unwrap();
    assert_eq!(holds_back(&playing.url), None);
}

#[test]
fn a_paused_stream_reads_its_servers_settings_again_at_each_window() {
    let (server, key) = at_home("paused");
    use_system(Some(home()));
    let playing = stream(&server, &key, "1", None).unwrap();
    use_system(Some(cafe()));
    assert!(matches!(holds_back(&playing.url), Some(Failure::Refused(_))), "moved to the café");
    // Signed in again from the café: the paused track goes on.
    let mut details = server.details.clone();
    details.remember_network(crate::network_mark::tests::CAFE);
    settings_changed(LAN, "paused", &details);
    assert_eq!(holds_back(&playing.url), None, "a new sign-in from here");
    settings_changed(LAN, "paused", &server.details);
    assert!(holds_back(&playing.url).is_some(), "the café forgotten");
    settings_changed(LAN, "another", &details);
    assert!(holds_back(&playing.url).is_some(), "another account's settings are its own");
    // The switch turned off.
    settings_changed(LAN, "paused", &crate::Details { password_any_network: true, ..server.details.clone() });
    assert_eq!(holds_back(&playing.url), None, "the switch turned off");
}

#[test]
fn with_the_switch_off_a_name_of_the_lan_that_resolves_outside_it_is_held_back() {
    // `music` is a name of the LAN as written; at a café it can resolve to
    // an address on the internet, where plain http is read on the way.
    use crate::network_mark::test_names::resolve;
    let (on_the_internet, in_the_lan) = ("203.0.113.5:4533".parse().unwrap(), "192.168.1.20:4533".parse().unwrap());
    let key = Credential::Password { user: "any-network".into(), password: "lab-password".into(), legacy: true };
    let (mut server, _) = lab();
    server.address = "http://music:4533".into();
    server.details.password_any_network = true;
    resolve("music", 4533, vec![on_the_internet]);
    assert_eq!(stream(&server, &key, "1", None).err(), Some(password_held_back()), "nothing is built for it");
    resolve("music", 4533, vec![on_the_internet, in_the_lan]);
    let playing = stream(&server, &key, "1", None).unwrap();
    assert_eq!(pins(&playing.url), Ok(Some(vec![in_the_lan])), "only to its address in the LAN");
    resolve("music", 4533, vec![on_the_internet]);
    assert_eq!(holds_back(&playing.url), Some(password_held_back()), "a request built before the name moved");
    // A name that does not resolve now may later: the window asks again.
    resolve("music", 4533, Vec::new());
    assert!(matches!(holds_back(&playing.url), Some(Failure::Unreachable(_))));
}

#[test]
fn with_the_switch_off_a_sign_in_keeps_no_network() {
    use_system(Some(home()));
    let net = Canned::new().file("supysonic/handmade-ping.json").answer(404, b"");
    let attempt = Attempt::default();
    let anywhere = Itself::Send { networks: Vec::new(), any: true, attempt: attempt.clone() };
    let SignIn::Signed(signed) = sign_in(&net, LAN, "", "no-network-kept", "lab-password", false, anywhere).unwrap() else { panic!("let go") };
    assert_eq!(signed.network, None, "the network it was signed in to from is not one it is held to");
    sign_in_dropped(LAN, "no-network-kept", &attempt);
}

#[test]
fn a_sign_in_that_is_not_kept_leaves_the_servers_held_as_they_were() {
    let (server, key) = at_home("tried");
    use_system(Some(home()));
    let playing = stream(&server, &key, "1", None).unwrap();
    use_system(Some(cafe()));
    let kept = holds_back(&playing.url);
    assert!(matches!(kept, Some(Failure::Refused(_))), "the café is not one it was signed in from");
    let anywhere = |attempt: &Attempt| Itself::Send { networks: Vec::new(), any: true, attempt: attempt.clone() };
    let signing = || Canned::new().file("supysonic/handmade-ping.json").answer(404, b"");
    // Signed in again from the café with the switch off, then cancelled.
    let attempt = Attempt::default();
    assert!(matches!(sign_in(&signing(), LAN, "", "tried", "lab-password", false, anywhere(&attempt)), Ok(SignIn::Signed(_))));
    assert_eq!(holds_back(&playing.url), None, "while the sign-in is open, as it said");
    sign_in_dropped(LAN, "tried", &attempt);
    assert_eq!(holds_back(&playing.url), kept, "cancelled: as the server was kept");
    // A server nothing held before is let go of.
    let (new, attempt) = ("http://192.168.1.31:4533", Attempt::default());
    assert!(matches!(sign_in(&signing(), new, "", "tried", "lab-password", false, anywhere(&attempt)), Ok(SignIn::Signed(_))));
    sign_in_dropped(new, "tried", &attempt);
    assert_eq!(holds_back(&format!("{new}/rest/ping.view?u=tried&p=enc:00")), Some(password_held_back()));
    // Kept, it stays as it was kept.
    let attempt = Attempt::default();
    assert!(matches!(sign_in(&signing(), LAN, "", "tried", "lab-password", false, anywhere(&attempt)), Ok(SignIn::Signed(_))));
    settings_changed(LAN, "tried", &crate::Details { password_any_network: true, ..server.details.clone() });
    sign_in_dropped(LAN, "tried", &attempt);
    assert_eq!(holds_back(&playing.url), None, "kept with the switch off");
}

#[test]
fn a_neighbor_that_does_not_answer_is_knocked_at_and_waited_for_once_a_request() {
    let (server, key) = at_home("knocked-once");
    use_system(Some(home()));
    let playing = stream(&server, &key, "1", None).unwrap();
    // The router went silent: the address the stream went to, and then the
    // server's own addresses, are read with one deadline.
    let patience = std::time::Duration::from_millis(400);
    use_system(Some(router_silent(patience)));
    knocks();
    let started = std::time::Instant::now();
    assert!(matches!(holds_back(&playing.url), Some(Failure::Unreachable(_))), "it may answer later");
    assert_eq!(knocks(), 1, "the router, once");
    assert!(started.elapsed() < patience * 2, "waited for once: {:?}", started.elapsed());
}

#[test]
fn a_sign_in_let_go_of_before_it_gets_to_its_server_holds_nothing_and_sends_nothing() {
    use_system(Some(home()));
    let net = Canned::new().file("supysonic/handmade-ping.json").answer(404, b"");
    // Cancelled while its thread had not got to the server yet.
    let attempt = Attempt::default();
    sign_in_dropped(LAN, "let-go-first", &attempt);
    let anywhere = Itself::Send { networks: Vec::new(), any: true, attempt };
    assert_eq!(sign_in(&net, LAN, "", "let-go-first", "lab-password", false, anywhere).err(), Some(password_held_back()));
    assert!(net.asked().is_empty(), "{:?}", net.asked());
    assert_eq!(holds_back(&format!("{LAN}/rest/ping.view?u=let-go-first&p=enc:00")), Some(password_held_back()), "nothing holds it");
}

#[test]
fn a_removed_server_holds_nothing_and_a_request_nothing_holds_does_not_go() {
    let (server, key) = at_home("removed");
    use_system(Some(home()));
    let playing = stream(&server, &key, "1", None).unwrap();
    assert_eq!(pins(&playing.url), Ok(Some(vec!["192.168.1.20:4533".parse().unwrap()])));
    server_removed(LAN, "removed");
    assert_eq!(pins(&playing.url), Err(password_held_back()), "removed, its paused stream goes nowhere");
    let net = Canned::new().file("supysonic/handmade-ping.json");
    assert_eq!(net.send(&Request::get(playing.url.clone(), Vec::new())).err(), Some(password_held_back().to_string()));
    assert!(net.asked().is_empty());
}

#[test]
fn a_version_read_before_signing_in_is_asked_in_from_the_first_request() {
    // Airsonic-Advanced at 1.15.0: no request refused as too new.
    let net = Canned::new().file("airsonic-advanced/handmade-ping.json").answer(404, b"");
    let signed = signed_in(&net, AT, "1.15.0", "lab", "lab-password", false).unwrap();
    assert_eq!((versions(&net), signed.protocol_version.as_str()), (vec!["1.15.0".to_string(), "1.15.0".to_string()], "1.15.0"));
    // A server whose refusal of a newer version does not say its own can
    // still be signed in to, in the version its probe read.
    let net = Canned::new().answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.13.0"}}"#).answer(404, b"");
    let signed = signed_in(&net, AT, "1.13.0", "lab", "lab-password", false).unwrap();
    assert_eq!((versions(&net)[0].as_str(), signed.protocol_version.as_str()), ("1.13.0", "1.13.0"));
    let net = Canned::new().answer(200, br#"{"subsonic-response":{"status":"failed","error":{"code":30,"message":"Incompatible version"}}}"#);
    assert!(signed_in(&net, AT, "", "lab", "lab-password", false).is_err(), "without it, no way in");
}

#[test]
fn a_server_that_stops_answering_the_password_says_so() {
    let net = Canned::new().file("supysonic/handmade-ping-token.json").silence();
    let Err(failure) = signed_in(&net, AT, "", "lab", "lab-password", false) else { panic!("a server that stops answering cannot sign in") };
    assert!(failure.is_unreachable(), "{failure:?}");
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
fn a_server_without_a_scan_status_is_synced_and_still_counted() {
    let (server, key) = lab();
    // Its songs are counted before the records are read; the census after
    // them is the other count, so the page counts nothing after.
    let albums = "koel/handmade-albums.json";
    let net = Canned::new().file("koel/handmade-scan-status-missing.json").file(albums).file(albums).file("koel/handmade-album.json");
    let first = page(&net, &server, &key, None).unwrap();
    assert_eq!((first.tracks.len(), first.next.as_deref(), first.partial, first.counted), (2, None, false, Some(2)));
    assert_eq!(net.asked().len(), 4);
    assert_eq!(first.tracks[0].codec.as_deref(), Some("flac"));
    // It cannot say whether it is reading, and its records are counted
    // anyway: the count can only keep tracks in.
    let net = Canned::new().file("koel/handmade-scan-status-missing.json").file("koel/handmade-albums.json");
    assert_eq!(census(&net, &server, &key), Ok(2));
    // An older server without the endpoint answers HTTP 404; Supysonic
    // keeps it for admins (50).
    let admins = br#"{"subsonic-response":{"status":"failed","version":"1.12.0","error":{"code":50,"message":"Admin restricted"}}}"#;
    for (status, body) in [(404, &b"Not Found"[..]), (200, &admins[..])] {
        let net = Canned::new().answer(status, body).file(albums).file(albums).file("koel/handmade-album.json");
        let read = page(&net, &server, &key, None).unwrap();
        assert_eq!((read.tracks.len(), read.partial, read.counted), (2, false, Some(2)), "HTTP {status}");
        let net = Canned::new().answer(status, body).file("koel/handmade-albums.json");
        assert_eq!(census(&net, &server, &key), Ok(2), "HTTP {status}");
    }
    let net = Canned::new().file("navidrome/subsonic-scan.json").file("navidrome/subsonic-albums.json");
    assert_eq!(census(&net, &server, &key), Ok(12));
}

#[test]
fn a_server_that_cannot_say_it_is_reading_is_counted_once_before_its_first_page() {
    let (mut server, key) = lab();
    server.libraries = vec!["1".into(), "7".into()];
    // Both folders, before the first is read.
    let net = Canned::new()
        .file("koel/handmade-scan-status-missing.json")
        .file("navidrome/subsonic-albums.json")
        .file("navidrome/subsonic-albums-end.json")
        .file("navidrome/subsonic-albums-end.json");
    let first = page(&net, &server, &key, None).unwrap();
    assert_eq!((first.counted, net.asked().len()), (Some(12), 4));
    // The last page counts nothing: the census does, once.
    let net = Canned::new().file("navidrome/subsonic-albums-end.json");
    let last = page(&net, &server, &key, first.next.as_deref()).unwrap();
    assert_eq!((last.counted, last.next.as_deref(), last.partial, net.asked().len()), (None, None, false, 1));
    // One that can say is not counted while it is read.
    let net = Canned::new().file("navidrome/subsonic-scan.json").file("navidrome/subsonic-albums-end.json");
    assert_eq!((page(&net, &server, &key, None).unwrap().counted, net.asked().len()), (None, 2));
}

#[test]
fn a_record_that_says_no_song_count_is_told_from_one_that_says_none() {
    let (server, key) = lab();
    let net = Canned::new().answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","albumList2":{"album":[{"id":"1","songCount":3},{"id":"2"},{"id":"3","songCount":0}]}}}"#);
    assert_eq!(count(&net, &server, &key), Ok((3, 1)));
}

/// These stopped the sync before `getScanStatus` became a courtesy, and
/// still must: only HTTP 404 or 501, and the server's own 50 or 70, say it
/// cannot tell.
#[test]
fn a_scan_status_answered_by_anything_but_the_server_stops_the_sync() {
    let (server, key) = lab();
    let answers: [(u16, &[u8]); 4] = [
        // A proxy in front of a server that is down.
        (502, b"<html><head><title>502 Bad Gateway</title></head><body><center><h1>502 Bad Gateway</h1></center></body></html>"),
        // A sign-in page in front of the server.
        (200, b"<!DOCTYPE html><html><body><form action=\"/login\"><input name=\"password\"></form></body></html>"),
        // An error of the server's own that is not "no such thing".
        (200, br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":0,"message":"database is locked"}}}"#),
        (200, br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":40,"message":"Wrong username or password"}}}"#),
    ];
    for (status, body) in answers {
        let net = Canned::new().answer(status, body).file("koel/handmade-albums.json").file("koel/handmade-album.json");
        let failure = page(&net, &server, &key, None).unwrap_err();
        assert!(!failure.is_unreachable() && net.asked().len() == 1, "HTTP {status}: {failure:?}");
        let net = Canned::new().answer(status, body).file("koel/handmade-albums.json");
        assert!(census(&net, &server, &key).is_err() && net.asked().len() == 1, "HTTP {status}");
    }
    assert!(page(&Canned::new().silence(), &server, &key, None).unwrap_err().is_unreachable());
}

#[test]
fn a_record_gone_since_it_was_listed_is_left_out_and_the_page_is_partial() {
    let (server, key) = lab();
    let net = Canned::new()
        .file("navidrome/subsonic-scan.json")
        .file("navidrome/subsonic-albums.json")
        .file("navidrome/subsonic-album-0.json")
        .file("navidrome/subsonic-album-1.json")
        .file("navidrome/subsonic-album-missing.json")
        .file("navidrome/subsonic-album-3.json");
    let read = page(&net, &server, &key, None).unwrap();
    assert!(read.partial, "the sync then takes nothing out");
    assert_eq!(read.tracks.len(), 9, "the records after it are read too");
    assert!(read.tracks.iter().all(|t| t.album != "Lab Compilation"));
    // Anything else is not the record's: it still ends the sync.
    let answers: [&[u8]; 3] = [
        br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":40,"message":"Wrong username or password"}}}"#,
        br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":0,"message":"database is locked"}}}"#,
        b"<html><body><h1>502 Bad Gateway</h1></body></html>",
    ];
    for body in answers {
        let net = Canned::new().file("navidrome/subsonic-scan.json").file("navidrome/subsonic-albums.json").answer(200, body).file("navidrome/subsonic-album-1.json");
        let failure = page(&net, &server, &key, None).unwrap_err();
        assert!(!failure.is_unreachable() && net.asked().len() == 3, "{failure:?}");
    }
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
    let stream = stream(&server, &key, "2FeDG rs/x", Some("alac")).unwrap();
    assert!(stream.url.starts_with("http://music.lan:4533/rest/stream.view?"));
    assert_eq!(query(&stream.url, "format").as_deref(), Some("raw"));
    assert_eq!(query(&stream.url, "id").as_deref(), Some("2FeDG%20rs%2Fx"));
    assert_eq!(stream.extension.as_deref(), Some("m4a"));
    assert!(!format!("{stream:?}").contains("t="), "its debug form keeps the credential out");
    let cover = cover(&server, &key, "al-1_2", 1200).unwrap();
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

#[test]
fn a_song_names_its_composers_its_work_and_its_movement() {
    // The shape of OpenSubsonic's `Child`, as Navidrome 0.66 writes it.
    let song = serde_json::json!({
        "id": "1", "title": "Allegro",
        "contributors": [
            {"role": "composer", "artist": {"id": "a", "name": "Composer"}},
            {"role": "conductor", "artist": {"id": "b", "name": "Conductor"}},
            {"role": "performer", "subRole": "Orchestra", "artist": {"id": "c", "name": "Philharmonic"}},
            {"role": "performer", "artist": {"id": "d", "name": "Player"}}
        ],
        "works": [{"name": ""}, {"name": "Symphony", "musicBrainzId": "w-1"}],
        "movements": [{"name": "Allegro", "number": 1, "count": 4}]
    });
    let read = track(&song, &serde_json::json!({})).unwrap();
    assert_eq!(read.credits, crate::model::Credits {
        composers: vec!["Composer".into()],
        roles: [("composer", "Composer"), ("conductor", "Conductor"), ("Orchestra", "Philharmonic"), ("performer", "Player")]
            .map(|(role, name)| (role.to_string(), name.to_string())).to_vec(),
        work: Some("Symphony".into()),
        work_mbid: Some("w-1".into()),
        movement: Some("Allegro".into()),
        movement_number: Some(1),
        movement_total: Some(4),
    });
    let older = track(&serde_json::json!({"id": "1", "title": "Allegro"}), &serde_json::json!({})).unwrap();
    assert_eq!(older.credits, crate::model::Credits::default());
}

#[test]
fn a_song_says_whether_it_is_explicit_and_an_empty_word_says_nothing() {
    // OpenSubsonic's `explicitStatus`: "explicit", "clean" or "".
    let said = |song: serde_json::Value| track(&song, &serde_json::json!({"id": "al", "explicitStatus": "explicit"})).unwrap().explicit;
    assert_eq!(said(serde_json::json!({"id": "1", "explicitStatus": "explicit"})), Some(true));
    assert_eq!(said(serde_json::json!({"id": "1", "explicitStatus": "clean"})), Some(false));
    assert_eq!(said(serde_json::json!({"id": "1", "explicitStatus": ""})), None, "its record's word is not the song's");
    assert_eq!(said(serde_json::json!({"id": "1"})), None, "a server without the field");
    assert_eq!(said(serde_json::json!({"id": "1", "explicitStatus": "other"})), None);
}
