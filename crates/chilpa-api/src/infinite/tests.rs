use super::*;

/// Two tracks on disk.
fn library() -> Library {
    let lib = Library::in_memory().unwrap();
    let local = lib.source_id("local", "default").unwrap();
    for (id, path, title, artist) in [(2, "/m/kataomoi.flac", "Kataomoi", "Aimer"), (3, "/m/lemon.flac", "Lemon", "Kenshi Yonezu")] {
        lib.connection().execute("INSERT INTO tracks(id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, ?5, 1000, 1)",
            rusqlite::params![id, local, path, title, artist]).unwrap();
    }
    lib
}

/// The blacklist blocks `artist` in the library's tables, as a refresh of
/// the list leaves them.
fn blocking(lib: &Library, artist: &str) {
    use chilpa_library::store::blacklist::{name_key, BlacklistEntry, BlacklistKind};
    let entry = BlacklistEntry {
        kind: BlacklistKind::Artist,
        key: name_key(artist),
        name: artist.into(),
        artist: String::new(),
        artwork: String::new(),
        origin: String::new(),
        added_at: 1,
    };
    assert!(lib.blacklist_add(&entry).unwrap());
    lib.refresh_blacklist(&[]).unwrap();
}

/// A facade on that library, its list blocking `artist` in the window's
/// copy as in the library's tables.
fn facade_blocking(lib: Library, artist: &str) -> crate::Chilpa {
    blocking(&lib, artist);
    let mut api = crate::Chilpa::new();
    api.library = Some(lib);
    api.catalog.set_blacklist(std::sync::Arc::new(crate::blacklist::Blacklist::of(&[artist], &[], &[])));
    api
}

#[test]
fn infinite_play_and_a_mix_never_queue_what_the_blacklist_hides() {
    for mix in [false, true] {
        let mut api = facade_blocking(library(), "Kenshi Yonezu");
        api.queue = vec!["/m/brave.flac".into()];
        api.infinite.on = !mix;
        // What the thread found before the list changed.
        let found = vec!["/m/lemon.flac".to_string(), "/m/kataomoi.flac".to_string()];
        api.take_infinite("/m/brave.flac".into(), mix, found);
        assert_eq!(api.queue, ["/m/brave.flac", "/m/kataomoi.flac"], "mix: {mix}");
    }
}
