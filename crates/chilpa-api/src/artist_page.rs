//! The artist page: one shape for every source, and for the library.
//!
//! A plugin sends an artist's page as shelves with ids of its own. The
//! window draws one page for all of them, so here each shelf gets the
//! role it plays on that page from its id, a title the host chooses, and
//! its place in the order; what belongs to the Network sidebar is marked
//! as such. The library's artist is written in the same shape from what
//! the library has, so the page and the sidebar are one.
//!
//! What no source knows -- where an artist began and ended, who played in
//! it, who sounds alike -- comes from MusicBrainz, the servers that hold the
//! artist and Last.fm, read once per artist in the background: `network`.

mod texts;
pub use texts::{BiographyAnswer, BiographyRequest};
use chilpa_artist_notes::{now, Known, Notes};
use chilpa_i18n as i18n;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The sections of releases, in the order the page shows them, with the
/// shelf ids the plugins use for each and the title the page gives it.
const RELEASES: &[(&str, &[&str], &str)] = &[
    ("album", &["album", "albums"], i18n::mark("Albums")),
    ("single", &["epSingle", "ep", "single", "singles", "ep-single"], i18n::mark("EPs & Singles")),
    ("live", &["live"], i18n::mark("Live")),
    ("compilation", &["compilation", "compilations"], i18n::mark("Compilations")),
    ("composer", &["composer"], i18n::mark("Composer")),
    ("awarded", &["awardedRelease", "awarded"], i18n::mark("Critics' Picks")),
    ("next", &["next", "upcoming"], i18n::mark("Upcoming")),
];

/// A shelf's role on the page, the section it is (for releases), its
/// title and its rank in the order, from the id its plugin gave it.
fn role_of(id: &str, kind: &str) -> (&'static str, String, String, usize) {
    match id {
        "tracks" | "popular" => ("popular", String::new(), i18n::t(i18n::mark("Popular Tracks")), 0),
        "latest" => ("latest", String::new(), i18n::t(i18n::mark("Latest release")), 1),
        "other" => ("other", "other".into(), i18n::t(i18n::mark("Other")), 60),
        "appearances" | "appears" => ("appears", String::new(), i18n::t(i18n::mark("Appears On")), 40),
        "playlists" => ("playlists", String::new(), i18n::t(i18n::mark("Playlists")), 50),
        "labels" => ("labels", String::new(), i18n::t(i18n::mark("Labels")), 100),
        "similar" => ("similar", String::new(), i18n::t(i18n::mark("Similar artists")), 101),
        "influences" => ("influences", String::new(), i18n::t(i18n::mark("Influences")), 102),
        "stories" => ("stories", String::new(), i18n::t(i18n::mark("Magazine")), 103),
        _ => {
            if let Some((at, (section, _, title))) = RELEASES.iter().enumerate().find(|(_, (_, ids, _))| ids.contains(&id)) {
                return ("release", section.to_string(), i18n::t(title), 10 + at);
            }
            // A shelf of records the page does not know is a section too,
            // after the known ones; anything else keeps its own title.
            if kind == "album" { ("release", id.to_string(), String::new(), 30) } else { ("shelf", String::new(), String::new(), 55) }
        }
    }
}

/// Gives every shelf of an artist's document its role, title and place,
/// and writes the jump bar's entries.
pub(crate) fn shape(document: &mut Value) {
    let Some(shelves) = document["shelves"].as_array_mut() else { return };
    let mut ranked: Vec<(usize, usize, Value)> = Vec::new();
    for (at, shelf) in shelves.drain(..).enumerate() {
        let mut shelf = shelf;
        let id = shelf["id"].as_str().unwrap_or_default().to_string();
        let kind = shelf["kind"].as_str().unwrap_or_default().to_string();
        let (role, section, title, rank) = role_of(&id, &kind);
        shelf["role"] = json!(role);
        shelf["sidebar"] = json!(rank >= 100);
        if !section.is_empty() { shelf["section"] = json!(section); }
        if !title.is_empty() { shelf["title"] = json!(title); }
        ranked.push((rank, at, shelf));
    }
    ranked.sort_by_key(|(rank, at, _)| (*rank, *at));
    *shelves = ranked.into_iter().map(|(_, _, shelf)| shelf).collect();
    let mut jump = Vec::new();
    if document["header"]["description"].as_str().is_some_and(|d| !d.trim().is_empty()) {
        jump.push(json!({"id": "about", "title": i18n::t(i18n::mark("About"))}));
    }
    for shelf in document["shelves"].as_array().into_iter().flatten() {
        let empty = shelf["empty"] == true || shelf["items"].as_array().is_some_and(|items| items.is_empty()) && shelf["model"].is_null();
        if empty || shelf["sidebar"] == true { continue; }
        match shelf["role"].as_str() {
            Some("popular" | "release" | "appears") => jump.push(json!({"id": shelf["key"], "title": shelf["title"]})),
            _ => {}
        }
    }
    document["jump"] = json!(jump);
    document["artist"] = json!(true);
}

