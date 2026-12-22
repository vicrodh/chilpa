//! Changes asked of a Jellyfin server's playlist against synthetic answers
//! shaped as 10.10.7's (204 for a change, the items read back), into a
//! library in memory. The server's own list is simulated where the order
//! matters: a move takes the entry and puts it at its new index.

use super::*;
use chilpa_servers::{Reply, Request};
use std::collections::VecDeque;

const USER: &str = "501512e000854c8d832d2f1d2a26a0a0";
const ROAD: &str = "b3a91c5e0d7f4e2a9c6b1f8e2d4a7c30";
const FIRST_SONG_1: &str = "d29818a3701ef1b2d7fb8c90e2c0f2b2";
const COMP_TRACK_1: &str = "5d0a04cb4d421afbbd017f0be4168548";
const COMP_TRACK_2: &str = "7a12ca93c59e64ce0a53286039943fd7";
const ELSEWHERE: &str = "ab93228537aa8104f4f440f2d4bdc42e";
const VIDEO: &str = "9e1f2a3b4c5d4e6f8a7b6c5d4e3f2a1b";
const PLEX: &str = "http://192.168.0.69:32400";

/// Answers with what it was loaded with, in order, and writes down what it
/// was asked: the method and the address.
#[derive(Default)]
struct Answers {
    replies: Mutex<VecDeque<Result<(u16, String), String>>>,
    asked: Mutex<Vec<(String, String)>>,
}

impl Answers {
    fn with(self, status: u16, body: &str) -> Self {
        self.replies.lock().unwrap().push_back(Ok((status, body.to_string())));
        self
    }
    fn silence(self) -> Self {
        self.replies.lock().unwrap().push_back(Err("the server could not be reached".into()));
        self
    }
    fn asked(&self) -> Vec<(String, String)> {
        self.asked.lock().unwrap().clone()
    }
}

impl Net for Answers {
    fn send(&self, request: &Request) -> Result<Reply, String> {
        self.asked.lock().unwrap().push((request.method.to_string(), request.url.clone()));
        let (status, body) = self.replies.lock().unwrap().pop_front().unwrap_or_else(|| Err("nothing was loaded".into()))?;
        Ok(Reply { status, headers: Default::default(), body: body.into_bytes() })
    }
}

/// A playlist's items as 10.10.7 gives them: each entry known by its item.
fn items(entries: &[&str]) -> String {
    let items: Vec<serde_json::Value> = entries.iter().map(|id| serde_json::json!({"Id": id, "PlaylistItemId": id, "Type": if *id == VIDEO { "MusicVideo" } else { "Audio" }})).collect();
    serde_json::json!({"Items": items, "TotalRecordCount": entries.len(), "StartIndex": 0}).to_string()
}

