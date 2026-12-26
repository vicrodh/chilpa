//! Items kept in a mixtape and looked for again after the library changed.

use super::*;
use crate::store;
use chilpa_library::{NewServer, PlaylistEntry, PlaylistTrackMetadata, ServerPlaylist, ServerTrack};
use rusqlite::params;

const NOW: i64 = 1_800_000_000;

pub(super) fn library() -> (Library, i64) {
    let lib = Library::in_memory().unwrap();
    let home = lib.source_id("local", "default").unwrap();
    (lib, home)
}

pub(super) fn run(lib: &Library, sql: &str) { lib.connection().execute_batch(sql).unwrap() }

fn album(lib: &Library, id: i64, title: &str, artist: &str) {
    lib.connection().execute("INSERT INTO albums(id, title, album_artist) VALUES (?1, ?2, ?3)", params![id, title, artist]).unwrap();
}

/// A file of a record, the `id`th on its disc and `id` seconds long.
fn track(lib: &Library, home: i64, id: i64, album: i64, path: &str, artist: &str) {
    lib.connection().execute(
        "INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, track_number, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?1, ?1 * 1000, 1)",
        params![id, home, path, format!("Song {id}"), artist, album]).unwrap();
}

/// Records 1, "First" (tracks 1 and 2), and 2, "Second" (track 3).
fn two_records() -> (Library, i64) {
    let (lib, home) = library();
    album(&lib, 1, "First", "Ana");
    album(&lib, 2, "Second", "Ana");
    track(&lib, home, 1, 1, "/m/First/1.flac", "Ana");
    track(&lib, home, 2, 1, "/m/First/2.flac", "Ana");
    track(&lib, home, 3, 2, "/m/Second/3.flac", "Ana");
    (lib, home)
}

pub(super) fn keep(lib: &Library, item: Option<NewItem>) -> i64 {
    store::create(lib, "Kept", &[item.expect("it has a reference that lasts")], NOW).unwrap()
}

/// The one item of a mixtape, as the library has it now.
pub(super) fn kept(lib: &Library, mixtape: i64) -> NewItem {
    let [item] = <[_; 1]>::try_from(store::items(lib, mixtape).unwrap()).unwrap();
    item.item
}

pub(super) fn now(lib: &Library, mixtape: i64) -> Found { find(lib, &kept(lib, mixtape)).unwrap() }
pub(super) fn record(lib: &Library, mixtape: i64) -> Option<i64> { album_now(lib, &kept(lib, mixtape)).unwrap() }
pub(super) fn tracks<const N: usize>(paths: [&str; N]) -> Found { Found::Tracks(paths.map(String::from).to_vec()) }

fn new_server(instance: &str) -> NewServer {
    NewServer {
        provider: "server".into(), instance: instance.into(), label: "Home".into(), icon: "server".into(), address: "http://one.lan".into(),
        account: "me".into(), identity: instance.into(), product: String::new(), libraries: "[]".into(), details: "{}".into(), offline_folder: String::new(),
    }
}

/// How the queue names a server's track.
fn on_server(id: &str) -> String { RemoteEntry::new(SourceId::new("server", "one:8080"), id).to_entry() }

fn sync(lib: &Library, source: i64) {
    let one = |n: u16| ServerTrack {
        external_id: on_server(&format!("tr/{n}")), title: format!("Song {n}"), artist: "Ana".into(), album: "Away".into(), album_artist: "Ana".into(),
        album_key: "al 1".into(), track_number: Some(n), year: Some(1999), ..Default::default()
    };
    let generation = lib.begin_server_sync(source).unwrap();
    lib.save_server_tracks(source, generation, &[one(2), one(1)]).unwrap();
    lib.finish_server_sync(source, generation).unwrap();
}

/// A server with one record of two tracks. Answers its source and the record.
fn with_server(lib: &Library) -> (i64, i64) {
    let source = lib.add_server(&new_server("one:8080")).unwrap();
    sync(lib, source);
    let album = lib.connection().query_row("SELECT id FROM albums WHERE title = 'Away'", [], |r| r.get(0)).unwrap();
    (source, album)
}