/// How a month is named in a date of birth; the day and the year are
/// numbers.
pub(crate) const MONTHS: [&str; 12] = [
    i18n::mark("Jan"), i18n::mark("Feb"), i18n::mark("Mar"), i18n::mark("Apr"), i18n::mark("May"), i18n::mark("Jun"),
    i18n::mark("Jul"), i18n::mark("Aug"), i18n::mark("Sep"), i18n::mark("Oct"), i18n::mark("Nov"), i18n::mark("Dec"),
];

/// "1990", "May 1990" or "14 May 1990", as much as is known; the holes
/// are day, month and year, for a language to join as it does.
pub(crate) fn date_label(date: &chilpa_meta::artist::Date) -> String {
    let month = (1..=12).contains(&date.month).then(|| i18n::t(MONTHS[date.month as usize - 1]));
    match (month, date.day) {
        (Some(month), 1..) => i18n::t_args(i18n::mark("{} {} {}"), &[&date.day.to_string(), &month, &date.year.to_string()]),
        (Some(month), _) => i18n::t_args(i18n::mark("{} {}"), &[&month, &date.year.to_string()]),
        (None, _) => date.year.to_string(),
    }
}

/// The artists held alike that a page shows: none the blacklist hides.
/// They are left out as the page is written and never where they are kept,
/// so unblocking one brings it back without asking the network again.
fn shown_similar(similar: &[String], blacklist: &crate::blacklist::Blacklist) -> Vec<String> {
    similar.iter().filter(|name| !blacklist.hides_artist(name)).cloned().collect()
}

/// What is known of an artist, in the words of the page.
trait Page { fn json(&self, has_sources: bool, blacklist: &crate::blacklist::Blacklist) -> Value; }
impl Page for Known {
    fn json(&self, has_sources: bool, blacklist: &crate::blacklist::Blacklist) -> Value {
        let origin = self.origin.as_ref().map(|origin| {
            let person = origin.person;
            json!({
                "person": person,
                "begin": origin.begin.as_ref().map(date_label).unwrap_or_default(),
                "end": origin.end.as_ref().map(date_label).unwrap_or_default(),
                "place": origin.place,
                "area_id": origin.area_id,
                "country": origin.country,
                "country_name": origin.country_name,
                "exact": origin.exact,
                "tags": origin.tags,
            })
        });
        let rows = |list: &[chilpa_meta::artist::Relation]| -> Vec<Value> {
            list.iter().map(|r| {
                let span = match (r.begin.is_empty(), r.end.is_empty(), r.ended) {
                    (true, true, _) => String::new(),
                    (false, true, false) => format!("{} - {}", r.begin, i18n::t(i18n::mark("present"))),
                    (false, true, true) => r.begin.clone(),
                    (_, false, _) => format!("{} - {}", r.begin, r.end),
                };
                let tooltip = if span.is_empty() { r.role.clone() } else { format!("{} ({span})", r.role) };
                json!({"mbid": r.id, "name": r.name, "role": r.role, "tooltip": tooltip})
            }).collect()
        };
        json!({
            "loading": self.loading,
            "mbid": self.mbid,
            "available": self.loading || !self.mbid.is_empty(),
            "origin": origin,
            "relationships": {
                "members": rows(&self.relationships.members),
                "groups": rows(&self.relationships.groups),
                "collaborators": rows(&self.relationships.collaborators),
                "any": !self.relationships.is_empty(),
            },
            "bio": self.bio,
            "bio_url": self.bio_url,
            "bio_source": self.bio_source,
            "similar": shown_similar(&self.similar, blacklist),
            "resolves": has_sources,
        })
    }
}

