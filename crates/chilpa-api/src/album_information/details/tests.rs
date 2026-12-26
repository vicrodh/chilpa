use super::*;
use chilpa_library::Library;

/// A classical record of two tracks, its roles in its tags, on a label.
fn library() -> (Library, i64) {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let album = lib.source_edition(source, "record", "Songs", "Ann Reed", Some(2001)).unwrap();
    for number in 1..=2 {
        lib.connection().execute("INSERT INTO tracks(source_id, external_id, title, artist, album_id, track_number, label, added_at)
            VALUES (?1, ?2, 'Song', 'Ann Reed', ?3, ?4, 'Own Label', 0)", rusqlite::params![source, format!("/m/{number}.flac"), album, number]).unwrap();
        let id = lib.connection().last_insert_rowid();
        lib.set_track_genres(id, &["Classical".into()]).unwrap();
        for (ordering, (role, name)) in [("conductor", "Ann Reed"), ("orchestra", "The Hall Players"), ("soloist", "Ann Reed")].into_iter().enumerate() {
            lib.connection().execute("INSERT INTO track_credits(track_id, entity_key, name, role, ordering, source) VALUES (?1, ?2, ?3, ?4, ?5, 'tag')",
                rusqlite::params![id, name.to_lowercase(), name, role, ordering as i64]).unwrap();
        }
    }
    (lib, album)
}

fn people(found: &Value) -> Vec<(&str, &str, &str)> {
    found["people"].as_array().unwrap().iter().map(|who| (who["name"].as_str().unwrap(), who["roles"].as_str().unwrap(), who["target"].as_str().unwrap())).collect()
}

#[test]
fn a_library_record_names_each_person_once_with_all_their_roles_and_its_label() {
    let (lib, album) = library();
    lib.set_artist_artwork("the hall players", Some("/p/hall.png")).unwrap();
    let reader = Reader::of(lib);
    let found = reader.album_details(album).unwrap();
    assert_eq!(people(&found), [("Ann Reed", "Conductor, Soloist", "conductors"), ("The Hall Players", "Orchestra", "ensembles")]);
    let header: Value = serde_json::from_str(&reader.album_page(album, true).unwrap().artist_information).unwrap();
    let named: Vec<_> = header["artist_links"].as_array().unwrap().iter().map(|who| (&who["name"], &who["target"], &who["key"])).collect();
    let shown: Vec<_> = found["people"].as_array().unwrap().iter().map(|who| (&who["name"], &who["target"], &who["key"])).collect();
    assert_eq!(shown, named, "the header's people, in its order and on its pages");
    assert_eq!(found["people"][1]["portrait"], "/p/hall.png", "the picture the listener chose");
    assert_eq!(found["label"], json!({"name": "Own Label", "target": "labels", "key": r#"{"kind":"label","name":"Own Label"}"#}));
    assert_eq!(found["sites"].as_array().unwrap().len(), 3);
    assert!(reader.album_details(album + 1).is_none() && reader.album_details(0).is_none() && reader.album_details(-1).is_none());
}

#[test]
fn a_record_of_several_artists_names_those_of_its_tracks() {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let album = lib.source_edition(source, "record", "Sampler", "Various Artists", None).unwrap();
    lib.state_credit("Bea, Cy", &["Bea".into(), "Cy".into()]).unwrap();
    for (number, artist) in ["Ann", "Bea", "Ann", "Bea, Cy"].into_iter().enumerate() {
        lib.connection().execute("INSERT INTO tracks(source_id, external_id, title, artist, album_id, track_number, added_at) VALUES (?1, ?2, 'Song', ?3, ?4, ?5, 0)",
            rusqlite::params![source, format!("/s/{number}.flac"), artist, album, number as i64]).unwrap();
    }
    let found = Reader::of(lib).album_details(album).unwrap();
    assert_eq!(people(&found), [("Ann", "", "artist"), ("Bea", "", "artist"), ("Cy", "", "artist")], "a joined credit is not one more person");
    assert_eq!(found["label"], Value::Null);
}

fn card(api: &Chilpa, item: Value) -> i64 {
    let text = |field: &str| item[field].as_str().unwrap_or_default().to_string();
    api.catalog.adopt("fixture.source", None, &crate::source_search::RemoteFound {
        source: "fixture.source".into(), name: "Source".into(), id: text("ref"), title: text("title"), detail: text("artist"), art: String::new(),
        duration_ms: 0, collection: true, entity: text("kind"), item: Some(item), no_audio: false,
    })
}

#[test]
fn a_sources_record_shows_what_its_card_has_and_a_playlist_is_no_record() {
    let mut api = Chilpa::new();
    let full = card(&api, json!({"kind": "album", "ref": "album:7", "title": "Record", "artist": "Ann", "artist_ref": "artist:1", "label": "Own Label", "label_ref": "label:4",
        "credits": [{"name": "Ann", "roles": ["main-artist", "conductor", "soloist"]}, {"name": "The Players", "role": "orchestra"}]}));
    let found = api.source_album_details(full).unwrap();
    assert_eq!(people(&found), [("Ann", "Conductor, Soloist", "source"), ("The Players", "Orchestra", "source")]);
    assert_eq!(found["people"][0]["key"], "fixture.source native:artist:1");
    assert_eq!(found["label"], json!({"name": "Own Label", "target": "source", "key": "fixture.source native:label:4"}));
    let bare = card(&api, json!({"kind": "album", "ref": "album:8", "title": "Bare", "label": "Own Label", "label_ref": "label::"}));
    let mut found = api.source_album_details(bare).unwrap();
    assert_eq!(people(&found), []);
    Reader::of(Library::in_memory().unwrap()).finish_album_details(&mut found);
    assert_eq!(found["label"], json!({"name": "Own Label", "target": "", "key": ""}), "no page of the source's, and Chilpa's does not have this record");
    let playlist = card(&api, json!({"kind": "playlist", "ref": "playlist:1", "title": "Mix"}));
    assert!(api.source_album_details(playlist).is_none());
    assert!(api.source_album_details(-99).is_none());
}

#[test]
fn a_release_page_needs_an_identifier_its_files_or_its_source_name() {
    let (lib, album) = library();
    let api = Chilpa::new();
    let id = "6c5f3a1e-0b1c-4d2e-8f3a-9b0c1d2e3f40";
    let named = card(&api, json!({"kind": "album", "ref": "album:7", "title": "Record", "musicbrainz_release_id": id}));
    let unnamed = card(&api, json!({"kind": "album", "ref": "album:8", "title": "Record"}));
    let mut reader = Reader::of(lib);
    reader.catalog = Some(api.catalog.clone());
    assert_eq!(reader.album_release_page(named), Some(format!("https://musicbrainz.org/release/{id}")));
    assert_eq!((reader.album_release_page(unnamed), reader.album_release_page(album)), (None, None));
}
