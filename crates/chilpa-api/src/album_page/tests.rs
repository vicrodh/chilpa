use super::*;
use chilpa_library::Library;

fn seed(lib: &Library) -> (i64, i64) {
    let local = lib.source_id("local", "default").unwrap();
    let server = lib.source_id("server", "home").unwrap();
    // The local edition leads; the server's is the one to switch to.
    let first = lib.source_edition(server, "box", "Box", "Artist", Some(2000)).unwrap();
    let second = lib.source_edition(local, "box", "Box [Remastered]", "Artist", Some(2000)).unwrap();
    for (album, source, bits, rate) in [(first, server, 16, 44100), (second, local, 24, 96000)] {
        for (number, disc) in [(1, 1), (2, 1), (1, 2)] {
            lib.connection().execute("INSERT INTO tracks(source_id, external_id, title, artist, album_id,
                duration_ms, added_at, bit_depth, sample_rate_hz, codec, track_number, disc_number)
                VALUES (?1, ?2, 'Track', 'Artist', ?3, 1000, 1, ?4, ?5, 'flac', ?6, ?7)",
                rusqlite::params![source, format!("/music/{album}/CD{disc}/{number}.flac"), album, bits, rate, number, disc]).unwrap();
        }
    }
    (first, second)
}

#[test]
fn page_matches_the_existing_header_versions_and_disc_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let lib = Library::open(&path).unwrap();
    let (first, second) = seed(&lib);
    let mut api = Chilpa::new();
    api.library = Some(lib);
    let expected = api.album_detail(second).unwrap();
    let heading = api.album_heading(&expected, &crate::format::span(expected.duration_ms));
    let entries = api.album_track_entries(second);
    let versions = api.album_versions(second);
    let artist_information = api.album_artist_information(second);
    let reader = Reader::open(&path).unwrap();
    let page = reader.album_page(first, false).unwrap();
    assert_eq!(page.detail, expected);
    assert_eq!(page.heading, heading);
    assert!(page.heading.info.is_empty(), "a library record has no state to say: the header names nothing else");
    assert_eq!(page.heading.quality, page.detail.quality.long(), "the quality stands apart for its icon");
    assert_eq!(page.heading.label, page.detail.label, "the label stands apart for its chip");
    assert_eq!(page.entries, entries);
    assert_eq!(page.artist_information, artist_information);
    let preview = reader.album_page_with_credits(first, false, false).unwrap();
    assert_eq!(preview.detail, page.detail);
    assert_eq!(preview.entries, page.entries);
    assert_eq!(preview.versions, page.versions);
    assert!(preview.artist_information.is_empty() && preview.genre_links.is_empty());

    assert_eq!(serde_json::to_value(page.versions).unwrap(), serde_json::to_value(versions).unwrap());
    assert_eq!(page.entries.iter().filter(|entry| matches!(entry, TrackEntry::Header(_))).count(), 2);
    assert_eq!(reader.album_page(first, true).unwrap().detail.album.id, first, "a filtered grid keeps the clicked edition");
}

#[test]
fn a_read_only_page_invalidates_version_preferences_and_track_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let lib = Library::open(&path).unwrap();
    let (first, second) = seed(&lib);
    let reader = Reader::open(&path).unwrap();
    assert_eq!(reader.album_page(first, false).unwrap().detail.album.id, second);
    let cached = reader.lib.version_catalog().unwrap();
    assert!(std::sync::Arc::ptr_eq(&cached, &reader.lib.version_catalog().unwrap()), "read-only page snapshots keep the version catalog warm");
    let in_snapshot = reader.lib.read_snapshot(|| reader.lib.version_catalog().unwrap()).unwrap();
    assert!(std::sync::Arc::ptr_eq(&cached, &in_snapshot), "a committed read-only snapshot reuses the same version catalog");
    assert!(reader.select_album_version(first, first));
    lib.connection().execute("UPDATE tracks SET duration_ms = 2000, title = 'Edited' WHERE album_id = ?1", [first]).unwrap();
    let page = reader.album_page(second, false).unwrap();
    assert_eq!(page.detail.album.id, first);
    assert_eq!(page.detail.duration_ms, 6000);
    assert!(page.entries.iter().filter_map(|entry| match entry { TrackEntry::Track(row) => Some(row), _ => None }).all(|row| row.title == "Edited"));
    assert!(!std::sync::Arc::ptr_eq(&cached, &reader.lib.version_catalog().unwrap()));
    lib.set_group_album_versions(false).unwrap();
    assert_eq!(reader.album_page(second, false).unwrap().detail.album.id, second);
    assert!(reader.album_page(i64::MAX, false).is_none());
}