fn id_of(lib: &Library, entry: &str) -> i64 {
    lib.connection().query_row("SELECT id FROM tracks WHERE external_id = ?1", [entry], |r| r.get(0)).unwrap()
}

fn listed(name: &str, entries: &[String]) -> ServerPlaylist {
    ServerPlaylist { external_id: "pl-1".into(), name: name.into(), description: String::new(), writable: true, cover: None, entries: entries.to_vec() }
}

#[test]
fn something_of_the_library_is_kept_with_what_a_row_draws() {
    let (lib, home) = two_records();
    run(&lib, "UPDATE albums SET year = 1987, artwork_path = '/c.jpg' WHERE id = 1; UPDATE tracks SET track_number = 9 WHERE id = 1;");
    let local = |kind, reference: &str, track_id, ids: &[i64]| ItemRef {
        kind, origin: Origin::Local, provider: String::new(), instance: String::new(), reference: reference.into(), track_id,
        members: ids.iter().map(|id| Member { id: *id, duration_ms: id * 1_000 }).collect() };
    let song = of_track(&lib, 1).unwrap().unwrap();
    assert_eq!(song, NewItem { target: local(Kind::Track, "/m/First/1.flac", Some(1), &[1]), title: "Song 1".into(), artist: "Ana".into(),
        cover: "/c.jpg".into(), year: Some(1987), tracks: None, source_name: String::new() });
    let disc = of_album(&lib, 1).unwrap().unwrap();
    assert_eq!(disc, NewItem { target: local(Kind::Album, "", None, &[2, 1]), title: "First".into(), artist: "Ana".into(),
        cover: "/c.jpg".into(), year: Some(1987), tracks: Some(2), source_name: String::new() }, "its tracks are in the order of its page");
    run(&lib, "UPDATE tracks SET present = 0 WHERE id = 2;");
    assert_eq!(of_album(&lib, 1).unwrap().unwrap().target, disc.target, "a track that is missing is still one of its own");

    let (_, away) = with_server(&lib);
    let disc = of_album(&lib, away).unwrap().unwrap();
    let served = |kind, reference: &str| ItemRef {
        kind, origin: Origin::Server, provider: "server".into(), instance: "one:8080".into(), reference: reference.into(), track_id: None, members: Vec::new() };
    assert_eq!((&disc.target, disc.tracks, disc.source_name.as_str()), (&served(Kind::Album, "al 1"), Some(2), "Home"));
    assert_eq!(of_track(&lib, id_of(&lib, &on_server("tr/1"))).unwrap().unwrap().target, served(Kind::Track, "tr/1"), "its id on the server");

    let mine = lib.create_playlist(home, "Mine", "").unwrap();
    lib.set_playlist_entries(mine, &lib.playlist_entries_for_tracks(&[1, 3]).unwrap()).unwrap();
    let list = of_playlist(&lib, mine).unwrap().unwrap();
    assert_eq!((list.target.origin, list.target.reference.clone(), list.title.as_str(), list.cover.as_str(), list.tracks),
        (Origin::Chilpa, lib.playlist_sync_key(mine).unwrap().unwrap(), "Mine", "/c.jpg", Some(2)));
}

#[test]
fn what_has_no_lasting_reference_is_not_kept() {
    let (lib, _) = two_records();
    let (source, _) = with_server(&lib);
    for missing in [-1, 0, 999] {
        assert_eq!(of_track(&lib, missing).unwrap(), None);
        assert_eq!(of_album(&lib, missing).unwrap(), None);
        assert_eq!(of_playlist(&lib, missing).unwrap(), None);
    }
    let unsent = lib.create_unsent_server_playlist(source, "Soon", "").unwrap();
    assert_eq!(of_playlist(&lib, unsent).unwrap(), None, "its server has not named it yet");
    let plugin = lib.source_id("plugin", "app.radio").unwrap();
    let passing = lib.sync_source_playlist(plugin, "handle:7", "Passing", "", None).unwrap();
    assert_eq!(of_playlist(&lib, passing).unwrap(), None);
    // What was imported from a plugin is grouped by title and artist: the
    // plugin has no such record to be asked for.
    lib.save_server_tracks(plugin, 1, &[ServerTrack { external_id: "remote:plugin/app.radio/t1".into(), title: "T".into(), artist: "Ana".into(), album: "Imported".into(), ..Default::default() }]).unwrap();
    let imported = lib.connection().query_row("SELECT id FROM albums WHERE title = 'Imported'", [], |r| r.get(0)).unwrap();
    assert_eq!(of_album(&lib, imported).unwrap(), None);
    run(&lib, "UPDATE tracks SET present = 0 WHERE album_id = 2;");
    assert_eq!(of_album(&lib, 2).unwrap(), None, "a record with nothing in it");
}

