use super::*;
use crate::store::{NewServer, ServerTrack};

fn new_server(instance: &str) -> NewServer {
    NewServer {
        provider: "example-server".into(),
        instance: instance.into(),
        label: format!("Server {instance}"),
        icon: "server".into(),
        address: format!("http://{instance}.lan:4533"),
        libraries: "[]".into(),
        details: "{}".into(),
        ..NewServer::default()
    }
}

/// A server whose catalogue holds these tracks, by their entries.
fn synced(lib: &Library, instance: &str, entries: &[&str]) -> i64 {
    let source = lib.add_server(&new_server(instance)).unwrap();
    let generation = lib.begin_server_sync(source).unwrap();
    let tracks: Vec<ServerTrack> = entries
        .iter()
        .map(|e| ServerTrack {
            external_id: e.to_string(),
            title: format!("Song {e}"),
            artist: "Band".into(),
            album: "One".into(),
            album_artist: "Band".into(),
            duration_ms: 1_000,
            ..ServerTrack::default()
        })
        .collect();
    lib.save_server_tracks(source, generation, &tracks).unwrap();
    lib.finish_server_sync(source, generation).unwrap();
    source
}

fn listed(id: &str, name: &str, writable: bool, entries: &[&str]) -> ServerPlaylist {
    ServerPlaylist { external_id: id.into(), name: name.into(), description: String::new(), writable, cover: None, entries: entries.iter().map(|e| e.to_string()).collect() }
}

#[test]
fn a_server_s_playlist_keeps_its_order_and_repeats_and_counts_what_the_library_lacks() {
    let lib = Library::in_memory().unwrap();
    let source = synced(&lib, "aaaa", &["1", "2", "3"]);
    let mirrored = lib.mirror_server_playlist(source, &listed("pl-1", "Road", true, &["3", "1", "9", "3"])).unwrap();
    assert_eq!(mirrored.left_out, 1, "track 9 is not in the library");
    assert_eq!((mirrored.kept.as_slice(), mirrored.changed), (&[0, 1, 3][..], true), "rows are the entries at 0, 1 and 3; new rows are a change");
    let stored = lib.playlists().unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!((stored[0].id, stored[0].server, stored[0].writable, stored[0].left_out), (mirrored.id, true, true, 1), "the server's, changeable there, one left out");
    assert_eq!((stored[0].external_id.as_str(), stored[0].name.as_str(), stored[0].track_count), ("pl-1", "Road", 3));
    let order: Vec<String> = lib.playlist_entries(mirrored.id).unwrap().into_iter().map(|e| e.external_id).collect();
    assert_eq!(order, ["3", "1", "3"], "the server's order, the repeat kept");
    assert!(lib.playlist_entries(mirrored.id).unwrap().iter().all(|e| e.track_id.is_some() && e.source_id == Some(source)));
    assert_eq!(lib.server_playlists_left_out(source).unwrap(), 1);

    let local = lib.create_playlist(lib.source_id("local", "default").unwrap(), "Mine", "").unwrap();
    let mine = lib.playlists().unwrap().into_iter().find(|p| p.id == local).unwrap();
    assert!(!mine.server && mine.left_out == 0, "one of ours is not a server's");
}

#[test]
fn reading_the_same_playlist_again_writes_nothing_and_keeps_what_was_done_here() {
    let lib = Library::in_memory().unwrap();
    let source = synced(&lib, "aaaa", &["1", "2"]);
    let first = listed("pl-1", "Road", true, &["1", "2"]);
    let id = lib.mirror_server_playlist(source, &first).unwrap().id;
    let folder = lib.create_playlist_folder("Servers", "accent").unwrap();
    lib.move_playlist_to_folder(id, Some(folder)).unwrap();
    lib.record_playlist_play(id).unwrap();
    lib.db.execute("UPDATE playlists SET updated_at = 5 WHERE id = ?1", [id]).unwrap();

    let again = lib.mirror_server_playlist(source, &first).unwrap();
    assert_eq!((again.id, again.changed), (id, false), "the same rows are no change");
    let again = &lib.playlists().unwrap()[0];
    assert_eq!((again.folder_id, again.play_count, again.updated_at), (Some(folder), 1, 5), "nothing was written");

    let renamed = ServerPlaylist { name: "Road trip".into(), description: "For the drive".into(), writable: false, entries: vec!["2".into()], ..first };
    lib.mirror_server_playlist(source, &renamed).unwrap();
    let changed = &lib.playlists().unwrap()[0];
    assert_eq!((changed.id, changed.name.as_str(), changed.description.as_str(), changed.track_count), (id, "Road trip", "For the drive", 1));
    assert_eq!(changed.folder_id, Some(folder), "its folder here stays");
    assert!(!changed.writable, "the server took it from the account");
    assert!(changed.updated_at > 5);
}