/// Reads what MusicBrainz and Last.fm know of artists, one at a time, and
/// keeps it: at hand for the run and in `Notes` for the next ones.
pub(crate) struct Network {
    known: Arc<Mutex<HashMap<String, (Known, i64)>>>,
    notes: Arc<Notes>,
    catalog: Arc<crate::source_catalog::Catalog>,
    /// The servers that are on, each by its own instance: a row's id is given
    /// again after a removal. An answer belongs to them: one taken away
    /// takes its biographies along.
    servers: Mutex<Vec<String>>,
}

impl Network {
    pub(crate) fn new(catalog: Arc<crate::source_catalog::Catalog>) -> Self {
        Self { known: Arc::default(), notes: Arc::new(Notes::new(chilpa_dirs::cache().join("artist-notes.db"))), catalog, servers: Mutex::default() }
    }

    /// Which servers may answer from now on.
    fn serve(&self, mut servers: Vec<String>) {
        servers.sort_unstable();
        *self.servers.lock().unwrap_or_else(|e| e.into_inner()) = servers;
    }

    /// One key for each set of services that may be asked.
    fn key(&self, name: &str, musicbrainz: bool) -> String {
        let servers = self.servers.lock().unwrap_or_else(|e| e.into_inner()).join(",");
        format!("{musicbrainz}:{}:{servers}:{name}", chilpa_core::network::current().proxy)
    }

    /// Forgets what is at hand; what is kept on disk stays.
    pub(crate) fn clear(&self) {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// Drawing music does not opt into artist enrichment. Opening the
    /// context panel calls `of`; the ordinary document only reads a result.
    fn peek(&self, name: &str, musicbrainz: bool) -> Known {
        if !chilpa_core::network::current().artist_network() { return Known::default(); }
        self.at_hand(&self.key(name.trim(), musicbrainz)).map(|(known, _)| known).unwrap_or_default()
    }

    /// What this run or one before it read, and until when it serves.
    fn at_hand(&self, key: &str) -> Option<(Known, i64)> {
        let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = known.get(key) { return Some(entry.clone()); }
        let entry = self.notes.get(key)?;
        known.insert(key.into(), entry.clone());
        Some(entry)
    }

    /// What is known of the artist now; the first time, nothing yet, and
    /// the reading starts. An old answer shows while it is read again.
    /// `mbids` are ids the library's tags name, which save the search, and
    /// `keys` open the servers': without them only Last.fm is asked.
    pub(crate) fn of(&self, name: &str, mbids: &[String], musicbrainz: bool, keys: Option<Arc<crate::servers::keys::Keys>>) -> Known {
        let name = name.trim();
        if name.is_empty() || !chilpa_core::network::current().artist_network() {
            return Known::default();
        }
        let key = self.key(name, musicbrainz);
        let older = match self.at_hand(&key) {
            Some((known, until)) if until > now() => return known,
            older => older.map(|(known, _)| known).unwrap_or_default(),
        };
        let shown = Known { loading: older.is_empty(), ..older.clone() };
        // Nobody asks a second time while it is read.
        self.known.lock().unwrap_or_else(|e| e.into_inner()).insert(key.clone(), (shown.clone(), i64::MAX));
        let (map, notes, catalog, name, mbid) = (self.known.clone(), self.notes.clone(), self.catalog.clone(), name.to_string(), mbids.first().cloned());
        let _ = std::thread::Builder::new().name("chilpa-artist-network".into()).spawn(move || {
            let (found, whole) = read(&name, mbid, musicbrainz, keys);
            let until = now().saturating_add(found.lifetime(whole));
            let found = if whole { found } else { found.or(&older) };
            notes.put(&key, &found, until);
            map.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (found, until));
            catalog.changed();
        });
        shown
    }

    pub(crate) fn json(&self, name: &str, mbids: &[String], has_sources: bool, musicbrainz: bool, keys: Option<Arc<crate::servers::keys::Keys>>) -> Value {
        let mut document = self.of(name, mbids, musicbrainz, keys).json(has_sources, &self.catalog.blacklist());
        document["enabled"] = json!(chilpa_core::network::current().artist_network());
        document
    }
}