#[test]
fn a_track_is_followed_by_its_row_and_then_by_its_path() {
    let (lib, home) = two_records();
    let id = keep(&lib, of_track(&lib, 1).unwrap());
    assert_eq!(now(&lib, id), tracks(["/m/First/1.flac"]));
    // The file moved, and another took its path.
    run(&lib, "UPDATE tracks SET external_id = '/m/Moved.flac' WHERE id = 1;");
    track(&lib, home, 4, 2, "/m/First/1.flac", "Bea");
    assert_eq!(now(&lib, id), tracks(["/m/Moved.flac"]));
    run(&lib, "UPDATE tracks SET present = 0 WHERE id = 1;");
    assert_eq!(now(&lib, id), Found::Missing(Why::Empty));

    // Without its row, the path answers only for a track with both names.
    run(&lib, "DELETE FROM tracks WHERE id = 1;");
    assert_eq!(now(&lib, id), Found::Missing(Why::Gone), "another song took its path");
    run(&lib, "UPDATE tracks SET title = 'Song 1' WHERE id = 4;");
    assert_eq!(now(&lib, id), Found::Missing(Why::Gone), "of another artist");
    run(&lib, "UPDATE tracks SET artist = 'Ana' WHERE id = 4;");
    assert_eq!(now(&lib, id), tracks(["/m/First/1.flac"]));
}

#[test]
fn a_record_plays_in_the_order_of_its_page() {
    let (lib, home) = two_records();
    track(&lib, home, 4, 1, "/m/First/4.flac", "Ana");
    run(&lib, "UPDATE tracks SET disc_number = 2 WHERE id = 1; UPDATE tracks SET disc_number = 1 WHERE id IN (2, 4);");
    let id = keep(&lib, of_album(&lib, 1).unwrap());
    assert_eq!(now(&lib, id), tracks(["/m/First/2.flac", "/m/First/4.flac", "/m/First/1.flac"]));
    let page: Vec<String> = lib.album_tracks(1).unwrap().into_iter().map(|track| track.external_id).collect();
    assert_eq!(now(&lib, id), Found::Tracks(page));
}

#[test]
fn an_album_joined_into_another_is_followed() {
    let (lib, home) = library();
    album(&lib, 1, "Openings", "Ana");
    album(&lib, 2, "Openings", "Bea");
    track(&lib, home, 1, 1, "/m/Openings/1.flac", "Ana");
    track(&lib, home, 2, 2, "/m/Openings/2.flac", "Bea");
    let id = keep(&lib, of_album(&lib, 2).unwrap());
    assert_eq!(lib.regroup_split_albums().unwrap(), 1);
    assert_eq!((now(&lib, id), record(&lib, id)), (tracks(["/m/Openings/2.flac"]), Some(1)), "its own track, on the page of the whole");
}

#[test]
fn a_split_album_is_one_item_still() {
    let (lib, home) = library();
    album(&lib, 1, "Live", "");
    track(&lib, home, 1, 1, "/m/Ana/Live/1.flac", "Ana");
    track(&lib, home, 2, 1, "/m/Bea/Live/2.flac", "Bea");
    track(&lib, home, 3, 1, "/m/Ana/Live/3.flac", "Ana");
    let id = keep(&lib, of_album(&lib, 1).unwrap());
    assert_eq!(lib.credit_unnamed_albums().unwrap(), 2);
    assert_eq!(now(&lib, id), tracks(["/m/Ana/Live/1.flac", "/m/Bea/Live/2.flac", "/m/Ana/Live/3.flac"]), "neither part has its artist: all of it");
    assert_eq!(record(&lib, id), lib.connection().query_row("SELECT album_id FROM tracks WHERE id = 1", [], |row| row.get(0)).unwrap(), "the larger part");
}

