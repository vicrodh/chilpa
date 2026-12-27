//! What is kept of what was chosen, with a stand-in for what the plugins showed.

use super::*;
use crate::document::Now;
use crate::tests::{library, Memory};

fn named(title: &str) -> Now { Now { title: title.into(), artist: "Ana".into(), year: Some(1999), tracks: Some(8), cover: Some("/a.jpg".into()), ..Now::default() } }

/// A record, a playlist, a track and something with a name of this run only.
fn memory() -> Memory {
    Memory {
        known: ["album:1", "playlist:1", "track:1", "handle:menu:7", "-4"].map(|reference| (reference.to_string(), named(reference))).into(),
        shown: [(-1, (Kind::Album, "album:1")), (-2, (Kind::Playlist, "playlist:1")), (-3, (Kind::Track, "track:1")), (-4, (Kind::Album, "handle:menu:7")), (-5, (Kind::Track, "-4"))].into(),
        ..Memory::default()
    }
}

fn no_address() -> String { words::store_error(&StoreError::NoLastingReference) }

#[test]
fn a_plugin_album_is_kept_by_its_reference_not_its_id() {
    let kept = chosen(&library(), &memory(), "album", &[-1]).unwrap();
    assert_eq!(kept, [NewItem { target: of_a_plugin(Kind::Album, "radio".into(), "album:1".into()), title: "album:1".into(), artist: "Ana".into(),
        cover: "/a.jpg".into(), year: Some(1999), tracks: Some(8), source_name: "The radio".into() }]);
    assert_eq!(chosen(&library(), &memory(), "tracks", &[-3]).unwrap()[0].target, of_a_plugin(Kind::Track, "radio".into(), "track:1".into()));
}

#[test]
fn a_plugin_playlist_from_the_album_menu_is_a_playlist() {
    let kept = chosen(&library(), &memory(), "album", &[-2]).unwrap();
    assert_eq!(kept[0].target, of_a_plugin(Kind::Playlist, "radio".into(), "playlist:1".into()));
}

#[test]
fn a_name_of_this_run_is_never_kept() {
    for (kind, id) in [("album", -4), ("tracks", -5), ("album", -99)] {
        assert_eq!(chosen(&library(), &memory(), kind, &[id]), Err(no_address()), "{id}");
    }
}

/// The lists made for the week have ids below zero too, and no row.
#[test]
fn a_list_of_the_week_is_refused_and_never_taken_for_a_card() {
    for id in [-1, -2, -3] {
        assert_eq!(chosen(&library(), &memory(), "smart", &[id]), Err(no_address()), "{id}");
    }
}

#[test]
fn a_plugin_record_with_a_library_id_is_kept_by_its_card_or_refused() {
    let lib = library();
    let entry = chilpa_models::RemoteEntry::new(chilpa_models::SourceId::new(PLUGIN, "radio"), "track:1").to_entry();
    let source = lib.source_id(PLUGIN, "radio").unwrap();
    lib.connection().execute("INSERT INTO albums(id, title, album_artist, version_key) VALUES (9, 'Mine', 'Ana', ?1 || ':mine' || char(31) || 'ana')", [source]).unwrap();
    lib.connection().execute("INSERT INTO tracks(source_id, external_id, title, album_id, duration_ms, added_at) VALUES (?1, ?2, 'Song', 9, 1000, 1)", rusqlite::params![source, entry]).unwrap();
    assert_eq!(chosen(&lib, &memory(), "album", &[9]), Err(no_address()), "its source has not shown it");
    let memory = Memory { cards: [("track:1".to_string(), -1)].into(), ..memory() };
    assert_eq!(chosen(&lib, &memory, "album", &[9]).unwrap()[0].target, of_a_plugin(Kind::Album, "radio".into(), "album:1".into()));
}

#[test]
fn of_several_those_that_can_be_kept_are() {
    let lib = library();
    let kept = chosen(&lib, &memory(), "tracks", &[2, 99, -3, -5, 1]).unwrap();
    assert_eq!(kept.iter().map(|item| item.title.as_str()).collect::<Vec<_>>(), ["Two", "track:1", "One"]);
    assert_eq!(chosen(&lib, &memory(), "tracks", &[]), Ok(Vec::new()));
    assert_eq!(chosen(&lib, &memory(), "station", &[1]), Err(words::not_understood()));
}
