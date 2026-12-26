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

/// One that comes in, its own entry first and then those of its other copies.
fn coming(copies: &[&str]) -> Coming {
    Coming { entry: copies[0].into(), copies: copies.iter().map(|copy| (*copy).into()).collect() }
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
        let found = vec![coming(&["/m/lemon.flac"]), coming(&["/m/kataomoi.flac"])];
        api.take_infinite("/m/brave.flac".into(), mix, found);
        assert_eq!(api.queue, ["/m/brave.flac", "/m/kataomoi.flac"], "mix: {mix}");
    }
}

/// Finding 2: the listener queued another copy while the thread was looking.
#[test]
fn what_was_queued_in_another_copy_meanwhile_does_not_come_in() {
    let mut api = crate::Chilpa::new();
    api.library = Some(library());
    api.infinite.on = true;
    api.queue = vec!["/m/brave.flac".into(), "/m/lemon.mp3".into()];
    api.take_infinite("/m/brave.flac".into(), false, vec![coming(&["/m/lemon.flac", "/m/lemon.mp3"]), coming(&["/m/kataomoi.flac"])]);
    assert_eq!(api.queue, ["/m/brave.flac", "/m/lemon.mp3", "/m/kataomoi.flac"]);
}