#[test]
fn a_reused_album_id_never_plays_another_record() {
    let (lib, home) = two_records();
    let id = keep(&lib, of_album(&lib, 2).unwrap());
    run(&lib, "DELETE FROM tracks WHERE album_id = 2; DELETE FROM albums WHERE id = 2;");
    album(&lib, 2, "Second", "Ana");
    track(&lib, home, 9, 2, "/m/Another/9.flac", "Ana");
    assert_eq!((now(&lib, id), record(&lib, id)), (Found::Missing(Why::Gone), None));
}

/// The assembly keeps a record's row for one of its parts and gives the other
/// a new one, whichever has the title.
#[test]
fn a_record_split_in_two_is_the_part_with_its_title() {
    for (row_kept, other, live) in [("Live", "Rarities", "/m/A/2.flac"), ("Rarities", "Live", "/m/B/1.flac")] {
        let (lib, home) = library();
        album(&lib, 1, "Live", "Ana");
        track(&lib, home, 1, 1, "/m/B/1.flac", "Ana");
        track(&lib, home, 2, 1, "/m/A/2.flac", "Ana");
        let id = keep(&lib, of_album(&lib, 1).unwrap());
        lib.connection().execute("UPDATE tracks SET album_title = CASE id WHEN 1 THEN ?1 ELSE ?2 END", params![other, row_kept]).unwrap();
        lib.assemble_local_releases().unwrap();
        let title: String = lib.connection().query_row("SELECT title FROM albums WHERE id = 1", [], |row| row.get(0)).unwrap();
        assert_eq!(title, row_kept);
        assert_eq!(now(&lib, id), tracks([live]));
    }
}

/// Lengths prove nothing when they are not known, and then only the names do.
#[test]
fn a_length_that_is_not_known_proves_nothing() {
    let (lib, _) = two_records();
    run(&lib, "UPDATE tracks SET duration_ms = 0;");
    let (disc, song) = (keep(&lib, of_album(&lib, 1).unwrap()), keep(&lib, of_track(&lib, 3).unwrap()));
    assert_eq!((now(&lib, disc), now(&lib, song)), (tracks(["/m/First/1.flac", "/m/First/2.flac"]), tracks(["/m/Second/3.flac"])));
    run(&lib, "UPDATE albums SET title = 'Renamed' WHERE id = 1; UPDATE tracks SET title = 'Renamed' WHERE id = 3;");
    assert_eq!((now(&lib, disc), record(&lib, disc), now(&lib, song)), (Found::Missing(Why::Gone), None, Found::Missing(Why::Gone)));
}

/// Two rows with its title and artist: the one that plays, then the one with
/// more of its tracks, then the first.
#[test]
fn of_two_rows_with_its_names_the_one_that_plays_is_it() {
    let (lib, home) = library();
    run(&lib, "INSERT INTO albums(id, title, album_artist, folder) VALUES (1, 'Live', 'Ana', '/m/A'), (2, 'Live', 'Ana', '/m/B');");
    for id in 1..=4 { track(&lib, home, id, 1, &format!("/m/{id}.flac"), "Ana"); }
    let id = keep(&lib, of_album(&lib, 1).unwrap());
    let split = |second: &str| run(&lib, &format!("UPDATE tracks SET present = 1, album_id = CASE WHEN id IN ({second}) THEN 2 ELSE 1 END;"));
    split("3, 4");
    assert_eq!(record(&lib, id), Some(1));
    split("2, 3, 4");
    assert_eq!(record(&lib, id), Some(2));
    run(&lib, "UPDATE tracks SET present = 0 WHERE album_id = 2;");
    assert_eq!((record(&lib, id), now(&lib, id)), (Some(1), tracks(["/m/1.flac"])));
}