struct Lab {
    lib: chilpa_library::Library,
    keys: Keys,
    stored: chilpa_library::StoredServer,
    root: std::path::PathBuf,
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Lab {
    /// That server in a library in memory, its catalogue holding `ids`.
    fn server(new: chilpa_library::NewServer, key: chilpa_servers::Credential, ids: &[&str]) -> Lab {
        let lib = chilpa_library::Library::in_memory().unwrap();
        let root = std::env::temp_dir().join(format!("chilpa-writes-{}", new.instance));
        let keys = Keys::derived(root.clone());
        assert!(keys.put(&new.instance, &key));
        let source = lib.add_server(&new).unwrap();
        let stored = lib.server(source).unwrap().unwrap();
        let generation = lib.begin_server_sync(source).unwrap();
        let tracks: Vec<chilpa_library::ServerTrack> = ids
            .iter()
            .map(|&id| chilpa_library::ServerTrack {
                external_id: net::entry(&stored, id),
                title: id.get(..4).unwrap_or(id).to_string(),
                artist: "Band".into(),
                album: "One".into(),
                duration_ms: 1_000,
                ..Default::default()
            })
            .collect();
        lib.save_server_tracks(source, generation, &tracks).unwrap();
        lib.finish_server_sync(source, generation).unwrap();
        Lab { lib, keys, stored, root }
    }

    /// A Plex server whose catalogue holds two tracks, by their ratingKeys.
    fn plex() -> Lab {
        let new = chilpa_library::NewServer {
            provider: "plex".into(),
            instance: super::super::keys::mint(),
            label: "MacMini Plex".into(),
            address: PLEX.into(),
            identity: "f00dfeed".into(),
            libraries: "[]".into(),
            details: "{}".into(),
            ..Default::default()
        };
        Lab::server(new, chilpa_servers::Credential::Plex { account: "acct".into(), server: "srv".into() }, &["17", "8"])
    }

    /// A Jellyfin server whose catalogue in the library holds three tracks,
    /// and a playlist of it, "Road Trip", that holds `road`.
    fn new(road: &[&str]) -> (Lab, i64) {
        let new = chilpa_library::NewServer {
            provider: "jellyfin".into(),
            instance: super::super::keys::mint(),
            label: "Living room".into(),
            address: "http://jf.lan:8096".into(),
            libraries: "[]".into(),
            details: format!(r#"{{"user_id":"{USER}"}}"#),
            ..Default::default()
        };
        let lab = Lab::server(new, chilpa_servers::Credential::Token { token: "t".into() }, &[FIRST_SONG_1, COMP_TRACK_1, COMP_TRACK_2]);
        let read =
            chilpa_servers::playlist_tracks(&Answers::default().with(200, &items(road)), &net::server(&lab.stored).unwrap(), &chilpa_servers::Credential::Token { token: "t".into() }, ROAD).unwrap();
        let playlist = Playlist { id: ROAD.into(), name: "Road Trip".into(), description: String::new(), editable: Some(true), cover: None };
        let id = mirror(&lab.lib, &lab.stored, &playlist, true, &read).unwrap().id;
        (lab, id)
    }

    fn apply(&self, net: &Answers, playlist: i64, change: Change) -> Written {
        apply(&self.lib, net, &self.keys, &Mutex::new(()), &Write { session:super::super::session::Scope::of(&self.stored), source: self.stored.source_id, playlist, request: "r1".into(), change })
    }

    fn entry(&self, id: &str) -> String {
        net::entry(&self.stored, id)
    }

    /// A cover of the playlist's kept in its server's folder, under the name
    /// a run of covers gives it.
    fn with_cover(&self, playlist: i64) -> std::path::PathBuf {
        let dir = crate::servers::covers_dir(&self.stored.instance);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!("playlist-{playlist}-0000000000000001.jpg"));
        std::fs::write(&file, [0xFF, 0xD8, 0xFF, 0xE0]).unwrap();
        self.lib.connection().execute("UPDATE playlists SET artwork_path = ?1 WHERE id = ?2", (file.display().to_string(), playlist)).unwrap();
        file
    }

    /// The tracks of a playlist in the library, by their ids on the server.
    fn holds(&self, playlist: i64) -> Vec<String> {
        self.lib.playlist_entries(playlist).unwrap().into_iter().map(|e| chilpa_models::RemoteEntry::parse(&e.external_id).unwrap().external_id).collect()
    }
}

#[test]
fn a_track_added_goes_to_the_server_and_the_playlist_is_what_the_server_reads_back() {
    let (lab, road) = Lab::new(&[FIRST_SONG_1, COMP_TRACK_2]);
    let net = Answers::default().with(204, "").with(200, &items(&[FIRST_SONG_1, COMP_TRACK_2, COMP_TRACK_1]));
    let written = lab.apply(&net, road, Change::Add { tracks: vec![lab.entry(COMP_TRACK_1)] });
    assert_eq!((written.why.as_str(), written.playlist, written.request.as_str(), written.missing), ("", road, "r1", false));
    assert_eq!(lab.holds(road), [FIRST_SONG_1, COMP_TRACK_2, COMP_TRACK_1]);
    let asked = net.asked();
    assert_eq!(asked[0], ("POST".to_string(), format!("http://jf.lan:8096/Playlists/{ROAD}/Items?ids={COMP_TRACK_1}&userId={USER}")));
    assert!(asked[1].1.starts_with(&format!("http://jf.lan:8096/Playlists/{ROAD}/Items?")), "read back: {:?}", asked[1]);
}

#[test]
fn a_change_by_row_goes_out_only_while_the_server_has_the_rows_shown() {
    let (lab, road) = Lab::new(&[FIRST_SONG_1, COMP_TRACK_2, COMP_TRACK_1]);
    // Somebody took Comp Track 2 out on the server meanwhile.
    let net = Answers::default().with(200, &items(&[FIRST_SONG_1, COMP_TRACK_1]));
    let written = lab.apply(&net, road, Change::Remove { rows: vec![2] });
    assert!(written.why.contains("changed on Living room"), "{}", written.why);
    assert_eq!(net.asked().len(), 1, "it was read, and nothing was sent");
    assert_eq!(lab.holds(road), [FIRST_SONG_1, COMP_TRACK_1], "the library shows what the server has now");

    let net = Answers::default().with(200, &items(&[FIRST_SONG_1, COMP_TRACK_1])).with(204, "").with(200, &items(&[FIRST_SONG_1]));
    assert_eq!(lab.apply(&net, road, Change::Remove { rows: vec![1] }).why, "");
    assert_eq!(net.asked()[1], ("DELETE".to_string(), format!("http://jf.lan:8096/Playlists/{ROAD}/Items?entryIds={COMP_TRACK_1}")));
    assert_eq!(lab.holds(road), [FIRST_SONG_1]);
}

#[test]
fn rows_move_around_what_the_library_does_not_show() {
    // The server holds a track of a library that was not chosen and a
    // video; the library shows the other three.
    let server = [FIRST_SONG_1, ELSEWHERE, COMP_TRACK_2, VIDEO, COMP_TRACK_1];
    let (lab, road) = Lab::new(&server);
    assert_eq!(lab.holds(road), [FIRST_SONG_1, COMP_TRACK_2, COMP_TRACK_1]);
    // Comp Track 1 to the top: the library's rows in their new order.
    let wanted = [COMP_TRACK_1, ELSEWHERE, FIRST_SONG_1, VIDEO, COMP_TRACK_2];
    // Three moves: two entries of the five stay where they are.
    let net = Answers::default().with(200, &items(&server)).with(204, "").with(204, "").with(204, "").with(200, &items(&wanted));
    let written = lab.apply(&net, road, Change::Reorder { rows: vec![2, 0, 1] });
    assert_eq!(written.why, "");
    let moves: Vec<(String, String)> = net.asked().into_iter().filter(|(_, url)| url.contains("/Move/")).collect();
    assert_eq!(moves.len(), 3);
    // The moves, done on the server's list as the server does them.
    let mut list: Vec<String> = server.iter().map(|s| s.to_string()).collect();
    for (method, url) in &moves {
        assert_eq!(method, "POST");
        let tail = url.split(&format!("/Playlists/{ROAD}/Items/")).nth(1).unwrap();
        let (entry, to) = tail.split_once("/Move/").unwrap();
        let from = list.iter().position(|e| e == entry).unwrap();
        let moved = list.remove(from);
        list.insert(to.parse().unwrap(), moved);
    }
    assert_eq!(list, wanted, "what the library does not show keeps its place");
    assert_eq!(lab.holds(road), [COMP_TRACK_1, FIRST_SONG_1, COMP_TRACK_2]);
}

#[test]
fn a_playlist_the_server_no_longer_has_leaves_here_too() {
    let (lab, road) = Lab::new(&[FIRST_SONG_1]);
    let cover = lab.with_cover(road);
    let net = Answers::default().with(404, "Playlist not found");
    let written = lab.apply(&net, road, Change::Edit { name: Some("Night".into()), description: None });
    assert!(written.why.contains("no longer has this playlist"), "{}", written.why);
    assert_eq!(written.playlist, 0);
    assert!(lab.lib.playlists().unwrap().is_empty(), "gone there, gone here");
    assert!(!cover.exists(), "and its cover with it");
    let _ = std::fs::remove_dir_all(cover.parent().unwrap());
}

#[test]
fn a_change_the_account_may_not_make_is_said_and_the_playlist_is_read_only_after() {
    let (lab, road) = Lab::new(&[FIRST_SONG_1]);
    let net = Answers::default().with(403, "").with(200, &items(&[FIRST_SONG_1]));
    let written = lab.apply(&net, road, Change::Edit { name: Some("Night".into()), description: None });
    assert!(written.why.starts_with("Living room did not take the change"), "{}", written.why);
    let kept = lab.lib.playlists().unwrap().into_iter().find(|p| p.id == road).unwrap();
    assert_eq!((kept.name.as_str(), kept.writable), ("Road Trip", false), "its name as the server has it, and no longer changeable here");
}

#[test]
fn deleting_takes_the_playlist_out_there_and_here_and_creating_reads_the_new_one_in() {
    let (lab, road) = Lab::new(&[FIRST_SONG_1]);
    let cover = lab.with_cover(road);
    let net = Answers::default().with(204, "");
    let written = lab.apply(&net, road, Change::Delete);
    assert_eq!((written.why.as_str(), written.playlist), ("", 0));
    assert_eq!(net.asked()[0], ("DELETE".to_string(), format!("http://jf.lan:8096/Items/{ROAD}")));
    assert!(lab.lib.playlists().unwrap().is_empty());
    assert!(!cover.exists(), "its cover goes with it");
    let _ = std::fs::remove_dir_all(cover.parent().unwrap());

    let made = "0a1b2c3d4e5f60718293a4b5c6d7e8f9";
    let net = Answers::default().with(200, &format!(r#"{{"Id":"{made}"}}"#)).with(200, &items(&[COMP_TRACK_2, FIRST_SONG_1]));
    let written = lab.apply(&net, 0, Change::Create { name: "Night drive".into(), description: String::new(), tracks: vec![lab.entry(COMP_TRACK_2), lab.entry(FIRST_SONG_1)] });
    assert_eq!(written.why, "");
    let created = lab.lib.playlists().unwrap().into_iter().find(|p| p.id == written.playlist).unwrap();
    assert_eq!((created.name.as_str(), created.external_id.as_str(), created.writable, created.server), ("Night drive", made, true, true));
    assert_eq!(lab.holds(created.id), [COMP_TRACK_2, FIRST_SONG_1]);
}

#[test]
fn a_new_playlist_takes_its_description_after_it_is_made() {
    let lab = Lab::plex();
    let made = r#"{"MediaContainer":{"size":1,"Metadata":[{"ratingKey":"44","type":"playlist","title":"Iron Maiden 80s","smart":false}]}}"#;
    let read = r#"{"MediaContainer":{"size":2,"totalSize":2,"Metadata":[{"ratingKey":"17","type":"track","playlistItemID":901},{"ratingKey":"8","type":"track","playlistItemID":902}]}}"#;
    let net = Answers::default().with(200, made).with(200, "").with(200, read);
    let about = "The Iron Maiden records of the eighties";
    let written = lab.apply(&net, 0, Change::Create { name: "Iron Maiden 80s".into(), description: about.into(), tracks: vec![lab.entry("17"), lab.entry("8")] });
    assert_eq!(written.why, "");
    let asked = net.asked();
    let uri = "server%3A%2F%2Ff00dfeed%2Fcom.plexapp.plugins.library%2Flibrary%2Fmetadata%2F17%2C8";
    assert_eq!(asked[0], ("POST".to_string(), format!("{PLEX}/playlists?type=audio&title=Iron%20Maiden%2080s&smart=0&uri={uri}")), "made with its tracks");
    assert_eq!(asked[1], ("PUT".to_string(), format!("{PLEX}/playlists/44?summary=The%20Iron%20Maiden%20records%20of%20the%20eighties")), "then described");
    assert_eq!(asked[2], ("GET".to_string(), format!("{PLEX}/playlists/44/items")), "then read back");
    let created = lab.lib.playlists().unwrap().into_iter().find(|p| p.id == written.playlist).unwrap();
    assert_eq!((created.name.as_str(), created.description.as_str()), ("Iron Maiden 80s", about));
    assert_eq!(lab.holds(created.id), ["17", "8"]);

    // A description the server refuses leaves the playlist made, and says so.
    let net = Answers::default().with(200, made).with(500, "").with(200, read);
    let written = lab.apply(&net, 0, Change::Create { name: "Iron Maiden 80s".into(), description: about.into(), tracks: vec![lab.entry("17")] });
    assert!(written.why.starts_with("MacMini Plex did not take the change") && written.playlist > 0, "{}", written.why);
}

#[test]
fn a_playlist_that_names_a_track_the_library_lacks_asks_for_a_sync_after_a_change() {
    let (lab, road) = Lab::new(&[FIRST_SONG_1]);
    // Read back, it holds a track of a library that was not chosen.
    let net = Answers::default().with(204, "").with(200, &items(&[FIRST_SONG_1, ELSEWHERE, COMP_TRACK_1]));
    let written = lab.apply(&net, road, Change::Add { tracks: vec![lab.entry(COMP_TRACK_1)] });
    assert_eq!((written.why.as_str(), written.missing), ("", true));
    assert_eq!(lab.holds(road), [FIRST_SONG_1, COMP_TRACK_1]);
    let net = Answers::default().with(204, "").with(200, &items(&[FIRST_SONG_1, COMP_TRACK_1, COMP_TRACK_2]));
    assert!(!lab.apply(&net, road, Change::Add { tracks: vec![lab.entry(COMP_TRACK_2)] }).missing, "all of it in the library: nothing to ask for");
}

#[test]
fn a_server_that_does_not_answer_changes_nothing_and_a_foreign_track_goes_nowhere() {
    let (lab, road) = Lab::new(&[FIRST_SONG_1]);
    let net = Answers::default().silence();
    let written = lab.apply(&net, road, Change::Add { tracks: vec![lab.entry(COMP_TRACK_1)] });
    assert!(written.why.contains("could not be reached"), "{}", written.why);
    assert_eq!(net.asked().len(), 1, "nothing read back from a server that is not there");
    assert_eq!(lab.holds(road), [FIRST_SONG_1]);

    let net = Answers::default();
    let foreign = chilpa_models::RemoteEntry::new(chilpa_models::SourceId::new("jellyfin", "another"), COMP_TRACK_1).to_entry();
    let written = lab.apply(&net, road, Change::Add { tracks: vec![foreign] });
    assert!(!written.why.is_empty() && net.asked().is_empty(), "another server's track is not sent: {}", written.why);
}

#[test]
fn a_playlist_that_waited_here_is_made_on_its_server_with_its_first_tracks_and_keeps_its_row() {
    let lab = Lab::plex();
    let about = "The Iron Maiden records of the eighties";
    let waiting = lab.lib.create_unsent_server_playlist(lab.stored.source_id, "Iron Maiden 80s", about).unwrap();
    let folder = lab.lib.create_playlist_folder("Metal", "").unwrap();
    lab.lib.move_playlist_to_folder(waiting, Some(folder)).unwrap();
    let made = r#"{"MediaContainer":{"size":1,"Metadata":[{"ratingKey":"44","type":"playlist","title":"Iron Maiden 80s","smart":false}]}}"#;
    let read = r#"{"MediaContainer":{"size":2,"totalSize":2,"Metadata":[{"ratingKey":"17","type":"track","playlistItemID":901},{"ratingKey":"8","type":"track","playlistItemID":902}]}}"#;
    let net = Answers::default().with(200, made).with(200, "").with(200, read);
    let written = lab.apply(&net, waiting, Change::Create { name: "Iron Maiden 80s".into(), description: about.into(), tracks: vec![lab.entry("17"), lab.entry("8")] });
    assert_eq!((written.why.as_str(), written.asked, written.playlist), ("", waiting, waiting));
    let asked = net.asked();
    let uri = "server%3A%2F%2Ff00dfeed%2Fcom.plexapp.plugins.library%2Flibrary%2Fmetadata%2F17%2C8";
    assert_eq!(asked[0], ("POST".to_string(), format!("{PLEX}/playlists?type=audio&title=Iron%20Maiden%2080s&smart=0&uri={uri}")), "one create, with the tracks");
    assert_eq!(asked[1].0, "PUT", "then described");
    assert_eq!(asked.len(), 3, "then read back");
    let all = lab.lib.playlists().unwrap();
    assert_eq!(all.len(), 1, "the row that waited, not a second one");
    assert_eq!((all[0].id, all[0].unsent, all[0].external_id.as_str(), all[0].folder_id), (waiting, false, "44", Some(folder)), "on the server now, in its folder");
    assert_eq!(lab.holds(waiting), ["17", "8"]);

    // Refused, it keeps waiting, and nothing is read back from a playlist
    // the server does not have.
    let night = lab.lib.create_unsent_server_playlist(lab.stored.source_id, "Night", "").unwrap();
    let net = Answers::default().with(500, "");
    let written = lab.apply(&net, night, Change::Create { name: "Night".into(), description: String::new(), tracks: vec![lab.entry("17")] });
    assert!(written.why.starts_with("MacMini Plex did not take the change"), "{}", written.why);
    assert_eq!(net.asked().len(), 1);
    assert!(lab.lib.playlists().unwrap().into_iter().any(|p| p.id == night && p.unsent));
}
