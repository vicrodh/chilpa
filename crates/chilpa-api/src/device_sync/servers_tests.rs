//! A playlist of a server goes to a player: from the server through a folder
//! that goes away, from the offline copy, and not at all when it is there.
use super::*;
use crate::device_sync::{work, Pick, Store, UiError};
use chilpa_library::Library;
use chilpa_sync::Cancellation;
use std::path::{Path, PathBuf};
use crate::servers::offline::{fixture, keep_offline, silence};
use chilpa_sync::Approvals;
use std::io::{Read, Write};
use std::sync::{atomic::{AtomicUsize, Ordering}, Mutex};

/// Answers every request with the song, or the range of it that is asked, and counts the whole ones.
fn server() -> (String, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/original", listener.local_addr().unwrap());
    let (asked, whole) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (seen, sent) = (asked.clone(), whole.clone());
    std::thread::spawn(move || for peer in listener.incoming() {
        let mut peer = peer.unwrap();
        let mut request = [0u8; 4096];
        let count = peer.read(&mut request).unwrap_or(0);
        let song = silence();
        seen.fetch_add(1, Ordering::Relaxed);
        let range = if String::from_utf8_lossy(&request[..count]).to_ascii_lowercase().contains("range: bytes=0-") {
            format!("206 Partial Content\r\nContent-Range: bytes 0-{}/{}", song.len() - 1, song.len())
        } else { sent.fetch_add(1, Ordering::Relaxed); "200 OK".into() };
        let _ = write!(peer, "HTTP/1.1 {range}\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", song.len());
        let _ = peer.write_all(&song);
    });
    (address, asked, whole)
}

struct Player { root: tempfile::TempDir, store: Store, profile: crate::device_sync::Profile }
impl Player {
    fn new(key: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let music = root.path().join("player");
        std::fs::create_dir(&music).unwrap();
        let store = Store { directory: root.path().join("profiles") };
        std::fs::create_dir(&store.directory).unwrap();
        let profile = work::add(&store, "mounted", "Player", music.to_str().unwrap(), &Cancellation::default()).unwrap();
        let pick = Pick::Playlist { id: format!("playlist:{key}"), name: "Theirs".into(), key: key.into() };
        let profile = work::save_selection(&store, &profile.id, vec![pick], true).unwrap();
        Self { root, store, profile }
    }
    fn staging(&self) -> PathBuf { self.root.path().join("staging") }
    fn review(&self, library: &Path, access: &Access) -> work::Ready {
        work::prepare(&self.store, library, access, &self.staging(), self.profile.clone(), "mounted".into(), false, Vec::new(), &Cancellation::default(), &Arc::new(Mutex::new(None))).unwrap()
    }
    fn sync(&self, library: &Path, access: &Access, ready: work::Ready) -> Result<(), UiError> {
        work::apply(&self.store, library, access, &self.staging(), ready, Approvals { managed: true, other: true, foreign: true }, false,
            &Cancellation::default(), &Arc::new(Mutex::new(None)), &Arc::new(Mutex::new(None))).map(|_| ())
    }
    fn files(&self, extension: &str) -> Vec<Vec<u8>> {
        walk(&self.root.path().join("player"), extension).into_iter().map(|path| std::fs::read(path).unwrap()).collect()
    }
}

fn walk(folder: &Path, extension: &str) -> Vec<PathBuf> {
    std::fs::read_dir(folder).unwrap().flatten().map(|entry| entry.path()).flat_map(|path|
        if path.is_dir() { walk(&path, extension) } else if path.extension().is_some_and(|e| e == extension) { vec![path] } else { Vec::new() }).collect()
}

fn playlist(library: &Library, track: &Track) -> String {
    let id = library.create_playlist(track.source, "Theirs", "").unwrap();
    library.set_playlist_entries(id, &[chilpa_library::PlaylistEntry { track_id: Some(track.id), source_id: Some(track.source), external_id: track.entry.clone() }]).unwrap();
    library.playlist_sync_key(id).unwrap().unwrap()
}

#[test]
fn a_servers_playlist_passes_through_a_folder_that_goes_away_and_is_not_asked_for_again() {
    let (address, asked, whole) = server();
    let (root, library, keys, track) = fixture(&address);
    let (path, access) = (root.path().join("library.sqlite3"), access(Some(Arc::new(keys))));
    let player = Player::new(&playlist(&library, &track));
    let ready = player.review(&path, &access);
    assert_eq!((ready.tracks, ready.left_out.len(), whole.load(Ordering::Relaxed)), (1, 0, 0), "a review downloads nothing");
    player.sync(&path, &access, ready).unwrap();
    assert_eq!(player.files("wav"), [silence()]);
    assert!(String::from_utf8(player.files("m3u8").remove(0)).unwrap().contains(".wav"));
    assert!(!player.staging().exists(), "the folder goes away with the sync");
    let before = asked.load(Ordering::Relaxed);
    let again = player.review(&path, &access);
    assert!(again.plan.actions().is_empty());
    assert_eq!(asked.load(Ordering::Relaxed), before, "what is on the player is not asked for");
}