#[test]
fn a_writer_cannot_mix_the_selection_header_and_rows_in_one_page() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let lib = Library::open(&path).unwrap();
    let (first, second) = seed(&lib);
    let reader = Reader::open(&path).unwrap();
    reader.lib.read_snapshot(|| {
        assert_eq!(reader.lib.selected_album(first), second);
        lib.select_album_version(first, first).unwrap();
        lib.connection().execute("UPDATE tracks SET duration_ms = 9000 WHERE album_id = ?1", [second]).unwrap();
        assert_eq!(reader.lib.selected_album(first), second, "preference reads stay on the page's committed snapshot");
        let rows = reader.lib.browse_tracks(&crate::Filter { album: Some(second), ..Default::default() }, crate::TrackOrder::Disc, 100).unwrap();
        assert_eq!(rows.iter().map(|row| row.duration_ms).sum::<u64>(), 3000);
    }).unwrap();
    let page = reader.album_page(first, false).unwrap();
    assert_eq!(page.detail.album.id, first);
    assert_eq!(reader.album_page(second, true).unwrap().detail.duration_ms, 27000);
}

#[test]
fn page_artist_links_preserve_compilation_credit_parts_and_metadata_updates() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    let library = Library::open(&path).unwrap();
    let (album, _) = seed(&library);
    library.connection().execute("UPDATE albums SET album_artist = 'Various Artists' WHERE id = ?1", [album]).unwrap();
    library.connection().execute("UPDATE tracks SET artist = 'Player & <Band>, Guest' WHERE album_id = ?1", [album]).unwrap();
    library.state_credit("Player & <Band>, Guest", &["Player & <Band>".into(), "Guest".into()]).unwrap();
    let reader = Reader::open(&path).unwrap();
    let mut api = Chilpa::new();
    api.library = Some(library);
    let page = reader.album_page(album, true).unwrap();
    assert_eq!(page.artist_information, api.album_artist_information(album));
    let document: serde_json::Value = serde_json::from_str(&page.artist_information).unwrap();
    assert_eq!(document["artist_links"].as_array().unwrap().len(), 3, "I preserve the combined tag fallback alongside its stated people");
    assert!(document["artist_html"].as_str().unwrap().contains("&amp; &lt;Band&gt;"));
    api.library.as_ref().unwrap().connection().execute("UPDATE tracks SET artist = 'Replacement' WHERE album_id = ?1", [album]).unwrap();
    assert_eq!(reader.album_page(album, true).unwrap().artist_information, api.album_artist_information(album));
}