#[test]
fn a_server_synced_again_keeps_its_items() {
    let (lib, _) = library();
    let (source, away) = with_server(&lib);
    let disc = keep(&lib, of_album(&lib, away).unwrap());
    let song = keep(&lib, of_track(&lib, id_of(&lib, &on_server("tr/2"))).unwrap());
    let both = tracks([&on_server("tr/1"), &on_server("tr/2")]);
    assert_eq!((now(&lib, disc), record(&lib, disc)), (both.clone(), Some(away)));
    sync(&lib, source);
    assert_eq!(now(&lib, disc), both);
    assert_eq!(now(&lib, song), tracks([&on_server("tr/2")]));
}

/// A track of a server's record retitled here goes to a row of its own, with
/// the same id of the server's.
#[test]
fn a_server_record_edited_in_part_is_the_part_with_its_title() {
    let (lib, _) = library();
    let (source, away) = with_server(&lib);
    let id = keep(&lib, of_album(&lib, away).unwrap());
    run(&lib, &format!("INSERT INTO albums(id, title, album_artist, version_key) VALUES (90, 'Bonus', 'Ana', '{source}:al 1');"));
    lib.connection().execute("UPDATE tracks SET album_id = 90 WHERE external_id = ?1", [on_server("tr/1")]).unwrap();
    assert_eq!((now(&lib, id), record(&lib, id)), (tracks([&on_server("tr/2")]), Some(away)));
    run(&lib, &format!("UPDATE albums SET title = 'Kept apart' WHERE id = {away}; UPDATE albums SET title = 'Away' WHERE id = 90;"));
    assert_eq!((now(&lib, id), record(&lib, id)), (tracks([&on_server("tr/1")]), Some(90)));
}

#[test]
fn a_server_added_again_keeps_nothing_of_another() {
    let (lib, _) = library();
    let (_, away) = with_server(&lib);
    let mut disc = of_album(&lib, away).unwrap().unwrap();
    disc.target.reference = "al".into();
    assert_eq!(find(&lib, &disc).unwrap(), Found::Missing(Why::Gone), "a reference is whole");
    let disc = of_album(&lib, away).unwrap().unwrap();
    let elsewhere = NewItem { target: ItemRef { instance: "two:8080".into(), ..disc.target.clone() }, ..disc };
    assert_eq!(find(&lib, &elsewhere).unwrap(), Found::Missing(Why::Gone), "no such server");
    lib.add_server(&new_server("two:8080")).unwrap();
    assert_eq!(find(&lib, &elsewhere).unwrap(), Found::Missing(Why::Gone), "the same id on another server is another record");
}

#[test]
fn a_source_turned_off_and_on_dims_and_comes_back() {
    let (lib, _) = library();
    let (source, away) = with_server(&lib);
    let list = lib.mirror_server_playlist(source, &listed("Theirs", &[on_server("tr/2")])).unwrap().id;
    let items = [of_album(&lib, away), of_track(&lib, id_of(&lib, &on_server("tr/1"))), of_playlist(&lib, list)].map(|item| keep(&lib, item.unwrap()));
    let all = |lib: &Library| items.map(|id| now(lib, id));
    let there = all(&lib);
    assert!(there.iter().all(|found| matches!(found, Found::Tracks(_))), "{there:?}");
    lib.set_server_enabled(source, false).unwrap();
    assert_eq!(all(&lib), [(); 3].map(|()| Found::Missing(Why::Off)));
    assert_eq!(record(&lib, items[0]), Some(away), "its page can still say why");
    lib.set_server_enabled(source, true).unwrap();
    assert_eq!(all(&lib), [(); 3].map(|()| Found::Missing(Why::Empty)), "on, and it has not answered yet");
    lib.set_source_reachable(source, true).unwrap();
    assert_eq!(all(&lib), there);
}