#[test]
fn a_playlist_the_server_no_longer_lists_leaves_and_nothing_else_does() {
    let lib = Library::in_memory().unwrap();
    let source = synced(&lib, "aaaa", &["1"]);
    let other = lib.add_server(&new_server("bbbb")).unwrap();
    lib.mirror_server_playlist(source, &listed("pl-1", "Kept", true, &["1"])).unwrap();
    lib.mirror_server_playlist(source, &listed("pl-2", "Deleted there", true, &["1"])).unwrap();
    lib.mirror_server_playlist(other, &listed("pl-2", "Another server's", true, &[])).unwrap();
    lib.create_playlist(lib.source_id("local", "default").unwrap(), "Mine", "").unwrap();
    assert_eq!(lib.removal(source).unwrap().playlists, 2);

    assert_eq!(lib.prune_server_playlists(source, &["pl-1".to_string()]).unwrap(), 1);
    let mut names: Vec<String> = lib.playlists().unwrap().into_iter().map(|p| p.name).collect();
    names.sort();
    assert_eq!(names, ["Another server's", "Kept", "Mine"]);
    assert_eq!(lib.track_count(false).unwrap(), 1, "a playlist is a view: its tracks stay");

    lib.remove_source(source).unwrap();
    assert!(lib.playlists().unwrap().iter().all(|p| p.name != "Kept"), "removing the server takes its playlists");
}

#[test]
fn a_playlist_made_here_waits_unsent_and_a_reading_of_the_server_leaves_it_alone() {
    let lib = Library::in_memory().unwrap();
    let source = synced(&lib, "aaaa", &["1", "2"]);
    let road = lib.mirror_server_playlist(source, &listed("pl-1", "Road", true, &["1"])).unwrap().id;
    let waiting = lib.create_unsent_server_playlist(source, "Night", "For the drive home").unwrap();
    let stored = lib.playlists().unwrap().into_iter().find(|p| p.id == waiting).unwrap();
    assert_eq!((stored.server, stored.unsent, stored.writable, stored.track_count), (true, true, true, 0), "the server's, not sent, empty");
    assert_eq!((stored.external_id.as_str(), stored.description.as_str()), ("", "For the drive home"));
    // The server's whole list does not name it: only what it lists goes.
    assert_eq!(lib.prune_server_playlists(source, &[]).unwrap(), 1, "Road is gone from the server");
    let left: Vec<i64> = lib.playlists().unwrap().into_iter().filter(|p| p.source_id == source).map(|p| p.id).collect();
    assert_eq!(left, [waiting], "the unsent one stays");
    assert_ne!(road, waiting);
}

#[test]
fn a_playlist_sent_takes_its_server_id_and_keeps_its_place() {
    let lib = Library::in_memory().unwrap();
    let source = synced(&lib, "aaaa", &["1", "2"]);
    let waiting = lib.create_unsent_server_playlist(source, "Night", "").unwrap();
    let folder = lib.create_playlist_folder("Drives", "").unwrap();
    lib.move_playlist_to_folder(waiting, Some(folder)).unwrap();
    let before = lib.playlists().unwrap().into_iter().find(|p| p.id == waiting).unwrap();
    assert!(lib.bind_unsent(waiting, "pl-9").unwrap());
    assert!(!lib.bind_unsent(waiting, "pl-10").unwrap(), "sent once");
    let mirrored = lib.mirror_server_playlist(source, &listed("pl-9", "Night", true, &["2", "1"])).unwrap();
    assert_eq!(mirrored.id, waiting, "the same row, not a second playlist");
    let after = lib.playlists().unwrap().into_iter().find(|p| p.id == waiting).unwrap();
    assert_eq!((after.unsent, after.external_id.as_str(), after.track_count), (false, "pl-9", 2));
    assert_eq!((after.folder_id, after.custom_position), (before.folder_id, before.custom_position), "its folder and its place");
    assert_eq!(lib.playlists().unwrap().iter().filter(|p| p.source_id == source).count(), 1);
}