/// MusicBrainz first, then the servers, then Last.fm: a failure in one
/// leaves the others. The second value is whether all of them answered.
fn read(name: &str, mbid: Option<String>, musicbrainz: bool, keys: Option<Arc<crate::servers::keys::Keys>>) -> (Known, bool) {
    let (mut known, mut whole) = (Known::default(), true);
    if musicbrainz {
        let http = crate::metadata::worker::Network::new();
        let net = chilpa_meta::Net::musicbrainz(&http);
        let id = mbid.filter(|id| chilpa_meta::text::is_uuid(id)).or_else(|| chilpa_meta::artist::find(&net, name).unwrap_or_else(|_| { whole = false; None }));
        if let Some(id) = id {
            match chilpa_meta::artist::artist(&net, &id) {
                Ok(artist) => (known.mbid, known.origin, known.relationships) = (id, Some(artist.origin), artist.relationships),
                Err(_) => whole = false,
            }
        }
    }
    if let Some(keys) = keys {
        match chilpa_library::Library::open_read_only(&chilpa_library::Library::default_path()) {
            Ok(lib) => whole &= from_servers(&mut known, &lib, &crate::servers::net::Network, &keys, name),
            Err(error) => {
                eprintln!("chilpa-artist-network: the library could not be read: {error}");
                whole = false;
            }
        }
    }
    if (known.bio.is_empty() || known.similar.is_empty()) && chilpa_core::network::current().proxy {
        let info = crate::scrobble::lastfm::artist_info(name);
        whole &= info.is_ok();
        if let Ok(Some(info)) = info {
            if known.bio.is_empty() {
                known.bio_source = if info.bio.is_empty() { String::new() } else { "Last.fm".into() };
                known.bio = info.bio;
                known.bio_url = info.url;
            }
            if known.similar.is_empty() {
                known.similar = info.similar;
            }
        }
    }
    (known, whole)
}

/// What the enabled servers that hold the artist say of it, in the order
/// they came in: the first biography and the first artists alike. One that
/// cannot be asked leaves the next, and the answer is `false`.
pub(crate) fn from_servers(known: &mut Known, lib: &chilpa_library::Library, net: &dyn chilpa_servers::Net, keys: &crate::servers::keys::Keys, name: &str) -> bool {
    use crate::servers::net;
    // A library that could not be read says nothing of who holds the artist.
    let (Ok(holding), Ok(servers)) = (lib.artist_servers(name), lib.servers()) else { return false };
    let mut whole = true;
    if holding.is_empty() {
        return whole;
    }
    for stored in servers.into_iter().filter(|s| s.enabled && holding.contains(&s.source_id)) {
        let Some(server) = net::server(&stored).filter(|server| chilpa_servers::artist::offered(server.kind)) else { continue };
        // Its key may open later: nothing is concluded without it.
        let Some(key) = net::key(keys, &stored) else { whole = false; continue };
        let about = match chilpa_servers::artist::about(net, &server, &key, name) {
            Ok(Some(about)) => about,
            Ok(None) => continue,
            Err(failure) => {
                eprintln!("chilpa-artist-network: {} could not be asked about an artist: {failure}", stored.label);
                whole = false;
                continue;
            }
        };
        if known.bio.is_empty() && !about.bio.is_empty() {
            (known.bio, known.bio_url, known.bio_source) = (about.bio, about.url, stored.label.clone());
        }
        if known.similar.is_empty() {
            known.similar = about.similar;
        }
        if !known.bio.is_empty() && !known.similar.is_empty() {
            break;
        }
    }
    whole
}

impl crate::Chilpa {
    pub fn artist_network_allowed(&self) -> bool { chilpa_core::network::current().artist_network() }
    pub fn musicbrainz_enabled(&self) -> bool {
        let policy = chilpa_core::network::current();
        !policy.offline && policy.musicbrainz
    }

    pub fn set_musicbrainz_enabled(&mut self, enabled: bool) {
        self.remember_preference("integrations.musicbrainz.enabled", &enabled.to_string());
        self.artist_scene.close();
        self.artist_network.clear();
        self.catalog.changed();
    }

    /// The sidebar's data for an artist by name, as JSON; empty while it
    /// is read.
    pub fn artist_network(&mut self, name: &str) -> String {
        self.name_artist_servers();
        let has_sources = !self.natives.ids().is_empty();
        self.artist_network.json(name, &[], has_sources, self.musicbrainz_enabled(), self.servers.keys.clone()).to_string()
    }