#[test]
fn an_offline_copy_goes_to_the_player_and_stays_where_it_was() {
    let (address, asked, _) = server();
    let (root, library, keys, track) = fixture(&address);
    keep_offline(&library, &root.path().join("OfflineFolder"), &keys, &track);
    let before = asked.load(Ordering::Relaxed);
    let (path, access) = (root.path().join("library.sqlite3"), access(Some(Arc::new(keys))));
    let player = Player::new(&playlist(&library, &track));
    let ready = player.review(&path, &access);
    player.sync(&path, &access, ready).unwrap();
    assert_eq!(player.files("wav"), [silence()]);
    assert_eq!(asked.load(Ordering::Relaxed), before, "nothing is asked of the server");
    let server = library.server(track.source).unwrap().unwrap();
    let copy = library.offline_copy(track.source, &server.account, &server.identity, &track.entry).unwrap().unwrap();
    assert!(Path::new(&copy.path).is_file());
}

#[test]
fn a_silent_server_leaves_its_songs_off_and_removes_none_already_there() {
    let (address, _, _) = server();
    let (root, library, keys, track) = fixture(&address);
    let (path, access) = (root.path().join("library.sqlite3"), access(Some(Arc::new(keys))));
    let key = playlist(&library, &track);
    let player = Player::new(&key);
    let ready = player.review(&path, &access);
    player.sync(&path, &access, ready).unwrap();
    // A new version of the song, on a server that no longer answers.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    library.connection().execute("UPDATE tracks SET revision=?1 WHERE id=?2", rusqlite::params![format!("v2 http://{closed}/original"), track.id]).unwrap();
    let ready = player.review(&path, &access);
    assert_eq!(ready.left_out, ["Silent fixture"]);
    player.sync(&path, &access, ready).unwrap();
    assert_eq!(player.files("wav"), [silence()], "the copy it had stays");
}

#[test]
fn a_song_erased_on_the_player_whose_server_is_gone_does_not_stop_the_sync() {
    let (address, _, _) = server();
    let (root, library, keys, track) = fixture(&address);
    let (path, access) = (root.path().join("library.sqlite3"), access(Some(Arc::new(keys))));
    let player = Player::new(&playlist(&library, &track));
    let ready = player.review(&path, &access);
    player.sync(&path, &access, ready).unwrap();
    for file in walk(&player.root.path().join("player"), "wav") { std::fs::remove_file(file).unwrap(); }
    let back = player.review(&path, &access);
    assert_eq!(back.plan.remote_recipes().len(), 1, "its server still has it");
    // Without what signs the request, nothing can be asked of the server.
    let ready = player.review(&path, &Access::default());
    assert_eq!((ready.left_out.len(), ready.plan.remote_recipes().len()), (1, 0));
    player.sync(&path, &Access::default(), ready).unwrap();
}

#[test]
fn a_song_that_does_not_come_is_left_off_by_the_next_review() {
    // It answers the measure and then refuses the song itself.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/original", listener.local_addr().unwrap());
    std::thread::spawn(move || for peer in listener.incoming() {
        let mut peer = peer.unwrap();
        let mut request = [0u8; 4096];
        let count = peer.read(&mut request).unwrap_or(0);
        let ranged = String::from_utf8_lossy(&request[..count]).to_ascii_lowercase().contains("range:");
        let _ = peer.write_all(if ranged { b"HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nContent-Range: bytes 0-3/444\r\nContent-Length: 4\r\nConnection: close\r\n\r\nRIFF".as_slice() }
            else { b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n" });
    });
    let (root, library, keys, track) = fixture(&address);
    let (path, access) = (root.path().join("library.sqlite3"), access(Some(Arc::new(keys))));
    let player = Player::new(&playlist(&library, &track));
    let ready = player.review(&path, &access);
    assert!(player.sync(&path, &access, ready).is_err());
    assert!(player.files("wav").is_empty() && player.staging().exists());
    let next = player.review(&path, &access);
    assert_eq!(next.left_out, ["Silent fixture"]);
    player.sync(&path, &access, next).unwrap();
    assert!(!player.staging().exists());
    assert_eq!(player.review(&path, &access).left_out, ["Silent fixture"], "a good sync does not bring the failure back");
}
