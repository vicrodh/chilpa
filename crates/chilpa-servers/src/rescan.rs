//! Asking a server to read its own library again, and whether it is
//! reading it now.
//!
//! The sync asks only on the listener's word, and then waits for the server
//! to finish before it reads the catalogue (`chilpa-api`'s `servers::rescan`).
//! Most servers keep the request for an administrator; a refusal of it is
//! the account's, never the sign-in's, so the server does not show as
//! signed out. A media server takes no such request.

use crate::model::{Credential, Failure, Kind, Server};
use crate::net::Net;
use crate::{jellyfin, plex, subsonic};

/// Whether Chilpa can ask this kind of server to read its library again.
pub fn offered(kind: Kind) -> bool {
    !matches!(kind, Kind::Dlna)
}

/// Asks the server to read its library again. It answers at once and reads
/// on its own; `scanning` says when it is done.
pub fn rescan(net: &dyn Net, server: &Server, key: &Credential) -> Result<(), Failure> {
    match server.kind {
        Kind::Subsonic => subsonic::rescan(net, server, key),
        Kind::Jellyfin => jellyfin::rescan(net, server, key),
        Kind::Plex => plex::rescan(net, server, key),
        Kind::Dlna => Err(not_taken()),
    }
}

/// Whether the server reads its library now. `None` when it cannot say, or
/// keeps that from this account.
pub fn scanning(net: &dyn Net, server: &Server, key: &Credential) -> Result<Option<bool>, Failure> {
    match server.kind {
        Kind::Subsonic => subsonic::scanning(net, server, key),
        Kind::Jellyfin => jellyfin::scanning(net, server, key),
        Kind::Plex => plex::scanning(net, server, key),
        Kind::Dlna => Ok(None),
    }
}

pub(crate) fn administrators_only() -> Failure {
    Failure::Forbidden(chilpa_i18n::t("only an administrator of the server may ask it to read its library again"))
}

pub(crate) fn not_taken() -> Failure {
    Failure::Forbidden(chilpa_i18n::t("this server does not take a request to read its library again"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Client;
    use crate::net::testing::Canned;

    fn client() -> Client {
        Client { version: "0.1.6".into(), platform: "Linux".into(), device: "desk".into(), id: "4f1c9a0b2d3e4f50".into() }
    }

    fn subsonic() -> (Server, Credential) {
        (subsonic::server("http://nd.lan:4533", client(), Vec::new(), Vec::new()), Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false })
    }

    #[test]
    fn a_subsonic_server_is_asked_with_start_scan_and_its_status_read_after() {
        let (server, key) = subsonic();
        let net = Canned::new()
            .answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","scanStatus":{"scanning":true,"count":12}}}"#)
            .answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","scanStatus":{"scanning":true,"count":40}}}"#)
            .answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","scanStatus":{"scanning":false,"count":51}}}"#);
        rescan(&net, &server, &key).unwrap();
        assert_eq!(scanning(&net, &server, &key).unwrap(), Some(true));
        assert_eq!(scanning(&net, &server, &key).unwrap(), Some(false));
        assert!(net.asked()[0].url.contains("/rest/startScan.view?"), "{}", net.asked()[0].url);
        assert!(net.asked()[1].url.contains("/rest/getScanStatus.view?"));
    }

    #[test]
    fn a_refusal_of_the_rescan_is_the_accounts_and_not_the_sign_in() {
        let (server, key) = subsonic();
        let net = Canned::new()
            .answer(200, br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":50,"message":"not authorized"}}}"#)
            .answer(404, b"");
        assert!(matches!(rescan(&net, &server, &key), Err(Failure::Forbidden(_))), "50 must not read as signed out");
        assert!(matches!(rescan(&net, &server, &key), Err(Failure::Forbidden(_))), "a server without startScan says so");
        let jellyfin = jellyfin::server("http://jf.lan:8096", client(), Vec::new(), "u1");
        let token = Credential::Token { token: "t".into() };
        let net = Canned::new().answer(403, b"");
        assert!(matches!(rescan(&net, &jellyfin, &token), Err(Failure::Forbidden(_))));
        let net = Canned::new().answer(401, b"");
        assert!(matches!(rescan(&net, &jellyfin, &token), Err(Failure::Refused(_))), "a 401 is still the session");
    }

    #[test]
    fn jellyfin_is_reading_while_its_library_task_runs() {
        let server = jellyfin::server("http://jf.lan:8096", client(), Vec::new(), "u1");
        let key = Credential::Token { token: "t".into() };
        let net = Canned::new()
            .answer(204, b"")
            .answer(200, br#"[{"Key":"RefreshChapterImages","State":"Running"},{"Key":"RefreshLibrary","State":"Running"}]"#)
            .answer(200, br#"[{"Key":"RefreshLibrary","State":"Idle"}]"#)
            .answer(403, b"")
            .answer(200, br#"[]"#);
        rescan(&net, &server, &key).unwrap();
        assert_eq!(scanning(&net, &server, &key).unwrap(), Some(true));
        assert_eq!(scanning(&net, &server, &key).unwrap(), Some(false));
        assert_eq!(scanning(&net, &server, &key).unwrap(), None, "tasks kept from this account");
        assert_eq!(scanning(&net, &server, &key).unwrap(), None, "no library task named");
        let asked = net.asked();
        assert_eq!((asked[0].method, asked[0].url.as_str()), ("POST", "http://jf.lan:8096/Library/Refresh"));
    }

    #[test]
    fn plex_reads_each_chosen_music_section_again() {
        let server = plex::server("http://pms.lan:32400", client(), vec!["3".into(), "7".into()], Vec::new());
        let key = Credential::Plex { account: "a".into(), server: "s".into() };
        let sections = br#"{"MediaContainer":{"Directory":[{"key":"3","type":"artist","refreshing":false},{"key":"7","type":"artist","refreshing":true},{"key":"9","type":"movie","refreshing":true}]}}"#;
        let net = Canned::new().answer(200, b"").answer(200, b"").answer(200, sections);
        rescan(&net, &server, &key).unwrap();
        assert_eq!(scanning(&net, &server, &key).unwrap(), Some(true));
        let urls: Vec<String> = net.asked().into_iter().map(|r| r.url).collect();
        assert_eq!(urls[..2], ["http://pms.lan:32400/library/sections/3/refresh", "http://pms.lan:32400/library/sections/7/refresh"]);
        let only_movies_read = br#"{"MediaContainer":{"Directory":[{"key":"3","refreshing":0},{"key":"7","refreshing":0},{"key":"9","refreshing":1}]}}"#;
        let net = Canned::new().answer(200, only_movies_read);
        assert_eq!(scanning(&net, &server, &key).unwrap(), Some(false), "a section that does not come in is not waited for");
        assert!(!offered(Kind::Dlna) && offered(Kind::Plex));
    }
}