    fn name_artist_servers(&mut self) {
        let Some(Ok(servers)) = self.library().map(|lib| lib.servers()) else { return };
        self.artist_network.serve(servers.into_iter().filter(|server| server.enabled).map(|server| server.instance).collect());
    }

    /// Whether the library has records under that artist's name.
    pub(crate) fn has_artist(&mut self, name: &str) -> bool {
        self.library().is_some_and(|lib| lib.has_artist(name).unwrap_or(false))
    }

    /// The library's artist, in the shape of a source's page: the window
    /// draws both with the same screen.
    pub fn artist_document(&mut self, name: &str) -> String {
        let collection = self.artist_collection(name);
        let loading = collection.is_none();
        let collection = collection.unwrap_or_default();
        let (records, guest, labels) = (collection.records, collection.appearances, collection.labels);
        let art = Some(collection.art).filter(|a| !a.is_empty())
            .and_then(|path| url::Url::from_file_path(path).ok()).map(|u| u.to_string()).unwrap_or_default();
        self.name_artist_servers();
        let known = self.artist_network.peek(name, self.musicbrainz_enabled());
        // The labels its records' tracks name, which the sidebar lists.
        let similar: Vec<Value> = shown_similar(&known.similar, &self.catalog.blacklist()).into_iter().take(12)
            .map(|n| { let local = self.has_artist(&n); json!({"kind": "artist", "title": n, "local": local}) }).collect();
        // `model` names the window's model for the library ("artist",
        // "artistTop"...), which reads by the artist's name: `model_key`.
        let shelf = |id: &str, kind: &str, model: &str, items: Value| json!({"id": id, "kind": kind, "model": model, "model_key": name, "items": items});
        let nothing = [("tracks", collection.popular.is_empty()), ("latest", records.is_empty()), ("album", records.is_empty()), ("appearances", guest.is_empty())];
        let mut shelves = vec![
            shelf("tracks", "track", "artistTop", json!([])),
            shelf("latest", "album", "artistLatest", json!([])),
            shelf("album", "album", "artist", json!(records.iter().map(|a| json!({"ref": a.id})).collect::<Vec<_>>())),
            shelf("appearances", "album", "appearsOn", json!(guest.iter().map(|a| json!({"ref": a.id})).collect::<Vec<_>>())),
        ];
        shelves.push(json!({"id": "labels", "kind": "label", "items": labels.iter().map(|l| json!({"kind": "label", "title": l})).collect::<Vec<_>>()}));
        shelves.push(json!({"id": "similar", "kind": "artist", "items": similar}));
        for shelf in &mut shelves {
            // Read, and with nothing in it: the jump bar leaves it out.
            shelf["empty"] = json!(!loading && nothing.iter().any(|(id, none)| *none && shelf["id"] == *id));
            shelf["key"] = json!(format!("local artist:{name}|{}", shelf["id"].as_str().unwrap_or_default()));
            shelf["tracks"] = json!(shelf["kind"] == "track");
            shelf["round"] = json!(shelf["kind"] == "artist");
            if shelf["model"].is_null() { shelf["model"] = json!("local"); }
        }
        let mut document = json!({
            "music": true,
            "local": true,
            "title": name,
            "loading": loading,
            "error": "",
            "header": {
                "kind": "artist",
                "title": name,
                "art": art,
                "description": known.bio,
                "description_source": if known.bio.is_empty() { "" } else { known.bio_source.as_str() },
                "description_url": known.bio_url,
                "local": true,
                "records": records.len(),
                "genres": collection.genres,
                "compositions": collection.compositions,
            },
            "shelves": shelves,
        });
        shape(&mut document);
        document.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelves_take_their_role_title_and_place_from_their_id() {
        let mut document = json!({"header": {"kind": "artist", "description": "Born in Leyton."}, "shelves": [
            {"id": "similar", "kind": "artist", "key": "k|similar", "items": [{"ref": "artist:2"}]},
            {"id": "single", "kind": "album", "title": "EPs and singles", "key": "k|single", "items": [{"ref": "album:1"}]},
            {"id": "tracks", "kind": "track", "title": "Top tracks", "key": "k|tracks", "items": [{"ref": "track:1"}]},
            {"id": "other", "kind": "album", "key": "k|other", "items": [{"ref": "album:3"}]},
            {"id": "album", "kind": "album", "title": "Albums", "key": "k|album", "items": [{"ref": "album:2"}]},
            {"id": "live", "kind": "album", "key": "k|live", "items": []},
            {"id": "appears", "kind": "album", "key": "k|appears", "items": [{"ref": "album:4"}]},
            {"id": "boxsets", "kind": "album", "title": "Box sets", "key": "k|boxsets", "items": [{"ref": "album:5"}]},
            {"id": "latest", "kind": "album", "key": "k|latest", "items": [{"ref": "album:2"}]},
        ]});
        shape(&mut document);
        let shelves = document["shelves"].as_array().unwrap();
        let order: Vec<(&str, &str)> = shelves.iter().map(|s| (s["id"].as_str().unwrap(), s["role"].as_str().unwrap())).collect();
        assert_eq!(order, [("tracks", "popular"), ("latest", "latest"), ("album", "release"), ("single", "release"), ("live", "release"),
            ("boxsets", "release"), ("appears", "appears"), ("other", "other"), ("similar", "similar")]);
        assert_eq!(shelves[0]["title"], "Popular Tracks", "the host names the shelves");
        assert_eq!(shelves[3]["title"], "EPs & Singles");
        assert_eq!(shelves[3]["section"], "single");
        assert_eq!(shelves[5]["title"], "Box sets", "a section the host does not know keeps its own title");
        assert_eq!(shelves[8]["sidebar"], true);
        assert_eq!(shelves[0]["sidebar"], false);
        let jump: Vec<&str> = document["jump"].as_array().unwrap().iter().map(|j| j["title"].as_str().unwrap()).collect();
        assert_eq!(jump, ["About", "Popular Tracks", "Albums", "EPs & Singles", "Box sets", "Appears On"], "an empty section is not jumped to");
        assert_eq!(document["artist"], true);
    }

    /// Answers each request with the next saved reply, and keeps the address.
    #[derive(Default)]
    struct Saved {
        replies: Mutex<Vec<&'static [u8]>>,
        asked: Mutex<Vec<String>>,
    }

    impl chilpa_servers::Net for Saved {
        fn send(&self, request: &chilpa_servers::Request) -> Result<chilpa_servers::Reply, String> {
            self.asked.lock().unwrap().push(request.url.clone());
            let mut replies = self.replies.lock().unwrap();
            if replies.is_empty() {
                return Err("no network in this test".into());
            }
            Ok(chilpa_servers::Reply { status: 200, headers: Default::default(), body: replies.remove(0).to_vec() })
        }
    }

    /// A server signed in to, holding one record by `artist`.
    fn holding(lib: &chilpa_library::Library, keys: &crate::servers::keys::Keys, provider: &str, label: &str, details: &str, key: chilpa_servers::Credential, artist: &str) {
        let instance = crate::servers::keys::mint();
        assert!(keys.put(&instance, &key));
        let source = lib
            .add_server(&chilpa_library::NewServer {
                provider: provider.into(),
                instance,
                label: label.into(),
                address: format!("https://{}.example.org", label.to_lowercase()),
                account: "lab".into(),
                libraries: "[]".into(),
                details: details.into(),
                ..Default::default()
            })
            .unwrap();
        let db = lib.connection();
        db.execute("INSERT INTO albums (title, album_artist) VALUES (?1, ?2)", rusqlite::params![format!("{label} record"), artist]).unwrap();
        db.execute("INSERT INTO tracks (source_id, external_id, title, album_id, added_at) VALUES (?1, ?2, 'Track', last_insert_rowid(), 0)",
            rusqlite::params![source, format!("remote:{provider}/{label}/1")]).unwrap();
    }

    #[test]
    fn the_servers_that_hold_the_artist_are_asked_and_each_fills_what_is_left() {
        let directory = tempfile::tempdir().unwrap();
        let keys = crate::servers::keys::Keys::derived(directory.path().join("keys"));
        let lib = chilpa_library::Library::in_memory().unwrap();
        let password = chilpa_servers::Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false };
        holding(&lib, &keys, "subsonic", "Home", "{}", password.clone(), "Aimer");
        holding(&lib, &keys, "jellyfin", "Den", r#"{"user_id":"u1"}"#, chilpa_servers::Credential::Token { token: "t".into() }, "Aimer");
        holding(&lib, &keys, "subsonic", "Lab", "{}", password, "Uru");
        let net = Saved::default();
        net.replies.lock().unwrap().extend([
            br#"{"subsonic-response":{"status":"ok","version":"1.16.1","searchResult3":{"artist":[{"id":"ar-1","name":"Aimer"}]}}}"#.as_slice(),
            br#"{"subsonic-response":{"status":"ok","version":"1.16.1","artistInfo2":{"biography":"","similarArtist":[{"name":"Uru"}]}}}"#,
            br#"{"Items":[{"Id":"a1","Name":"Aimer","Overview":"Japanese singer."}]}"#,
            br#"{"Items":[{"Id":"a2","Name":"Eve"}]}"#,
        ]);
        let mut known = Known::default();
        from_servers(&mut known, &lib, &net, &keys, "Aimer");
        assert_eq!((known.bio.as_str(), known.bio_source.as_str()), ("Japanese singer.", "Den"), "the first biography, named by its server");
        assert_eq!(known.similar, ["Uru"], "the first server's artists alike");
        let asked = net.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 4, "{asked:?}");
        assert!(asked.iter().all(|url| !url.starts_with("https://lab.")), "a server without the artist is not asked");

        let mut known = Known { bio: "Kept.".into(), similar: vec!["Kept".into()], ..Default::default() };
        from_servers(&mut known, &lib, &Saved::default(), &keys, "Nobody");
        assert_eq!((known.bio.as_str(), known.similar.len()), ("Kept.", 1), "an artist no server holds asks nothing");

        let locked = crate::servers::keys::Keys::derived(directory.path().join("other"));
        assert!(!from_servers(&mut Known::default(), &lib, &Saved::default(), &locked, "Aimer"), "a server whose key does not open was not asked");
    }