#[test]
fn a_playlist_not_sent_outlives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let waiting = {
        let lib = Library::open(&path).unwrap();
        let source = synced(&lib, "aaaa", &["1"]);
        lib.create_unsent_server_playlist(source, "Night", "").unwrap()
    };
    let lib = Library::open(&path).unwrap();
    let stored = lib.playlists().unwrap().into_iter().find(|p| p.id == waiting).unwrap();
    assert!(stored.unsent && stored.name == "Night", "still waiting for its first tracks");
}

#[test]
fn a_server_playlist_cover_is_queued_fetched_replaced_and_cleared() {
    let lib = Library::in_memory().unwrap();
    let source = synced(&lib, "aaaa", &["1"]);
    let mut road = listed("pl-1", "Road", true, &["1"]);
    road.cover = Some("pl-1_1".into());
    let id = lib.mirror_server_playlist(source, &road).unwrap().id;
    assert_eq!(lib.pending_server_playlist_covers_after(source, 0, 10).unwrap(), vec![(id, "pl-1_1".into())]);
    assert_eq!(lib.server_playlist_cover(id).unwrap().as_deref(), Some("pl-1_1"));

    // Once fetched, mirroring the same cover id again asks for nothing.
    assert!(lib.set_server_playlist_cover(id, "pl-1_1", Some("/cache/playlist-1-a.jpg")).unwrap(), "it had none");
    assert!(!lib.set_server_playlist_cover(id, "pl-1_1", Some("/cache/playlist-1-a.jpg")).unwrap(), "the same picture is no change");
    assert!(lib.pending_server_playlist_covers_after(source, 0, 10).unwrap().is_empty());
    assert!(!lib.mirror_server_playlist(source, &road).unwrap().dropped_cover);
    assert!(lib.pending_server_playlist_covers_after(source, 0, 10).unwrap().is_empty());
    assert_eq!(lib.playlists().unwrap()[0].artwork_path.as_deref(), Some("/cache/playlist-1-a.jpg"));

    // A new cover id queues a refetch; a late finish for the old id is ignored,
    // and the new one is a change.
    road.cover = Some("pl-1_2".into());
    lib.mirror_server_playlist(source, &road).unwrap();
    assert_eq!(lib.pending_server_playlist_covers_after(source, 0, 10).unwrap(), vec![(id, "pl-1_2".into())]);
    assert!(!lib.set_server_playlist_cover(id, "pl-1_1", Some("/cache/stale.jpg")).unwrap());
    assert_eq!(lib.pending_server_playlist_covers_after(source, 0, 10).unwrap(), vec![(id, "pl-1_2".into())], "stale write never marks the newer cover fetched");
    assert_eq!(lib.playlists().unwrap()[0].artwork_path.as_deref(), Some("/cache/playlist-1-a.jpg"));
    assert!(lib.set_server_playlist_cover(id, "pl-1_2", Some("/cache/playlist-1-b.jpg")).unwrap());

    // Removing the cover id clears artwork_path so the playlist falls back.
    road.cover = None;
    assert!(lib.mirror_server_playlist(source, &road).unwrap().dropped_cover, "the one it showed is let go");
    assert!(!lib.mirror_server_playlist(source, &road).unwrap().dropped_cover, "and only once");
    assert!(lib.pending_server_playlist_covers_after(source, 0, 10).unwrap().is_empty());
    assert_eq!(lib.server_playlist_cover(id).unwrap(), None);
    assert_eq!(lib.playlists().unwrap()[0].artwork_path, None);

    // A cover the server has no picture for leaves a playlist without one as it was.
    road.cover = Some("pl-1_3".into());
    lib.mirror_server_playlist(source, &road).unwrap();
    assert!(!lib.set_server_playlist_cover(id, "pl-1_3", None).unwrap());
    assert!(lib.pending_server_playlist_covers_after(source, 0, 10).unwrap().is_empty());
}

#[test]
fn a_server_playlist_read_again_with_the_same_cover_writes_nothing() {
    let lib = Library::in_memory().unwrap();
    let source = synced(&lib, "aaaa", &["1"]);
    let mut road = listed("pl-1", "Road", true, &["1"]);
    road.cover = Some("pl-1_1".into());
    let id = lib.mirror_server_playlist(source, &road).unwrap().id;
    lib.set_server_playlist_cover(id, "pl-1_1", Some("/cache/playlist-1-a.jpg")).unwrap();
    let before = lib.db.total_changes();
    lib.mirror_server_playlist(source, &road).unwrap();
    assert_eq!(lib.db.total_changes(), before, "a sync that reads the same playlist writes no row");
    assert!(lib.pending_server_playlist_covers_after(source, 0, 10).unwrap().is_empty(), "its cover stays fetched");
}
