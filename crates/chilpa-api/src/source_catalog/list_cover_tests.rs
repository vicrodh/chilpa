//! The covers a mixed playlist lacks come from the catalog and stay in the library.
use super::{store::{Card, Track}, *};
use crate::{source_opener, Chilpa};
use chilpa_library::{Library, PlaylistTrackMetadata};

fn step(api: &mut Chilpa) -> bool {
    api.playlist_covers.next = None;
    api.server_playlist_covers_changed()
}

#[test]
fn a_playlist_of_source_tracks_gets_four_covers_and_keeps_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut api = Chilpa::new();
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id(source_opener::PROVIDER, "fixture").unwrap();
    let entry = |at: i64| source_opener::entry_of("fixture", &format!("track:{at}"));
    let tracks: Vec<_> = (1..=6).map(|at| PlaylistTrackMetadata {
        external_id: entry(at), title: format!("Song {at}"), artist: "Band".into(), album: format!("Record {at}"), duration_ms: 1_000, ..Default::default()
    }).collect();
    let entries = lib.cache_playlist_tracks(source, &tracks).unwrap();
    let list = lib.create_playlist(lib.source_id("local", "default").unwrap(), "Mixed", "").unwrap();
    lib.set_playlist_entries(list, &entries).unwrap();
    api.library = Some(lib);
    {
        let mut inner = api.catalog.lock();
        inner.loaded = true;
        for at in 1..=6 {
            // The second has no picture at all.
            let art = if at == 2 { String::new() } else {
                let path = dir.path().join(format!("{at}.jpg"));
                std::fs::write(&path, b"fixture").unwrap();
                path.display().to_string()
            };
            inner.store.cards.insert(-at, Card { id: -at, plugin: "fixture".into(), identity: format!("album:{at}"), art, ..Default::default() });
            inner.store.tracks.insert(-at, Track { id: -at, plugin: "fixture".into(), path: entry(at), album_id: -at, ..Default::default() });
        }
    }
    let shown = |api: &mut Chilpa| api.cached_playlists().into_iter().find(|row| row.id == list).unwrap().covers;
    assert!(shown(&mut api).is_empty());
    assert!((0..10).any(|_| step(&mut api)), "whoever shows it is told");
    let expected: Vec<_> = [1, 3, 4, 5].map(|at| dir.path().join(format!("{at}.jpg")).display().to_string()).into();
    assert_eq!(shown(&mut api), expected);
    assert_eq!(api.playlist_display_covers(list), expected);
    assert!((0..10).all(|_| !step(&mut api)), "and once");
    api.catalog = Catalog::new();
    assert_eq!(shown(&mut api), expected, "kept with the library, not with what the source last said");
}