    #[test]
    fn what_an_earlier_run_read_shows_at_once_and_asks_nobody() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("notes.db");
        let known = Known { bio: "English singer.".into(), ..Default::default() };
        let policy = chilpa_core::network::current();
        if !policy.artist_network() { return; }
        let network = Network { known: Arc::default(), notes: Arc::new(Notes::new(path.clone())), catalog: crate::source_catalog::Catalog::new(), servers: Mutex::default() };
        network.serve(vec!["b".into(), "a".into()]);
        Notes::new(path).put(&network.key("David Bowie", true), &known, now() + 100);
        assert_eq!(network.peek("David Bowie", true), known, "the page, before its panel opens");
        assert_eq!(network.of("David Bowie", &[], true, None), known, "not loading");
        network.clear();
        assert_eq!(network.of("david bowie", &[], true, None), known);
        network.serve(vec!["a".into()]);
        assert_eq!(network.peek("David Bowie", true), Known::default(), "a server taken away takes its text along");
        network.serve(vec!["a".into(), "b".into()]);
        assert_eq!(network.peek("David Bowie", true), known);
    }

    #[test]
    fn a_date_says_as_much_as_is_known() {
        use chilpa_meta::artist::Date;
        assert_eq!(date_label(&Date { year: 1990, month: 0, day: 0 }), "1990");
        assert_eq!(date_label(&Date { year: 1990, month: 5, day: 0 }), "May 1990");
        assert_eq!(date_label(&Date { year: 1990, month: 5, day: 14 }), "14 May 1990");
    }

    #[test]
    fn artists_alike_leave_out_the_blocked_and_come_back_unblocked() {
        let known = Known { similar: vec!["Uru".into(), "Eve".into()], ..Default::default() };
        let blocking = crate::blacklist::Blacklist::of(&["uru"], &[], &[]);
        assert_eq!(known.json(false, &blocking)["similar"], json!(["Eve"]), "YOU MAY ALSO LIKE");
        assert_eq!(shown_similar(&known.similar, &blocking), ["Eve"], "the library page's shelf");
        assert_eq!(known.similar, ["Uru", "Eve"], "what is kept stays whole");
        let open = crate::blacklist::Blacklist::default();
        assert_eq!(known.json(false, &open)["similar"], json!(["Uru", "Eve"]), "unblocked, it is back");
    }
}