#[test]
fn a_playlist_is_read_as_it_is_today() {
    let (lib, home) = two_records();
    let mine = lib.create_playlist(home, "Mine", "").unwrap();
    lib.set_playlist_entries(mine, &lib.playlist_entries_for_tracks(&[3]).unwrap()).unwrap();
    let id = keep(&lib, of_playlist(&lib, mine).unwrap());
    assert_eq!(now(&lib, id), tracks(["/m/Second/3.flac"]));
    lib.append_to_playlist(mine, &lib.playlist_entries_for_tracks(&[1]).unwrap()).unwrap();
    lib.rename_playlist(mine, "Renamed").unwrap();
    assert_eq!(now(&lib, id), tracks(["/m/Second/3.flac", "/m/First/1.flac"]));
    assert_eq!(playlist_now(&lib, &kept(&lib, id).target).unwrap(), Some(mine));

    lib.delete_playlist(mine).unwrap();
    let another = lib.create_playlist(home, "Renamed", "").unwrap();
    lib.set_playlist_entries(another, &lib.playlist_entries_for_tracks(&[1]).unwrap()).unwrap();
    assert_eq!(now(&lib, id), Found::Missing(Why::Gone));
    assert_eq!(playlist_now(&lib, &kept(&lib, id).target).unwrap(), None);
}

#[test]
fn a_playlist_gives_what_can_be_played_in_its_order() {
    let (lib, home) = two_records();
    let (source, _) = with_server(&lib);
    let (on, off) = (lib.source_id("plugin", "app.radio").unwrap(), lib.source_id("plugin", "app.off").unwrap());
    let streamed = |source, address: &str| lib.cache_playlist_tracks(source, &[PlaylistTrackMetadata { external_id: address.into(), title: "S".into(), ..Default::default() }]).unwrap().remove(0);
    let unknown = |address: &str| PlaylistEntry { track_id: None, source_id: None, external_id: address.into() };
    let mut entries = lib.playlist_entries_for_tracks(&[1, 2, id_of(&lib, &on_server("tr/1"))]).unwrap();
    entries.push(streamed(on, "remote:plugin/app.radio/t1"));
    entries.push(streamed(off, "remote:plugin/app.off/t1"));
    entries.extend([unknown("remote:plugin/app.radio/t2"), unknown("/m/not-here.flac"), unknown("remote:server/gone/tr1")]);
    entries.extend(lib.playlist_entries_for_tracks(&[1]).unwrap());
    let mine = lib.create_playlist(home, "Mine", "").unwrap();
    lib.set_playlist_entries(mine, &entries).unwrap();
    let id = keep(&lib, of_playlist(&lib, mine).unwrap());
    run(&lib, "UPDATE tracks SET present = 0 WHERE id = 2;");
    lib.set_server_enabled(source, false).unwrap();
    lib.set_plugins_enabled(&[("app.off".into(), false)]).unwrap();
    assert_eq!(now(&lib, id), tracks(["/m/First/1.flac", "remote:plugin/app.radio/t1", "remote:plugin/app.radio/t2", "/m/First/1.flac"]));
    lib.set_playlist_entries(mine, &[]).unwrap();
    assert_eq!(now(&lib, id), Found::Missing(Why::Empty));
}

#[test]
fn a_playlist_plays_the_files_outside_the_library_that_are_there() {
    let (lib, home) = two_records();
    let folder = tempfile::tempdir().unwrap();
    let path = |name: &str| folder.path().join(name).display().to_string();
    for name in ["loose.flac", "disc.iso", "known.flac"] { std::fs::write(path(name), b"").unwrap(); }
    track(&lib, home, 4, 2, &path("known.flac"), "Ana");
    let outside = |path: String| PlaylistEntry { track_id: None, source_id: Some(home), external_id: path };
    let inside = |name: &str| format!("sacd:{}#2", path(name));
    let mut entries = vec![outside(path("loose.flac")), outside(path("away.flac")), outside(inside("disc.iso")), outside(inside("away.iso"))];
    entries.extend(lib.playlist_entries_for_tracks(&[4]).unwrap());
    let mine = lib.create_playlist(home, "Mine", "").unwrap();
    lib.set_playlist_entries(mine, &entries).unwrap();
    let id = keep(&lib, of_playlist(&lib, mine).unwrap());
    assert_eq!(now(&lib, id), Found::Tracks(vec![path("loose.flac"), inside("disc.iso"), path("known.flac")]));
    run(&lib, "UPDATE tracks SET present = 0 WHERE id = 4;");
    assert_eq!(now(&lib, id), Found::Tracks(vec![path("loose.flac"), inside("disc.iso")]), "the library says its own are missing");
}

