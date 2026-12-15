//! The internet radio stations a server keeps for its listeners, each one an
//! address to play: Subsonic's `getInternetRadioStations`. Jellyfin, Plex and
//! a media server keep none Chilpa reads.

use serde_json::Value;

use crate::model::{Credential, Failure, Kind, Server};
use crate::net::{Net, Request};
use crate::subsonic;
use crate::text::{id, string};

/// The most stations taken from one server.
pub const MOST: usize = 500;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Station {
    pub id: String,
    pub name: String,
    /// Where it sounds: always http or https.
    pub stream: String,
    /// Its own page, when the server names one.
    pub homepage: String,
}

/// Whether Chilpa asks this kind of server for its stations.
pub fn offered(kind: Kind) -> bool {
    kind == Kind::Subsonic
}

/// The server's stations, in its order. A server without the call has none;
/// an error is that it could not be asked. A station without a name is
/// named by its address; one whose address is not http is left out.
pub fn stations(net: &dyn Net, server: &Server, key: &Credential) -> Result<Vec<Station>, Failure> {
    if !offered(server.kind) {
        return Ok(Vec::new());
    }
    let url = subsonic::url(server, "getInternetRadioStations", Some(key), "")?;
    let found = match subsonic::send(net, Request::get(url, Vec::new()), none_kept) {
        Err(Failure::Gone(_)) => return Ok(Vec::new()),
        other => other?,
    };
    let listed = found.pointer("/internetRadioStations/internetRadioStation").and_then(Value::as_array).cloned().unwrap_or_default();
    Ok(listed
        .iter()
        .filter_map(|station| {
            let stream = string(station, "streamUrl").map(|s| s.trim().to_string()).filter(|s| web(s))?;
            let name = string(station, "name").map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| stream.clone());
            let homepage = string(station, "homePageUrl").or_else(|| string(station, "homepageUrl")).filter(|h| web(h)).unwrap_or_default();
            Some(Station { id: id(station, "id").unwrap_or_default(), name, stream, homepage })
        })
        .take(MOST)
        .collect())
}

fn web(address: &str) -> bool {
    let lower = address.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// No such call (0, as an older server answers; 70, as one answers a call it
/// does not keep).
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

    #[test]
    fn a_subsonic_server_lists_its_stations_by_their_address() {
        let server = subsonic::server("http://nd.lan:4533", client(), Vec::new(), Vec::new());
        let key = Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false };
        let listed = br#"{"subsonic-response":{"status":"ok","version":"1.16.1","internetRadioStations":{"internetRadioStation":[
            {"id":"1","name":"Jazz FM ","streamUrl":" https://stream.example.org/jazz.mp3","homePageUrl":"https://jazz.example.org"},
            {"id":"2","name":"","streamUrl":"http://radio.example.org:8000/live"},
            {"id":"3","name":"Not a stream","streamUrl":"file:///etc/passwd"},
            {"id":"4","name":"No address"}]}}}"#;
        let net = Canned::new()
            .answer(200, listed)
            .answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","internetRadioStations":{}}}"#)
            .answer(200, br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":0,"message":"unknown"}}}"#)
            .answer(200, br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":40,"message":"wrong"}}}"#);
        assert_eq!(
            stations(&net, &server, &key).unwrap(),
            [
                Station { id: "1".into(), name: "Jazz FM".into(), stream: "https://stream.example.org/jazz.mp3".into(), homepage: "https://jazz.example.org".into() },
                Station { id: "2".into(), name: "http://radio.example.org:8000/live".into(), stream: "http://radio.example.org:8000/live".into(), homepage: String::new() },
            ],
            "only http addresses; a station without a name is named by its address"
        );
        assert!(stations(&net, &server, &key).unwrap().is_empty(), "none kept");
        assert!(stations(&net, &server, &key).unwrap().is_empty(), "a server without the call");
        assert!(matches!(stations(&net, &server, &key), Err(Failure::Refused(_))), "the sign-in still says so");
        assert!(net.asked()[0].url.contains("/rest/getInternetRadioStations.view?"), "{}", net.asked()[0].url);
    }

    #[test]
    fn other_kinds_are_not_asked() {
        let server = crate::jellyfin::server("http://jf.lan:8096", client(), Vec::new(), "u1");
        let net = Canned::new();
        assert!(stations(&net, &server, &Credential::Token { token: "t".into() }).unwrap().is_empty());
        assert!(net.asked().is_empty());
        assert!(offered(Kind::Subsonic) && !offered(Kind::Jellyfin) && !offered(Kind::Plex) && !offered(Kind::Dlna));
    }
}
