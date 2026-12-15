//! The internet radio stations the listener's servers keep, as one more
//! place in Radio: "On my servers". Each one is an entry played by its
//! address, as a station typed in is (`ADDRESS`), so it plays, is saved to
//! "My stations" and is heard like any other.
//!
//! The servers are asked on a thread of their own, when the place is opened,
//! never before.
use super::*;

/// Where the window stands while it shows them.
pub(super) const AT: &str = "chilpa:server-stations";

/// The servers' stations, by the server they came in first, as entries.
/// One that cannot be asked leaves the others; none answering is an error.
pub(crate) fn entries(lib: &chilpa_library::Library, net: &dyn chilpa_servers::Net, keys: &crate::servers::keys::Keys) -> Result<Vec<Entry>, String> {
    use crate::servers::net;
    let (mut entries, mut asked, mut failed) = (Vec::new(), 0, 0);
    let mut seen = HashSet::new();
    for stored in lib.servers().unwrap_or_default().into_iter().filter(|s| s.enabled) {
        let (Some(server), Some(key)) = (net::server(&stored), net::key(keys, &stored)) else { continue };
        if !chilpa_servers::station::offered(server.kind) {
            continue;
        }
        asked += 1;
        match chilpa_servers::station::stations(net, &server, &key) {
            Ok(stations) => entries.extend(stations.into_iter().filter(|s| seen.insert(s.stream.clone())).map(|station| Entry {
                id: format!("{ADDRESS}{}", station.stream),
                title: station.name,
                subtitle: stored.label.clone(),
                kind: EntryKind::Item,
                live: true,
                playable: true,
                ..Entry::default()
            })),
            Err(failure) => {
                eprintln!("chilpa-sources: {} could not be asked for its stations: {failure}", stored.label);
                failed += 1;
            }
        }
    }
    if asked > 0 && failed == asked {
        return Err(chilpa_i18n::t("no server answered with its stations"));
    }
    Ok(entries)
}

impl Chilpa {
    /// Whether Radio offers "On my servers": an enabled server of a kind
    /// that keeps stations.
    pub(super) fn keeps_stations(&mut self) -> bool {
        self.library().is_some_and(|lib| lib.has_enabled_server(chilpa_servers::Kind::Subsonic.provider()).unwrap_or(false))
    }

    /// Lists the servers' stations where the window stands.
    pub(super) fn load_stations(&mut self) {
        let Some(keys) = self.servers.keys.clone() else {
            self.sources.loading = false;
            self.sources.error = chilpa_i18n::t("no server answered with its stations");
            return;
        };
        let (generation, tx) = (self.sources.generation, self.sources.tx.clone());
        self.sources.loading = true;
        let title = chilpa_i18n::t(TITLE);
        let spawned = std::thread::Builder::new().name("chilpa-sources".into()).spawn(move || {
            let result = chilpa_library::Library::open_read_only(&chilpa_library::Library::default_path())
                .map_err(|error| error.to_string())
                .and_then(|lib| entries(&lib, &crate::servers::net::Network, &keys))
                .map(|entries| SourceDocument { listing: messages::Listing { title, entries, ..Default::default() }, medium: "radio".into(), ..Default::default() });
            let _ = tx.send(Answer::Listing { generation, cursor: None, result });
        });
        if spawned.is_err() {
            self.sources.loading = false;
            self.sources.error = chilpa_i18n::t("no server answered with its stations");
        }
    }
}

/// The place's name in Radio.
pub(super) const TITLE: &str = chilpa_i18n::mark("On my servers");

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Answers each request with the next saved reply, and keeps the address.
    #[derive(Default)]
    struct Saved {
        replies: Mutex<Vec<Result<&'static [u8], ()>>>,
        asked: Mutex<Vec<String>>,
    }

    impl chilpa_servers::Net for Saved {
        fn send(&self, request: &chilpa_servers::Request) -> Result<chilpa_servers::Reply, String> {
            self.asked.lock().unwrap().push(request.url.clone());
            let mut replies = self.replies.lock().unwrap();
            match (!replies.is_empty()).then(|| replies.remove(0)) {
                Some(Ok(body)) => Ok(chilpa_servers::Reply { status: 200, headers: Default::default(), body: body.to_vec() }),
                _ => Err("the server could not be reached".into()),
            }
        }
    }

    fn server(lib: &chilpa_library::Library, keys: &crate::servers::keys::Keys, provider: &str, label: &str, key: chilpa_servers::Credential) -> i64 {
        let instance = crate::servers::keys::mint();
        assert!(keys.put(&instance, &key));
        lib.add_server(&chilpa_library::NewServer {
            provider: provider.into(),
            instance,
            label: label.into(),
            address: format!("https://{}.example.org", label.to_lowercase()),
            account: "lab".into(),
            libraries: "[]".into(),
            details: r#"{"user_id":"u1"}"#.into(),
            ..Default::default()
        })
        .unwrap()
    }

    #[test]
    fn each_server_s_stations_are_entries_played_by_their_address() {
        let directory = tempfile::tempdir().unwrap();
        let keys = crate::servers::keys::Keys::derived(directory.path().join("keys"));
        let lib = chilpa_library::Library::in_memory().unwrap();
        let password = chilpa_servers::Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false };
        server(&lib, &keys, "subsonic", "Home", password.clone());
        server(&lib, &keys, "jellyfin", "Den", chilpa_servers::Credential::Token { token: "t".into() });
        let off = server(&lib, &keys, "subsonic", "Off", password.clone());
        lib.set_server_enabled(off, false).unwrap();
        server(&lib, &keys, "subsonic", "Lab", password);
        let net = Saved::default();
        net.replies.lock().unwrap().extend([
            Ok(br#"{"subsonic-response":{"status":"ok","version":"1.16.1","internetRadioStations":{"internetRadioStation":[
                {"id":"1","name":"Jazz","streamUrl":"https://stream.example.org/jazz.mp3"}]}}}"#.as_slice()),
            Ok(br#"{"subsonic-response":{"status":"ok","version":"1.16.1","internetRadioStations":{"internetRadioStation":[
                {"id":"9","name":"Jazz again","streamUrl":"https://stream.example.org/jazz.mp3"},
                {"id":"2","name":"Talk","streamUrl":"http://talk.example.org/live"}]}}}"#.as_slice()),
        ]);
        let found = entries(&lib, &net, &keys).unwrap();
        let shown: Vec<(&str, &str, &str, bool)> = found.iter().map(|e| (e.id.as_str(), e.title.as_str(), e.subtitle.as_str(), e.live)).collect();
        assert_eq!(
            shown,
            [
                ("chilpa:url:https://stream.example.org/jazz.mp3", "Jazz", "Home", true),
                ("chilpa:url:http://talk.example.org/live", "Talk", "Lab", true),
            ],
            "by address, once each, named by their server"
        );
        assert_eq!(net.asked.lock().unwrap().len(), 2, "neither the disabled server nor a kind without stations is asked");
    }

    #[test]
    fn no_server_answering_is_said() {
        let directory = tempfile::tempdir().unwrap();
        let keys = crate::servers::keys::Keys::derived(directory.path().join("keys"));
        let lib = chilpa_library::Library::in_memory().unwrap();
        assert_eq!(entries(&lib, &Saved::default(), &keys).unwrap().len(), 0, "no server: nothing, and nothing wrong");
        server(&lib, &keys, "subsonic", "Home", chilpa_servers::Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false });
        assert!(entries(&lib, &Saved::default(), &keys).is_err());
    }
}