#[test]
fn a_plugins_things_and_a_smart_playlist_are_asked_for() {
    let (lib, _) = two_records();
    // A plugin's own source, and one of the kind that has it as its provider.
    for (provider, instance) in [("plugin", "app.radio"), ("app.radio", "default")] {
        let source = lib.source_id(provider, instance).unwrap();
        lib.set_source_label(source, "Radio").unwrap();
        let list = lib.sync_source_playlist(source, "playlist:9", "Theirs", "", None).unwrap();
        let item = of_playlist(&lib, list).unwrap().unwrap();
        let target = ItemRef { kind: Kind::Playlist, origin: Origin::Plugin, provider: "plugin".into(), instance: "app.radio".into(),
            reference: "playlist:9".into(), track_id: None, members: Vec::new() };
        assert_eq!((&item.target, item.source_name.as_str()), (&target, "Radio"));
        assert_eq!(find(&lib, &item).unwrap(), Found::Ask(target.clone()));
        assert_eq!(playlist_now(&lib, &target).unwrap(), Some(list));
        lib.delete_playlist(list).unwrap();
        assert_eq!(find(&lib, &item).unwrap(), Found::Ask(target), "the plugin answers for it, not the library");
    }
    let plugin = lib.source_id("plugin", "app.radio").unwrap();
    let song = lib.cache_playlist_tracks(plugin, &[PlaylistTrackMetadata { external_id: "remote:plugin/app.radio/track%3A5".into(), title: "S".into(), ..Default::default() }]).unwrap();
    let song = of_track(&lib, song[0].track_id.unwrap()).unwrap().unwrap();
    assert_eq!((song.target.origin, song.target.instance.as_str(), song.target.reference.as_str()), (Origin::Plugin, "app.radio", "track:5"));
    assert_eq!(find(&lib, &song).unwrap(), Found::Ask(song.target.clone()));

    let rules = NewItem { target: ItemRef { kind: Kind::Smart, origin: Origin::Chilpa, provider: String::new(), instance: String::new(), reference: "4".into(), track_id: None, members: Vec::new() }, ..song };
    assert_eq!(find(&lib, &rules).unwrap(), Found::Ask(rules.target.clone()));
}

#[test]
fn removing_a_server_takes_its_items_and_counts_them() {
    let (lib, _) = two_records();
    let (source, away) = with_server(&lib);
    let plugin = lib.source_id("plugin", "app.radio").unwrap();
    let streamed = lib.sync_source_playlist(plugin, "playlist:9", "Streamed", "", None).unwrap();
    let song = of_track(&lib, id_of(&lib, &on_server("tr/1"))).unwrap().unwrap();
    let [disc, mine, streamed] = [of_album(&lib, away), of_album(&lib, 1), of_playlist(&lib, streamed)].map(|item| item.unwrap().unwrap());
    let mixed = store::create(&lib, "Mixed", &[disc, mine.clone(), streamed.clone()], NOW).unwrap();
    let theirs = store::create(&lib, "Theirs", &[song], NOW).unwrap();
    let left = |id| store::items(&lib, id).unwrap().into_iter().map(|item| (item.position, item.item)).collect::<Vec<_>>();

    // A plugin taken out may come back: what was chosen of it stays.
    assert_eq!(lib.removal(plugin).unwrap().collection_items, 0);
    lib.remove_plugin_source(plugin).unwrap();
    assert_eq!(left(mixed).len(), 3);

    assert_eq!(lib.removal(source).unwrap().collection_items, 2);
    lib.remove_source(source).unwrap();
    assert_eq!(left(mixed), [(0, mine), (1, streamed)]);
    assert_eq!(left(theirs), [], "the collection stays, empty");
    assert!(store::get(&lib, theirs).unwrap().is_some());
}