#[test]
fn a_record_s_rows_are_found_by_what_is_typed_with_the_headers_they_stand_under() {
    let row = |id: i64, title: &str, work: &str| TrackRow {
        id, path: String::new(), title: title.into(), artist: "Haydn Trio Eisenstadt".into(), album: "Songs".into(), album_id: 1,
        disc: 1, number: id as u16, position: String::new(), duration_ms: 1000, plays: 0, bit_depth: None, quality: crate::quality::Quality::default(), artwork_path: String::new(),
        available: true, composer: "Joseph Haydn".into(), disc_subtitle: String::new(), work: work.into(), section: String::new(), root_work_id: 0, composer_target: String::new(), groups: None, ai_generated: None, explicit: None, credits: None,
    };
    let header = |label: &str, work: bool| TrackEntry::Header(crate::GroupHeader { label: label.into(), work, ..Default::default() });
    let entries = vec![header("Disc 1", false), header("Scottish Songs", true), TrackEntry::Track(row(1, "Lizae Baillie", "Scottish Songs")),
        TrackEntry::Track(row(2, "The Birks of Abergeldie", "Scottish Songs")), header("Welsh Songs", true),
        TrackEntry::Track(row(3, "Ar Hyd y Nos", "Welsh Songs")), header("Disc 2", false), TrackEntry::Track(row(4, "Jenny's Bawbee", ""))];
    let titles = |typed: &str| entries_matching(entries.clone(), typed).iter().map(|entry| match entry {
        TrackEntry::Header(head) => format!("[{}]", head.label), TrackEntry::Track(row) => row.title.clone(),
    }).collect::<Vec<_>>();
    assert_eq!(titles("birks"), ["[Disc 1]", "[Scottish Songs]", "The Birks of Abergeldie"]);
    assert_eq!(titles("welsh"), ["[Disc 1]", "[Welsh Songs]", "Ar Hyd y Nos"], "a work's name finds its rows");
    assert_eq!(titles("JENNY'S disc"), ["[Disc 2]", "Jenny's Bawbee"], "every word, in any case");
    assert_eq!(titles("ábergeldie"), ["[Disc 1]", "[Scottish Songs]", "The Birks of Abergeldie"], "accents fold");
    assert!(titles("mozart").is_empty());
    assert_eq!(titles("  ").len(), entries.len(), "nothing typed is every row");

    let section_header = |label: &str| TrackEntry::Header(crate::GroupHeader { label: label.into(), work: true, depth: 1, ..Default::default() });
    let mut r1 = row(10, "Duettino", "Figaro"); r1.section = "Act I".into();
    let mut r2 = row(11, "Porgi, amor", "Figaro"); r2.section = "Act II".into();
    let nested = vec![header("Disc 1", false), header("Figaro", true), section_header("Act I"), TrackEntry::Track(r1), section_header("Act II"), TrackEntry::Track(r2)];
    let matched: Vec<_> = entries_matching(nested, "porgi").iter().map(|e| match e {
        TrackEntry::Header(h) => format!("[{}:{}]", h.depth, h.label),
        TrackEntry::Track(t) => t.title.clone(),
    }).collect();
    assert_eq!(matched, ["[0:Disc 1]", "[0:Figaro]", "[1:Act II]", "Porgi, amor"]);

    let rule = || TrackEntry::Header(crate::GroupHeader { rule: true, ..Default::default() });
    let closed = vec![header("Disc 1", false), header("Suite", true), TrackEntry::Track(row(20, "Air", "Suite")), rule(), TrackEntry::Track(row(21, "Song of air", "")),
        header("Mass", true), TrackEntry::Track(row(22, "Kyrie", "Mass"))];
    let found = |typed: &str| entries_matching(closed.clone(), typed).iter().map(|e| match e {
        TrackEntry::Header(h) if h.rule => "-".to_string(), TrackEntry::Header(h) => h.label.clone(), TrackEntry::Track(t) => t.title.clone(),
    }).collect::<Vec<_>>();
    assert_eq!(found("air"), ["Disc 1", "Suite", "Air", "-", "Song of air"]);
    assert_eq!(found("song"), ["Disc 1", "Song of air"], "no line under nothing, and still under its disc");
    assert_eq!(found("suite"), ["Disc 1", "Suite", "Air"], "a song after a work is not of it");
    assert_eq!(found("haydn eisenstadt").len(), closed.len());
}

#[test]
fn a_classical_work_credited_to_two_composers_names_both_and_links_the_first() {
    let row = |id: i64, title: &str| TrackRow {
        id, path: String::new(), title: title.into(), artist: "Choir".into(), album: "Requiem".into(), album_id: 1,
        disc: 1, number: id as u16, position: String::new(), duration_ms: 1000, plays: 0, bit_depth: None, quality: crate::quality::Quality::default(), artwork_path: String::new(),
        available: true, composer: "W.A. Mozart, Franz Xaver Süssmayr".into(), disc_subtitle: String::new(), work: "Requiem in D minor, K. 626".into(), section: String::new(), root_work_id: 0, composer_target: String::new(), groups: None, ai_generated: None, explicit: None, credits: None,
    };
    let works: Vec<_> = entries(vec![row(1, "Introitus"), row(2, "Kyrie")], Vec::new(), true, |_| false).into_iter().filter_map(|entry| match entry {
        TrackEntry::Header(head) if head.work => Some((head.label, head.composer, head.composer_target)),
        _ => None,
    }).collect();
    assert_eq!(works, [(
        "Requiem in D minor, K. 626".to_string(),
        "Wolfgang Amadeus Mozart, Franz Xaver Süssmayr".to_string(),
        "composer:Wolfgang Amadeus Mozart".to_string(),
    )], "each name under the table's spelling; one link, to the first");
}
