use crate::{Chilpa, Reader, TrackEntry};
use chilpa_library::Library;
use serde_json::Value;

/// A record of two tracks by `artist`, each naming `composer`, filed under `genre`.
fn record(lib: &Library, artist: &str, genre: &str, composer: &str, roles: &str) -> i64 {
    let source = lib.source_id("local", "default").unwrap();
    let album = lib.source_edition(source, "record", "Record", artist, Some(2001)).unwrap();
    for number in 1..=2 {
        lib.connection().execute(
            "INSERT INTO tracks(source_id, external_id, title, artist, album_id, track_number, added_at, work)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 'Tannhauser, WWV 70')",
            rusqlite::params![source, format!("/m/{number}.flac"), format!("Part {number}"), artist, album, number]).unwrap();
        let id = lib.connection().last_insert_rowid();
        lib.set_track_genres(id, &[genre.to_string()]).unwrap();
        lib.set_track_composers(id, &[composer.to_string()]).unwrap();
        for (ordering, line) in roles.lines().enumerate() {
            let Some((role, name)) = line.split_once('\t') else { continue };
            lib.connection().execute(
                "INSERT INTO track_credits(track_id, entity_key, name, role, ordering, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'tag')",
                rusqlite::params![id, name.trim().to_lowercase(), name.trim(), role, ordering as i64]).unwrap();
        }
    }
    lib.rebuild_composers().unwrap();
    album
}

fn read(path: &std::path::Path, album: i64) -> (Value, Vec<(String, String)>) {
    let page = Reader::open(path).unwrap().album_page(album, true).unwrap();
    let headers = page.entries.iter().filter_map(|entry| match entry {
        TrackEntry::Header(head) if head.work => Some((head.label.clone(), head.composer.clone())),
        _ => None,
    }).collect();
    (serde_json::from_str(&page.artist_information).unwrap(), headers)
}

fn fixture(artist: &str, genre: &str, composer: &str, roles: &str) -> (tempfile::TempDir, std::path::PathBuf, i64) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let lib = Library::open(&path).unwrap();
    let album = record(&lib, artist, genre, composer, roles);
    (dir, path, album)
}

#[test]
fn a_classical_record_names_its_roles_in_order_and_its_composer_last_and_on_its_works() {
    let (_dir, path, album) = fixture("Sir Georg Solti", "Classical", "Wagner, Richard", "orchestra\tWiener Philharmoniker\nconductor\tSir Georg Solti");
    let (header, works) = read(&path, album);
    assert_eq!(header["artist_html"], "<a href=\"0\">Sir Georg Solti</a> (Conductor) \u{b7} <a href=\"1\">Wiener Philharmoniker</a> (Orchestra) \u{b7} <a href=\"2\">Richard Wagner</a> (Composer)");
    assert_eq!(header["artist_links"][0]["target"], "conductors");
    assert_eq!(header["artist_links"][1]["target"], "ensembles");
    assert_eq!(header["artist_links"][2]["target"], "composers");
    assert_eq!(works, [("Tannhauser, WWV 70".to_string(), "Richard Wagner".to_string())]);
    let mut api = Chilpa::new();
    api.library = Some(Library::open(&path).unwrap());
    assert_eq!(serde_json::from_str::<Value>(&api.album_artist_information(album)).unwrap(), header, "the header and the page say the same");
}

#[test]
fn a_record_that_is_not_classical_never_names_a_composer() {
    let (_dir, path, album) = fixture("The Band", "Rock", "Lennon", "conductor\tSomeone");
    let (header, works) = read(&path, album);
    assert_eq!(header["artist_html"], "<a href=\"0\">The Band</a> \u{b7} <a href=\"1\">Someone</a> (Conductor)", "a role shows wherever the data carries one");
    assert!(!header["artist_html"].as_str().unwrap().contains("Composer"));
    assert_eq!(works, [("Tannhauser, WWV 70".to_string(), String::new())], "a work of such a record names no composer");
}

#[test]
fn a_record_without_role_data_reads_as_it_did() {
    let (_dir, path, album) = fixture("The Band", "Rock", "Lennon", "");
    let (header, _) = read(&path, album);
    assert_eq!(header["artist_html"], "<a href=\"0\">The Band</a>");
    assert!(header["artist_links"][0]["role"].is_null());
}

#[test]
fn a_source_credit_with_roles_shows_them_and_its_composer_only_when_classical() {
    let credits = |genre: &str, composer: &str| {
        let mut api = Chilpa::new();
        let album = api.catalog.adopt("fixture.source", None, &crate::source_search::RemoteFound {
            source: "fixture.source".into(), name: "Source".into(), id: "album:7".into(), title: "Record".into(),
            detail: "Sir Georg Solti".into(), art: String::new(), duration_ms: 0, collection: true, entity: "album".into(),
            item: Some(serde_json::json!({"kind":"album","ref":"album:7","title":"Record","artist":"Sir Georg Solti","genre":genre,
                "credits":[{"name":"Sir Georg Solti","roles":["main-artist","conductor"]},{"name":"Wiener Philharmoniker","role":"orchestra"},{"name":composer,"role":"composer"}]})),
            no_audio: false,
        });
        let page = api.cached_album_page(album).unwrap();
        serde_json::from_str::<Value>(&page.artist_information).unwrap()["artist_html"].as_str().unwrap().to_string()
    };
    assert_eq!(credits("Classical", "Wagner, Richard"), "<a href=\"0\">Sir Georg Solti</a> (Conductor) \u{b7} <a href=\"1\">Wiener Philharmoniker</a> (Orchestra) \u{b7} <a href=\"2\">Richard Wagner</a> (Composer)");
    assert_eq!(credits("Pop", "John Lennon"), "<a href=\"0\">Sir Georg Solti</a> (Conductor) \u{b7} <a href=\"1\">Wiener Philharmoniker</a> (Orchestra)");
}
