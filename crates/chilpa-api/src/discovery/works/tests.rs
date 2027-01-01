use super::*;

fn reader() -> Reader {
    let lib = chilpa_library::Library::in_memory().unwrap();
    lib.connection().execute_batch("INSERT INTO sources(id,provider,instance) VALUES (1,'local','default');
        INSERT INTO albums(id,title,album_artist,year,artwork_path) VALUES (1,'Local interpretation','Player',1987,'/covers/local.jpg');
        INSERT INTO tracks(id,source_id,external_id,title,artist,album_id,work,added_at,duration_ms) VALUES
            (1,1,'/part','Part I','Player',1,'Suite',1,500);").unwrap();
    lib.set_track_composers(1, &["Writer".into()]).unwrap();
    lib.rebuild_composers().unwrap();
    Reader::of(lib)
}

fn source(id: i64, number: i64) -> SourceItem {
    SourceItem { track:id, album:-10, plugin:"guest".into(), work:"Suite".into(), composers:vec!["Writer".into()],
        album_title:"Source interpretation".into(), title:format!("Part {number}"), artists:vec!["Quartet".into()],
        number:Some(number), disc:Some(1), duration_ms:1000, year:Some(2007), saved_album:true, playable:true, ..Default::default() }
}

fn listed(reader: &Reader, composer: &str, page: usize, order: &str, group: &str, index: &SourceIndex) -> Value {
    let options = Options { order: order.into(), group: group.into(), ..Default::default() };
    reader.compositions_page_filtered(&Asked { composer, by_album: group == "album", ..Default::default() }, page, &options, index, None)
}

#[test]
fn source_works_merge_with_sql_tags_without_discarding_their_interpretations() {
    let reader = reader();
    let index = SourceIndex::new(vec![source(-2,2),source(-1,1)], vec![]);
    let (works, total) = reader.discovery_compositions_using("Writer", "", 0, &index).unwrap();
    assert_eq!((total, works[0].tracks, works[0].albums), (1,3,2));
    assert_eq!((works[0].recordings, works[0].duration_ms), (2,2500));
    let page = reader.compositions_page("Writer", "", 0, false, false, &index);
    assert_eq!(page["items"][0]["artwork"], "/covers/local.jpg");
    let mut selection = Selection { kind:"work".into(), work:works[0].key.clone(), ..Default::default() };
    let local = reader.recordings_page_ordered(&selection, "1987", 0, false, &index);
    assert_eq!(local["total"], 1);
    assert_eq!(local["items"][0]["artwork"], "/covers/local.jpg");
    assert_eq!(local["items"][0]["year"], 1987);
    let recordings = reader.recordings_page_ordered(&selection, "", 0, false, &index);
    assert_eq!(recordings["total"], 2);
    let remote = recordings["items"].as_array().unwrap().iter().find(|row| row["album"] == -10).unwrap();
    assert_eq!(remote["source"], "guest");
    assert_eq!(remote["year"], 2007);
    selection.recording = remote["recording"].as_str().unwrap().into();
    let parts = snapshot(reader.work_parts_using(&selection, &index).unwrap());
    assert_eq!(parts.ids, [-1,-2]);
    assert_eq!(parts.album_ids, [-10]);
    assert_eq!(parts.totals.duration_ms, 2000);
}

#[test]
fn absent_composers_never_merge_across_source_and_library_identity_spaces() {
    let reader = reader();
    reader.lib.connection().execute("DELETE FROM track_composers", []).unwrap();
    let mut a = source(-1,1); a.composers.clear(); a.album = -1;
    let mut b = a.clone(); b.track = -2; b.plugin = "other".into();
    // Another record, not the other source's copy of it.
    (b.album, b.album_title) = (-2, "Another interpretation".into());
    let index = SourceIndex::new(vec![a,b], vec![]);
    let (works, total) = reader.discovery_compositions_using("", "", 0, &index).unwrap();
    assert_eq!((works.len(), total), (3,3));
    assert!(works.iter().all(|work| work.tracks == 1));
}

#[test]
fn merged_pages_are_ordered_searchable_and_do_not_drop_a_source_only_tail() {
    let reader = reader();
    for n in 0..125 {
        reader.lib.connection().execute("INSERT INTO tracks(source_id,external_id,title,work,added_at) VALUES (1,?1,'Part',?2,1)",
            [format!("/extra/{n}"),format!("Work {n:03}")]).unwrap();
    }
    let mut extra = source(-1,1); extra.work = "Work 200".into();
    let index = SourceIndex::new(vec![extra], vec![]);
    let (page, total) = reader.discovery_compositions_using("", "Work", 2, &index).unwrap();
    assert_eq!((page.len(), total), (6,126));
    assert_eq!(page.last().unwrap().title, "Work 200");
    assert_eq!(reader.discovery_compositions_using("Writer", "200", 0, &index).unwrap().1, 1);
    assert_eq!(reader.discovery_compositions_using("Different", "200", 0, &index).unwrap().1, 0);
}

#[test]
fn work_keys_match_sql_unicode_casing_and_ignore_composer_insertion_order() {
    let reader = reader();
    reader.lib.set_track_composers(1, &["Ångström".into(),"Second".into()]).unwrap();
    reader.lib.rebuild_composers().unwrap();
    let mut item = source(-1,1); item.composers = vec!["Second".into(),"Ångström".into()];
    assert_eq!(key(&item), reader.lib.compositions("", "", 0).unwrap().0[0].key);
    let changes = reader.lib.connection().total_changes();
    let index = SourceIndex::new(vec![item], vec![]);
    assert_eq!(reader.discovery_compositions_using("", "", 0, &index).unwrap().1, 1);
    assert_eq!(reader.lib.connection().total_changes(), changes);
}

#[test]
fn unicode_search_finds_both_library_and_source_work_tags_without_rewriting_identity() {
    let reader = reader();
    reader.lib.connection().execute("UPDATE tracks SET work='Préludes'", []).unwrap();
    let mut item = source(-1,1); item.work = "Évocations".into();
    let index = SourceIndex::new(vec![item], vec![]);
    let (local, _) = reader.discovery_compositions_using("", "PRELUDES", 0, &index).unwrap();
    assert_eq!(local[0].title, "Préludes");
    let (remote, _) = reader.discovery_compositions_using("", "evocations", 0, &index).unwrap();
    assert_eq!(remote[0].title, "Évocations");
}

#[test]
fn a_source_part_title_names_its_work_and_the_classical_switch_keeps_classical_works() {
    let reader = reader();
    let mut cantata = source(-1, 1);
    cantata.work.clear(); cantata.title = "Cantata, JLB 5: I. Chorus".into(); cantata.composers = vec!["Johann Ludwig Bach".into()];
    cantata.genres = vec!["Baroque".into()];
    let mut part = cantata.clone(); part.track = -2; part.number = Some(2); part.title = "Cantata, JLB 5: II. Aria".into();
    let mut song = source(-3, 1); song.work.clear(); song.title = "Song - Live".into(); song.composers = vec!["Band Member".into()];
    let mut riff = source(-4, 1); riff.work = "Riff".into(); riff.composers = vec!["Band Member".into()];
    let index = SourceIndex::new(vec![cantata, part, song, riff], vec![]);
    assert_eq!(reader.compositions_page("", "", 0, false, false, &index)["total"], 3, "Suite, the cantata and Riff; a song title names no work");
    let only = reader.compositions_page("", "", 0, false, true, &index);
    assert_eq!(only["total"], 1, "only the cantata's record is classical");
    let cantata = &only["items"][0];
    assert_eq!((cantata["name"].as_str(), cantata["tracks"].as_u64()), (Some("Cantata, JLB 5"), Some(2)));
    assert_eq!((cantata["period"]["value"].as_str(), cantata["form"]["value"].as_str()), (Some("baroque"), Some("cantata")));
    assert_eq!(only["columns"]["date"], false);
    let selection = Selection { kind:"work".into(), work:cantata["work"].as_str().unwrap().into(), ..Default::default() };
    assert_eq!(snapshot(reader.work_parts_using(&selection, &index).unwrap()).ids, [-1, -2]);
    reader.lib.connection().execute_batch("INSERT INTO genres(id,name) VALUES (1,'Baroque');
        INSERT INTO track_genres(track_id,genre_id) VALUES (1,1);").unwrap();
    let only = reader.compositions_page("", "", 0, false, true, &index);
    assert_eq!(only["total"], 2, "a work with a track of a classical genre is classical");
}

#[test]
fn soloists_varying_by_movement_stay_in_one_recording_and_preserve_track_order() {
    let reader = reader();
    let tracks = [(-1, 1, "I. Trauermarsch", "Berliner Philharmoniker"), (-2, 2, "II. Stürmisch bewegt", "Berliner Philharmoniker"),
        (-3, 3, "III. Scherzo", "Gerd Seifert"), (-4, 4, "IV. Adagietto", "Berliner Philharmoniker"), (-5, 5, "V. Rondo-Finale", "Berliner Philharmoniker")]
        .into_iter().map(|(track, number, part, artist)| SourceItem {
            track, album: -50, plugin: "guest".into(), album_artist: "Berliner Philharmoniker".into(),
            album_title: "Mahler: Symphony No. 5".into(), title: format!("Mahler: Symphony No. 5: {part}"),
            artists: vec![artist.into()], composers: vec!["Gustav Mahler".into()], genres: vec!["Classical".into()],
            number: Some(number), disc: Some(1), duration_ms: 1000, saved_album: true, playable: true, ..Default::default()
        }).collect();
    let index = SourceIndex::new(tracks, vec![]);
    let page = reader.compositions_page("Gustav Mahler", "", 0, false, true, &index);
    assert_eq!((page["total"].as_u64(), page["items"][0]["tracks"].as_u64(), page["items"][0]["recordings"].as_u64()), (Some(1), Some(5), Some(1)));
    let mut selection = Selection { kind: "work".into(), work: page["items"][0]["work"].as_str().unwrap().into(), composers: vec!["Gustav Mahler".into()], ..Default::default() };
    let found = reader.recordings_page_ordered(&selection, "", 0, false, &index);
    assert_eq!((found["total"].as_u64(), found["items"][0]["tracks"].as_u64()), (Some(1), Some(5)));
    assert_eq!(found["items"][0]["artist"], "Berliner Philharmoniker, Gerd Seifert");
    selection.recording = found["items"][0]["recording"].as_str().unwrap().into();
    assert_eq!(snapshot(reader.work_parts_using(&selection, &index).unwrap()).ids, [-1, -2, -3, -4, -5]);
}

#[test]
fn multi_part_work_with_varying_soloists_stays_one_recording() {
    let reader = reader();
    let tracks = [(-11, 1, "Teil 1: I. Chorus", "Dresdner Kreuzchor"), (-12, 2, "Teil 1: II. Evangelist", "Peter Schreier"),
        (-13, 10, "Teil 2: I. Sinfonia", "Martin Flämig"), (-14, 24, "Teil 3: I. Chorus", "Dresdner Kreuzchor")]
        .into_iter().map(|(track, number, part, artist)| SourceItem {
            track, album: -60, plugin: "guest".into(), album_artist: "Martin Flämig".into(),
            album_title: "Weihnachtsoratorium, BWV 248".into(), title: format!("Weihnachtsoratorium, BWV 248 - {part}"),
            artists: vec![artist.into()], composers: vec!["Johann Sebastian Bach".into()], genres: vec!["Classical".into()],
            number: Some(number), disc: Some(1), duration_ms: 1000, saved_album: true, playable: true, ..Default::default()
        }).collect();
    let index = SourceIndex::new(tracks, vec![]);
    let page = reader.compositions_page("Johann Sebastian Bach", "", 0, false, true, &index);
    assert_eq!((page["total"].as_u64(), page["items"][0]["recordings"].as_u64()), (Some(1), Some(1)));
    let selection = Selection { kind: "work".into(), work: page["items"][0]["work"].as_str().unwrap().into(), composers: vec!["Johann Sebastian Bach".into()], ..Default::default() };
    let found = reader.recordings_page_ordered(&selection, "", 0, false, &index);
    assert_eq!(found["items"][0]["artist"], "Martin Flämig, Dresdner Kreuzchor, Peter Schreier");
}

#[test]
fn two_complete_performances_on_one_album_remain_separate_recordings() {
    let reader = reader();
    let tracks = [(-21, 1, 1, "Symphony No. 3: I. First"), (-22, 1, 2, "Symphony No. 3: II. Second"),
        (-23, 2, 1, "Symphony No. 3: I. First"), (-24, 2, 2, "Symphony No. 3: II. Second")]
        .into_iter().map(|(track, disc, number, title)| SourceItem {
            track, album: -70, plugin: "guest".into(), album_artist: "Orchestra".into(),
            album_title: "Double Recording".into(), title: title.into(), artists: vec!["Orchestra".into()],
            composers: vec!["Gustav Mahler".into()], genres: vec!["Classical".into()], number: Some(number), disc: Some(disc), duration_ms: 1000, ..Default::default()
        }).collect();
    let index = SourceIndex::new(tracks, vec![]);
    let page = reader.compositions_page("Gustav Mahler", "", 0, false, true, &index);
    assert_eq!(page["items"][0]["recordings"], 2);
}

#[test]
fn local_recording_with_varying_track_artists_stays_one_recording() {
    let reader = reader();
    reader.lib.connection().execute_batch("INSERT INTO albums(id,title,album_artist) VALUES (2,'Local Symphony','Orchestra');
        INSERT INTO tracks(id,source_id,external_id,title,artist,album_id,disc_number,track_number,work,added_at,duration_ms) VALUES
        (10,1,'/10','I. Allegro','Orchestra',2,1,1,'Symphony',1,1000),
        (11,1,'/11','II. Adagio','Orchestra',2,1,2,'Symphony',1,1000),
        (12,1,'/12','III. Scherzo','Soloist',2,1,3,'Symphony',1,1000);
        INSERT INTO composers(id,name) VALUES (2,'Gustav Mahler');
        INSERT INTO track_composers(track_id,composer_id) VALUES (10,2),(11,2),(12,2);
        INSERT INTO genres(id,name) VALUES (1,'Classical');
        INSERT INTO track_genres(track_id,genre_id) VALUES (10,1),(11,1),(12,1);").unwrap();
    let index = SourceIndex::default();
    let page = reader.compositions_page("Gustav Mahler", "", 0, false, true, &index);
    assert_eq!((page["items"][0]["tracks"].as_u64(), page["items"][0]["recordings"].as_u64()), (Some(3), Some(1)));
    let selection = Selection { kind: "work".into(), work: page["items"][0]["work"].as_str().unwrap().into(), composers: vec!["Gustav Mahler".into()], ..Default::default() };
    let found = reader.recordings_page_ordered(&selection, "", 0, false, &index);
    assert_eq!((found["total"].as_u64(), found["items"][0]["artist"].as_str()), (Some(1), Some("Orchestra, Soloist")));
}

#[test]
fn a_recording_key_saved_with_an_artist_name_still_lists_its_album() {
    let reader = reader();
    reader.lib.connection().execute_batch("INSERT INTO albums(id,title,album_artist) VALUES (2,'Local Symphony','Orchestra');
        INSERT INTO tracks(id,source_id,external_id,title,artist,album_id,disc_number,track_number,work,added_at,duration_ms) VALUES
        (10,1,'/10','I. Allegro','Orchestra',2,1,1,'Symphony',1,1000),
        (11,1,'/11','II. Adagio','Orchestra',2,1,2,'Symphony',1,1000);
        INSERT INTO composers(id,name) VALUES (2,'Gustav Mahler');
        INSERT INTO track_composers(track_id,composer_id) VALUES (10,2),(11,2);
        INSERT INTO genres(id,name) VALUES (1,'Classical');
        INSERT INTO track_genres(track_id,genre_id) VALUES (10,1),(11,1);").unwrap();
    let index = SourceIndex::default();
    let page = reader.compositions_page("Gustav Mahler", "", 0, false, true, &index);
    let mut selection = Selection { kind: "work".into(), work: page["items"][0]["work"].as_str().unwrap().into(), composers: vec!["Gustav Mahler".into()], ..Default::default() };
    selection.recording = json!(["library", 2, "orchestra"]).to_string();
    assert_eq!(snapshot(reader.work_parts_using(&selection, &index).unwrap()).ids, [10, 11]);
    selection.recording = json!(["library", 3, "orchestra"]).to_string();
    assert!(reader.work_parts_using(&selection, &index).unwrap().is_empty());
}

#[test]
fn a_recording_lists_its_performers_beside_the_joined_text() {
    let reader = reader();
    reader.lib.connection().execute_batch("INSERT INTO albums(id,title,album_artist) VALUES (2,'Local Symphony','Orchestra');
        INSERT INTO tracks(id,source_id,external_id,title,artist,album_id,disc_number,track_number,work,added_at,duration_ms) VALUES
        (10,1,'/10','I. Allegro','Orchestra',2,1,1,'Symphony',1,1000),
        (11,1,'/11','II. Adagio','Soloist',2,1,2,'Symphony',1,1000);
        INSERT INTO composers(id,name) VALUES (2,'Gustav Mahler');
        INSERT INTO track_composers(track_id,composer_id) VALUES (10,2),(11,2);
        INSERT INTO genres(id,name) VALUES (1,'Classical');
        INSERT INTO track_genres(track_id,genre_id) VALUES (10,1),(11,1);").unwrap();
    let index = SourceIndex::default();
    let page = reader.compositions_page("Gustav Mahler", "", 0, false, true, &index);
    let selection = Selection { kind: "work".into(), work: page["items"][0]["work"].as_str().unwrap().into(), composers: vec!["Gustav Mahler".into()], ..Default::default() };
    let found = reader.recordings_page_ordered(&selection, "", 0, false, &index);
    assert_eq!(found["items"][0]["performers"], json!(["Orchestra", "Soloist"]));
    assert_eq!(found["items"][0]["artist"], "Orchestra, Soloist");
}

#[test]
fn classical_source_tracks_resolve_tempo_comma_sections_subletters_and_standalone_works() {
    let reader = reader();
    let make = |track: i64, album: i64, number: i64, title: &str, composer: &str| {
        let mut item = source(track, number);
        item.album = album;
        item.work.clear();
        item.title = title.into();
        item.composers = vec![composer.into()];
        item.genres = if composer == "Pop Writer" { Vec::new() } else { vec!["Classical".into()] };
        item
    };
    let index = SourceIndex::new(
        vec![
            make(-1, -11, 1, "Partita No. 1, BWV 825: Allemande", "Johann Sebastian Bach"),
            make(-2, -12, 1, "St Matthew Passion, BWV 244, Pt. 1: No. 1, Chorus", "Johann Sebastian Bach"),
            make(-3, -13, 1, "Mass in B minor, BWV 232, I. Kyrie: No. 1, Kyrie eleison", "Johann Sebastian Bach"),
            make(-4, -14, 1, "Symphony No. 3: IVa. Very slow", "Gustav Mahler"),
            make(-5, -14, 2, "Symphony No. 3: VIf. Tempo I", "Gustav Mahler"),
            make(-6, -15, 1, "Nocturne in C minor", "Frédéric Chopin"),
        ],
        vec![],
    );
    let only = reader.compositions_page("", "", 0, false, true, &index);
    assert_eq!(only["total"], 5);
    let items = only["items"].as_array().unwrap();
    for (name, expected_tracks) in [
        ("Partita No. 1, BWV 825", 1u64),
        ("St Matthew Passion, BWV 244", 1),
        ("Mass in B minor, BWV 232", 1),
        ("Symphony No. 3", 2),
        ("Nocturne in C minor", 1),
    ] {
        let row = items.iter().find(|r| r["name"].as_str() == Some(name)).unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(row["tracks"].as_u64(), Some(expected_tracks), "{name}");
        let selection = Selection { kind: "work".into(), work: row["work"].as_str().unwrap().into(), ..Default::default() };
        assert_eq!(reader.work_parts_using(&selection, &index).unwrap().len(), expected_tracks as usize, "{name}");
    }
}

#[test]
fn classical_album_prefixes_group_adjacent_tracks_and_ignore_non_classical_tracks() {
    let reader = reader();
    let make = |track: i64, album: i64, number: i64, title: &str, composer: &str| {
        let mut item = source(track, number);
        item.album = album;
        item.work.clear();
        item.title = title.into();
        item.composers = vec![composer.into()];
        item.genres = if composer == "Pop Writer" { Vec::new() } else { vec!["Classical".into()] };
        item
    };
    let index = SourceIndex::new(
        vec![
            make(-1, -20, 1, "Pictures at an Exhibition: Promenade", "Modest Mussorgsky"),
            make(-2, -20, 2, "Pictures at an Exhibition: Gnomus", "Modest Mussorgsky"),
            make(-3, -21, 1, "Album Track: Intro", "Pop Writer"),
            make(-4, -21, 2, "Album Track: Outro", "Pop Writer"),
            make(-5, -22, 1, "Song: Part One", "Pop Writer"),
            make(-6, -22, 2, "Cocaine, Part 2", "Pop Writer"),
            make(-7, -22, 3, "Hello, Act I", "Pop Writer"),
        ],
        vec![],
    );
    let page = reader.compositions_page("", "", 0, false, false, &index);
    let items = page["items"].as_array().unwrap();
    let pictures = items.iter().find(|r| r["name"].as_str() == Some("Pictures at an Exhibition")).expect("pictures");
    assert_eq!(pictures["tracks"].as_u64(), Some(2));
    for rejected in ["Album Track", "Song", "Cocaine", "Hello"] {
        assert!(items.iter().all(|r| r["name"].as_str() != Some(rejected)), "{rejected}");
    }
    let selection = Selection { kind: "work".into(), work: pictures["work"].as_str().unwrap().into(), ..Default::default() };
    assert_eq!(snapshot(reader.work_parts_using(&selection, &index).unwrap()).ids, [-1, -2]);
}

#[test]
fn live_classical_album_movements_keep_adjacency_across_tempo_words() {
    let reader = reader();
    let make = |track: i64, number: i64, title: &str| {
        let mut item = source(track, number);
        item.album = -30;
        item.work.clear();
        item.title = title.into();
        item.composers = vec!["Richard Strauss".into()];
        item.genres = vec!["Classical".into()];
        item
    };
    let index = SourceIndex::new(
        vec![
            make(-1, 1, "Eine Alpensinfonie, Op. 64, TrV 233: Night (1) (Live)"),
            make(-2, 2, "Eine Alpensinfonie, Op. 64, Trv 233: Elegy (Live)"),
            make(-3, 3, "Eine Alpensinfonie, Op. 64, TrV 233: Sunset (Live)"),
        ],
        vec![],
    );
    let page = reader.compositions_page("Richard Strauss", "", 0, false, true, &index);
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["name"], "Eine Alpensinfonie, Op. 64, TrV 233");
    assert_eq!(page["items"][0]["tracks"], 3);
}

#[test]
fn on_classical_records_the_person_filter_matches_source_items_spelled_otherwise_and_legacy_work_keys() {
    let reader = reader();
    reader.lib.connection().execute_batch("
        INSERT INTO albums(id, title, album_artist) VALUES (2, 'Local Mass', 'Choir');
        INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, work, added_at) VALUES
        (10, 1, '/10', 'I. Kyrie', 'Choir', 2, 'Mass in B minor', 1);").unwrap();
    reader.lib.set_track_genres(10, &["Classical".to_string()]).unwrap();
    reader.lib.set_track_composers(10, &["J.S. Bach".to_string()]).unwrap();
    reader.lib.rebuild_composers().unwrap();
    let mut remote_part = source(-10, 1);
    remote_part.work = "Mass in B minor".into();
    remote_part.composers = vec!["Bach, J.S.".into()];
    remote_part.genres = vec!["Baroque".into()];
    let index = SourceIndex::new(vec![remote_part], vec![]);
    let page = reader.compositions_page("Johann Sebastian Bach", "", 0, false, true, &index);
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["tracks"], 2);
    let legacy_selection = Selection {
        kind: "work".into(),
        work: json!(["mass in b minor", ["bach, j.s."], null]).to_string(),
        ..Default::default()
    };
    assert_eq!(snapshot(reader.work_parts_using(&legacy_selection, &index).unwrap()).ids, [10, -10]);
}

#[test]
fn conductors_ensembles_cross_filters_and_structured_recording_metadata() {
    let lib = chilpa_library::Library::in_memory().unwrap();
    let source_id = lib.source_id("local", "default").unwrap();
    let album1 = lib.source_edition(source_id, "figaro-solti", "Figaro (Solti)", "Solti", Some(1982)).unwrap();
    let album2 = lib.source_edition(source_id, "figaro-kleiber", "Figaro (Kleiber)", "Kleiber", Some(1955)).unwrap();
    lib.connection().execute_batch(&format!("
        INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, disc_number, track_number, duration_ms, added_at) VALUES
        (1, {source_id}, '/m/1.flac', 'No. 1 Duettino', 'Soloist A', {album1}, 1, 1, 180000, 1),
        (2, {source_id}, '/m/2.flac', 'No. 2 Duettino', 'Soloist B', {album1}, 1, 2, 160000, 1),
        (3, {source_id}, '/m/3.flac', 'No. 1 Duettino', 'Soloist C', {album2}, 1, 1, 175000, 1);
    ")).unwrap();
    let first_tags = chilpa_tags::Tags {
        work: Some("The Marriage of Figaro".into()),
        section: Some("Act I".into()),
        movement: Some("No. 1 Duettino".into()),
        movement_number: Some(1),
        movement_total: Some(28),
        work_type: Some("Opera".into()),
        opus: Some("K. 492".into()),
        composers: vec!["Wolfgang Amadeus Mozart".into()],
        roles: vec![
            chilpa_tags::RoleCredit { role: "conductor", name: "Sir Georg Solti".into() },
            chilpa_tags::RoleCredit { role: "orchestra", name: "London Philharmonic Orchestra".into() },
            chilpa_tags::RoleCredit { role: "choir", name: "London Opera Chorus".into() },
            chilpa_tags::RoleCredit { role: "soloist", name: "Kiri Te Kanawa".into() },
        ],
        ..Default::default()
    };
    let mut second_tags = first_tags.clone();
    second_tags.section = Some("Act II".into());
    second_tags.movement = Some("No. 2 Duettino".into());
    second_tags.movement_number = Some(2);
    let other_tags = chilpa_tags::Tags {
        work: Some("The Marriage of Figaro".into()),
        section: Some("Act I".into()),
        movement: Some("No. 1 Duettino".into()),
        movement_number: Some(1),
        movement_total: Some(28),
        work_type: Some("Opera".into()),
        opus: Some("K. 492".into()),
        composers: vec!["Wolfgang Amadeus Mozart".into()],
        roles: vec![
            chilpa_tags::RoleCredit { role: "conductor", name: "Erich Kleiber".into() },
            chilpa_tags::RoleCredit { role: "orchestra", name: "Wiener Philharmoniker".into() },
        ],
        ..Default::default()
    };
    lib.save_track_classical_records(1, Some(album1), &first_tags, "tag").unwrap();
    lib.save_track_classical_records(2, Some(album1), &second_tags, "tag").unwrap();
    lib.save_track_classical_records(3, Some(album2), &other_tags, "tag").unwrap();
    lib.rebuild_composers().unwrap();
    lib.connection().execute("UPDATE works SET composed_year = 1786, instrumentation = 'Orchestra and voices' WHERE depth = 0", []).unwrap();

    let reader = Reader::of(lib);

    // 1. Conductors & Ensembles root listings
    let conductors = reader.discovery_page("conductors", "", "", 0);
    assert_eq!(conductors["total"], 2);
    assert_eq!(reader.discovery_page("conductors", r#"{"all":true}"#, "", 0)["total"], 2, "the list opened on everyone");
    assert_eq!(conductors["items"][0]["kind"], "conductor");
    assert_eq!(conductors["items"][0]["name"], "Erich Kleiber");
    assert_eq!(conductors["items"][1]["name"], "Sir Georg Solti");

    let ensembles = reader.discovery_page("ensembles", "", "", 0);
    assert_eq!(ensembles["total"], 3, "orchestras and choir grouped under ensembles");
    let chorus = ensembles["items"].as_array().unwrap().iter().find(|item| item["name"] == "London Opera Chorus").unwrap();
    assert_eq!(chorus["kind"], "ensemble");
    assert_eq!(chorus["roles"], json!(["choir"]));

    // 2. Real date & instrumentation columns on compositions
    let works = reader.discovery_page("compositions", "", "", 0);
    assert_eq!(works["total"], 1);
    assert_eq!(works["columns"]["date"], true);
    assert_eq!(works["columns"]["instrumentation"], true);
    assert_eq!(works["items"][0]["date"]["label"], "1786");
    assert_eq!(works["items"][0]["instrumentation"]["label"], "Orchestra and voices");
    assert_eq!(works["items"][0]["hasSections"], true);
    assert_eq!(works["items"][0]["catalogueNumber"], "K. 492");

    // 3. Cross-filter compositions by conductor & ensemble via options
    let filtered = reader.discovery_page_options(
        "compositions",
        "",
        "",
        &json!({"conductor": "Sir Georg Solti", "ensemble": "London Opera Chorus"}).to_string(),
        0,
    );
    assert_eq!(filtered["total"], 1);
    assert_eq!(filtered["items"][0]["recordings"], 1);
    let mismatched = reader.discovery_page_options(
        "compositions",
        "",
        "",
        &json!({"conductor": "Erich Kleiber", "ensemble": "London Opera Chorus"}).to_string(),
        0,
    );
    assert_eq!(mismatched["total"], 0);

    // 4. Structured conductors, ensembles, soloists, sections in recordings_page_ordered
    let work_key = works["items"][0]["work"].as_str().unwrap().to_string();
    let work_sel = json!({"kind": "work", "name": "The Marriage of Figaro", "work": work_key}).to_string();
    let recordings = reader.discovery_page("recordings", &work_sel, "", 0);
    assert_eq!(recordings["total"], 2);
    let first_recording = recordings["items"].as_array().unwrap().iter().find(|r| r["album"] == album1).unwrap();
    assert_eq!(first_recording["conductors"], json!(["Sir Georg Solti"]));
    assert_eq!(first_recording["ensembles"], json!(["London Philharmonic Orchestra", "London Opera Chorus"]));
    assert_eq!(first_recording["soloists"], json!(["Kiri Te Kanawa"]));
    assert_eq!(first_recording["section_title"], "Act I");
    assert_eq!(first_recording["movement_number"], 1);
    assert_eq!(first_recording["movement_total"], 28);
    assert_eq!(first_recording["sections"], json!(["Act I", "Act II"]));

    // 5. Conductor detail tabs: Compositions, Recordings, Albums (via snapshot)
    let conductor_sel = json!({"kind": "conductor", "name": "Sir Georg Solti"}).to_string();
    let c_works = reader.discovery_page("conductors", &conductor_sel, "", 0);
    assert_eq!(c_works["total"], 1);
    let c_recs = reader.discovery_page("recordings", &conductor_sel, "", 0);
    assert_eq!(c_recs["total"], 1);
    assert_eq!(c_recs["items"][0]["work"], work_key);
    assert_eq!(c_recs["items"][0]["workTitle"], "The Marriage of Figaro");
    let c_snap = reader.discovery_snapshot(&conductor_sel);
    assert_eq!(c_snap.ids, [1, 2]);
    assert_eq!(c_snap.album_ids, [album1]);

    // 6. Recording parts with sections emit depth-1 section headers with section duration
    assert_eq!(works["items"][0]["album"], album1);
    let recording_key = json!({
        "kind": "work",
        "name": "The Marriage of Figaro",
        "work": work_key,
        "recording": first_recording["recording"],
    }).to_string();
    let mut emitted = Vec::new();
    reader.collection_tracks("discovery", &recording_key, &crate::Filter::default(), |found| emitted.push(found));
    assert_eq!(emitted.len(), 1);
    let entries = emitted[0].entries.as_ref().expect("recording with sections emits grouped entries");
    let headers: Vec<_> = entries.iter().filter_map(|e| match e {
        crate::TrackEntry::Header(h) => Some((h.label.as_str(), h.work, h.depth, h.meta.as_str())),
        _ => None,
    }).collect();
    assert_eq!(headers, [("Act I", true, 1, "3:00"), ("Act II", true, 1, "2:40")]);
}

#[test]
fn alias_prefix_is_stripped_and_disambiguated_works_keep_their_own_composer_and_period() {
    let reader = reader();
    let mut concerto = source(-1, 1);
    concerto.work.clear();
    concerto.title = "Rachmaninov: Piano Concerto No. 3 in D Minor, Op. 30: I. Allegro".into();
    concerto.composers = vec!["Sergei Rachmaninoff".into()];
    assert_eq!(work_of(&concerto).as_deref(), Some("Piano Concerto No. 3 in D Minor, Op. 30"));

    let mut classical_symphony = source(-2, 1);
    classical_symphony.work.clear();
    classical_symphony.title = "Sinfonia in D Major, Wq. 183/1, H. 663: I. Allegro di molto".into();
    classical_symphony.composers = vec!["Carl Philipp Emanuel Bach".into()];
    classical_symphony.genres = vec!["Classical".into()];
    let mut baroque_symphony = source(-3, 2);
    baroque_symphony.work.clear();
    baroque_symphony.title = "Sinfonia in F Major, Fk. 67: I. Vivace".into();
    baroque_symphony.composers = vec!["Wilhelm Friedemann Bach".into()];
    baroque_symphony.genres = vec!["Baroque".into()];

    let index = SourceIndex::new(vec![concerto, classical_symphony, baroque_symphony], vec![]);
    let classical_page = reader.compositions_page("Carl Philipp Emanuel Bach", "", 0, false, true, &index);
    assert_eq!(classical_page["total"], 1);
    assert_eq!(classical_page["items"][0]["name"], "Sinfonia in D Major, Wq. 183/1, H. 663");
    assert_eq!(classical_page["items"][0]["period"]["value"], "classical");

    let baroque_page = reader.compositions_page("Wilhelm Friedemann Bach", "", 0, false, true, &index);
    assert_eq!(baroque_page["total"], 1);
    assert_eq!(baroque_page["items"][0]["name"], "Sinfonia in F Major, Fk. 67");
    assert_eq!(baroque_page["items"][0]["period"]["value"], "baroque");
}

#[test]
fn compositions_are_ordered_and_gathered_by_composer_and_by_album() {
    let reader = reader();
    let make = |track: i64, album: i64, title: &str, work: &str, composer: &str| SourceItem {
        work: work.into(), album, album_title: title.into(), composers: vec![composer.into()], album_artist: "Player".into(), ..source(track, 1) };
    let index = SourceIndex::new(vec![make(-1, -11, "Volume 10", "Zadok", "Writer"), make(-2, -12, "Volume 9", "Zadok", "Writer"),
        make(-3, -12, "Volume 9", "Aria", "Author")], vec![]);
    let page = |order: &str, group: &str, at: usize| listed(&reader, "", at, order, group, &index);
    let names = |page: &Value| page["items"].as_array().unwrap().iter().map(|row| format!("{}{}", if row["kind"] == "group" { "#" } else { "" }, row["name"].as_str().unwrap())).collect::<Vec<_>>();
    assert_eq!(names(&page("name", "", 0)), ["Aria", "Suite", "Zadok"]);
    assert_eq!(names(&page("recordings", "", 0)), ["Zadok", "Aria", "Suite"]);
    assert_eq!(names(&page("composer-desc", "", 0)), ["Suite", "Zadok", "Aria"]);
    let composers = page("name-desc", "composer", 0);
    assert_eq!(names(&composers), ["#Author", "Aria", "#Writer", "Zadok", "Suite"]);
    assert_eq!((&composers["total"], &composers["works"], &composers["items"][2]["count"]), (&json!(5), &json!(3), &json!(2)));
    let albums = page("name", "album", 0);
    assert_eq!(names(&albums), ["#Local interpretation", "Suite", "#Volume 9", "Aria", "Zadok", "#Volume 10", "Zadok"]);
    assert_eq!((&albums["items"][0]["artwork"], &albums["items"][0]["album"]), (&json!("/covers/local.jpg"), &json!(1)));
    assert_eq!((&albums["items"][2]["detail"], &albums["items"][2]["album"]), (&json!("Player"), &json!(-12)));
    assert_eq!(page("name", "album", 1)["items"], json!([]));
    assert_eq!(page("name", "album", 1)["total"], 7);
}

#[test]
fn a_grouped_list_keeps_its_place_from_one_page_to_the_next() {
    let reader = reader();
    let items = (1..=PAGE as i64 + 5).map(|n| SourceItem { work: format!("Work {n}"), album: -11, composers: vec!["Author".into()], ..source(-n, n) }).collect();
    let index = SourceIndex::new(items, vec![]);
    let page = |at: usize| listed(&reader, "Author", at, "name", "composer", &index);
    let (first, second) = (page(0), page(1));
    assert_eq!((first["items"].as_array().unwrap().len(), second["items"].as_array().unwrap().len()), (PAGE, 6));
    assert_eq!((&first["items"][0]["kind"], &first["items"][PAGE - 1]["name"], &second["items"][0]["name"]), (&json!("group"), &json!("Work 59"), &json!("Work 60")));
    assert_eq!((&first["total"], &second["total"]), (&json!(PAGE + 6), &json!(PAGE + 6)));
}

#[test]
fn works_of_the_library_and_of_a_source_count_up_together() {
    let reader = reader();
    reader.lib.connection().execute_batch("INSERT INTO tracks(id,source_id,external_id,title,artist,album_id,work,added_at,duration_ms) VALUES
        (2,1,'/three','Part I','Player',1,'3 Dances',1,500), (3,1,'/fifteen','Part I','Player',1,'15 Inventions',1,500);").unwrap();
    let index = SourceIndex::new(["27 Pieces", "4 Duets", "Étude 2", "Zadok"].iter().zip(1..).map(|(work, n)| SourceItem { work: work.to_string(), ..source(-n, n) }).collect(), vec![]);
    let names = |descending: bool| reader.compositions_page("", "", 0, descending, false, &index)["items"].as_array().unwrap().iter().map(|row| row["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let mut up = vec!["3 Dances", "4 Duets", "15 Inventions", "27 Pieces", "Étude 2", "Suite", "Zadok"];
    assert_eq!(names(false), up);
    up.reverse();
    assert_eq!(names(true), up);
}

#[test]
fn under_an_album_a_work_is_that_albums_recording_in_its_own_order() {
    let reader = reader();
    reader.lib.connection().execute_batch("INSERT INTO albums(id,title,album_artist,artwork_path) VALUES (2,'Violin Alone','Player','/covers/violin.jpg');
        INSERT INTO tracks(id,source_id,external_id,title,artist,album_id,disc_number,track_number,work,added_at,duration_ms) VALUES
        (10,1,'/10','I','Player',2,1,1,'Zadok',1,1000), (11,1,'/11','II','Player',2,1,2,'Zadok',1,1000), (12,1,'/12','I','Player',2,2,1,'Suite',1,3000);").unwrap();
    for track in 10..13 { reader.lib.set_track_composers(track, &["Writer".into()]).unwrap(); }
    reader.lib.rebuild_composers().unwrap();
    let index = SourceIndex::new(vec![source(-1, 1), source(-2, 2)], vec![]);
    let page = listed(&reader, "", 0, "album", "album", &index);
    let rows: Vec<_> = page["items"].as_array().unwrap().iter().map(|row| (row["name"].as_str().unwrap(), row["duration"].as_u64(), row["recordings"].as_u64(), row["artwork"].as_str())).collect();
    assert_eq!(rows, [("Local interpretation", None, None, Some("/covers/local.jpg")), ("Suite", Some(500), Some(3), Some("/covers/local.jpg")),
        ("Source interpretation", None, None, Some("")), ("Suite", Some(2000), Some(3), None),
        ("Violin Alone", None, None, Some("/covers/violin.jpg")), ("Zadok", Some(2000), Some(1), Some("/covers/violin.jpg")), ("Suite", Some(3000), Some(3), Some("/covers/violin.jpg"))]);
    let plays = |row: usize| {
        let row = &page["items"][row];
        let chosen = Selection { kind: "work".into(), work: row["work"].as_str().unwrap().into(), recording: row["recording"].as_str().unwrap().into(), ..Default::default() };
        (row["recordingTitle"].as_str().unwrap().to_string(), snapshot(reader.work_parts_using(&chosen, &index).unwrap()).ids)
    };
    assert_eq!([plays(1), plays(3), plays(6)], [("Local interpretation".into(), vec![1]), ("Source interpretation".into(), vec![-1, -2]), ("Violin Alone".into(), vec![12])]);
    let forms = listed(&reader, "", 0, "catalogue", "form", &index);
    assert_eq!(forms["items"].as_array().unwrap().iter().map(|row| row["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Suite", "Suite", "", "Zadok"]);
    assert!(forms["items"][1]["recording"].is_null());
}

#[test]
fn explicit_source_work_tags_with_sections_merge_and_preserve_recording_counts() {
    let reader = reader();
    let mahler = "Symphony No. 8 in E-Flat Major \"Symphony of a Thousand\"";
    let part1 = format!("{mahler}, Erster Teil");
    let part2 = format!("{mahler}, Zweiter Teil");
    let make = |track: i64, album: i64, disc: i64, number: i64, work: &str, title: &str| SourceItem {
        track,
        album,
        plugin: "guest".into(),
        work: work.into(),
        composers: vec!["Gustav Mahler".into()],
        genres: vec!["Classical".into()],
        album_title: "Mahler 8".into(),
        album_artist: "Orchestra".into(),
        title: title.into(),
        artists: vec!["Orchestra".into()],
        number: Some(number),
        disc: Some(disc),
        duration_ms: 1000,
        saved_album: true,
        playable: true,
        ..Default::default()
    };

    // Case 1: continuous movement numbering across Erster Teil and Zweiter Teil.
    let index_continuous = SourceIndex::new(
        vec![
            make(-1, -80, 1, 1, &part1, "I. Hymnus"),
            make(-2, -80, 1, 2, &part1, "IV. Allegro"),
            make(-3, -80, 1, 3, &part2, "V. Adagio"),
            make(-4, -80, 1, 4, &part2, "XV. Finale"),
        ],
        vec![],
    );
    let page = reader.compositions_page("Gustav Mahler", "", 0, false, true, &index_continuous);
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["name"], mahler);
    assert_eq!(page["items"][0]["tracks"], 4);
    assert_eq!(page["items"][0]["recordings"], 1);
    let selection = Selection {
        kind: "work".into(),
        work: page["items"][0]["work"].as_str().unwrap().into(),
        composers: vec!["Gustav Mahler".into()],
        ..Default::default()
    };
    let recs = reader.recordings_page_ordered(&selection, "", 0, false, &index_continuous);
    assert_eq!(recs["total"], 1);
    assert_eq!(recs["items"][0]["tracks"], 4);
    assert_eq!(snapshot(reader.work_parts_using(&selection, &index_continuous).unwrap()).ids, [-1, -2, -3, -4]);

    // Case 2: Part 2 restarts at I., still one recording.
    let index_restarted = SourceIndex::new(
        vec![
            make(-11, -81, 1, 1, &part1, "I. Hymnus"),
            make(-12, -81, 1, 2, &part1, "II. Allegro"),
            make(-13, -81, 1, 3, &part2, "I. Adagio"),
            make(-14, -81, 1, 4, &part2, "II. Finale"),
        ],
        vec![],
    );
    let page = reader.compositions_page("Gustav Mahler", "", 0, false, true, &index_restarted);
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["name"], mahler);
    assert_eq!(page["items"][0]["tracks"], 4);
    assert_eq!(page["items"][0]["recordings"], 1);
    let selection = Selection {
        kind: "work".into(),
        work: page["items"][0]["work"].as_str().unwrap().into(),
        composers: vec!["Gustav Mahler".into()],
        ..Default::default()
    };
    let recs = reader.recordings_page_ordered(&selection, "", 0, false, &index_restarted);
    assert_eq!(recs["total"], 1);
    assert_eq!(recs["items"][0]["tracks"], 4);
    assert_eq!(snapshot(reader.work_parts_using(&selection, &index_restarted).unwrap()).ids, [-11, -12, -13, -14]);

    // Case 3: two complete performances on one album count as two recordings.
    let index_double = SourceIndex::new(
        vec![
            make(-21, -82, 1, 1, &part1, "I. Hymnus"),
            make(-22, -82, 1, 2, &part2, "I. Adagio"),
            make(-23, -82, 2, 1, &part1, "I. Hymnus"),
            make(-24, -82, 2, 2, &part2, "I. Adagio"),
        ],
        vec![],
    );
    let page = reader.compositions_page("Gustav Mahler", "", 0, false, true, &index_double);
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["recordings"], 2);
    let selection = Selection {
        kind: "work".into(),
        work: page["items"][0]["work"].as_str().unwrap().into(),
        composers: vec!["Gustav Mahler".into()],
        ..Default::default()
    };
    let recs = reader.recordings_page_ordered(&selection, "", 0, false, &index_double);
    assert_eq!(recs["total"], 2);

    // Case 4: non-classical explicit work tag stays untouched.
    let mut pop = source(-31, 1);
    pop.album = -83;
    pop.work = "Cocaine, Part 2".into();
    pop.title = "Cocaine, Part 2".into();
    pop.composers = vec!["Pop Writer".into()];
    pop.genres = vec!["Rock".into()];
    let index_pop = SourceIndex::new(vec![pop], vec![]);
    let page = reader.compositions_page("Pop Writer", "", 0, false, false, &index_pop);
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["name"], "Cocaine, Part 2");
}

#[test]
fn a_source_work_joins_the_library_s_with_or_without_its_catalogue_number() {
    let reader = reader();
    reader.lib.connection().execute("UPDATE tracks SET work = 'Lohengrin'", []).unwrap();
    reader.lib.set_track_composers(1, &["Richard Wagner".into()]).unwrap();
    reader.lib.rebuild_composers().unwrap();
    let tagged = |track: i64, album: i64, work: &str| SourceItem { album, work: work.into(), composers: vec!["Richard Wagner".into()], ..source(track, 1) };
    let index = SourceIndex::new(vec![tagged(-1, -10, "Lohengrin, WWV 75"), tagged(-2, -11, "Lohengrin")], vec![]);
    let (works, total) = reader.discovery_compositions_using("Richard Wagner", "", 0, &index).unwrap();
    assert_eq!((total, works[0].title.as_str(), works[0].tracks, works[0].recordings), (1, "Lohengrin, WWV 75", 3, 3));
    let selection = Selection { kind: "work".into(), work: works[0].key.clone(), ..Default::default() };
    assert_eq!(reader.work_parts_using(&selection, &index).unwrap().len(), 3);
}

fn copied() -> (Reader, SourceIndex) {
    let lib = chilpa_library::Library::in_memory().unwrap();
    lib.connection().execute_batch("INSERT INTO sources(id,provider,instance,label,icon) VALUES (1,'local','default','',''),(2,'subsonic','x','Attic','navidrome');
        INSERT INTO albums(id,title,album_artist,folder) VALUES (1,'Duologues','Trio','a'),(2,'Duologues','Trio','b'),(3,'Songs','Voice','c');
        INSERT INTO tracks(id,source_id,external_id,title,artist,album_id,track_number,work,added_at,duration_ms) VALUES
        (1,1,'/1','I','Trio',1,1,'Suite in C',1,60000),(2,1,'/2','II','Trio',1,2,'Suite in C',1,60000),
        (3,2,'3','I','Trio',2,1,'Suite in C',1,60000),(4,2,'4','II','Trio',2,2,'Suite in C',1,60000),
        (5,1,'/5','I','Voice',3,1,'Sonata in D',1,60000);").unwrap();
    for (id, name) in [(1, "Johann Sebastian Bach"), (2, "Johann Sebastian Bach"), (3, "Anonymous"), (4, "Anonymous"), (5, "Wolfgang Amadeus Mozart")] {
        lib.set_track_composers(id, &[name.into()]).unwrap();
    }
    lib.rebuild_composers().unwrap();
    let mut items = vec![source(-1, 1), source(-2, 2)];
    for item in &mut items {
        (item.work, item.composers) = ("Suite in C".into(), vec!["Johann Sebastian Bach".into()]);
        (item.album_title, item.album_artist, item.duration_ms) = ("Duologues".into(), "Trio".into(), 60_000);
    }
    (Reader::of(lib), SourceIndex::new(items, vec![]))
}

#[test]
fn a_record_in_three_sources_is_one_row_that_names_the_three() {
    let (reader, index) = copied();
    let page = listed(&reader, "", 0, "name", "", &index);
    assert_eq!(page["total"], 2);
    let suite = &page["items"][1];
    assert_eq!((&suite["name"], &suite["recordings"], &suite["tracks"], &suite["composers"][0]), (&json!("Suite in C"), &json!(1), &json!(2), &json!("Johann Sebastian Bach")));
    let labels = |row: &Value| row["sources"].as_array().unwrap().iter().map(|source| source["label"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(labels(suite), ["Local", "Attic", "guest"]);
    assert_eq!((&suite["sources"][0]["local"], &suite["sources"][1]["icon"]), (&json!(true), &json!("navidrome")));

    let mut selection = Selection { kind: "work".into(), work: suite["work"].as_str().unwrap().into(), ..Default::default() };
    let found = reader.recordings_page_ordered(&selection, "", 0, false, &index);
    assert_eq!((&found["total"], labels(&found["items"][0])), (&json!(1), vec!["Local".to_string(), "Attic".into(), "guest".into()]));
    assert_eq!(snapshot(reader.work_parts_using(&selection, &index).unwrap()).ids, [1, 2], "it plays once");
    // A page left open on the source's own copy still opens it.
    selection.recording = json!(["source:guest", -10, 0]).to_string();
    assert_eq!(snapshot(reader.work_parts_using(&selection, &index).unwrap()).ids, [-1, -2]);
    selection.recording.clear();
    selection.excluded_sources = vec!["local:default".into(), "subsonic:x".into()];
    assert_eq!(snapshot(reader.work_parts_using(&selection, &index).unwrap()).ids, [-1, -2]);
}

#[test]
fn works_are_narrowed_by_period_form_and_source() {
    let (reader, index) = copied();
    let page = |options: &str| reader.discovery_page_options("compositions", "", "", options, 0);
    let names = |page: &Value| page["items"].as_array().unwrap().iter().map(|row| row["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let all = listed(&reader, "", 0, "name", "", &index);
    assert_eq!(all["filters"]["periods"].as_array().unwrap().iter().map(|choice| &choice["value"]).collect::<Vec<_>>(), ["baroque", "classical"]);
    let forms = page(r#"{"periods":["baroque"]}"#);
    assert_eq!((names(&forms), &forms["works"]), (vec!["Suite in C".to_string()], &json!(1)));
    assert_eq!(forms["filters"]["periods"].as_array().unwrap().len(), 2, "the other periods can still be chosen");
    assert_eq!(forms["filters"]["forms"].as_array().unwrap().iter().map(|choice| (&choice["value"], &choice["count"])).collect::<Vec<_>>(), [(&json!("suite"), &json!(1))]);
    assert_eq!(names(&page(r#"{"forms":["sonata"]}"#)), ["Sonata in D"]);
    let server = page(r#"{"excluded_sources":["local:default"]}"#);
    assert_eq!((names(&server), &server["items"][0]["composers"][0]), (vec!["Suite in C".to_string()], &json!("Anonymous")));
}

#[test]
fn the_pages_of_a_list_are_read_once_until_the_library_changes() {
    let (reader, _) = copied();
    let page = |at| reader.discovery_page_options("compositions", "", "", "{}", at);
    assert_eq!(page(0)["total"], 2);
    let held = |reader: &Reader| reader.held_works().unwrap();
    let first = held(&reader);
    page(1);
    reader.discovery_page_options("compositions", "", "", r#"{"periods":["baroque"],"order":"composer"}"#, 0);
    assert!(Arc::ptr_eq(&first, &held(&reader)), "another page, order or filter reads nothing again");
    reader.lib.connection().execute("UPDATE tracks SET present = 0 WHERE id = 5", []).unwrap();
    assert_eq!(page(0)["total"], 1);
}

#[test]
fn a_window_s_list_outlives_the_plays_written_while_it_is_scrolled() {
    let (reader, _) = copied();
    let page = |at, revision| reader.discovery_page_shown("compositions", "", "", r#"{"group":"album"}"#, at, Some(revision));
    assert!(page(0, 7)["total"].as_u64().unwrap() > 0);
    let first = reader.held_works().unwrap();
    reader.lib.connection().execute("UPDATE tracks SET added_at = added_at + 1 WHERE id = 1", []).unwrap();
    // Another screen of the same reader notices the write and forgets its own.
    reader.discovery_page_options("labels", "", "", "{}", 0);
    page(1, 7);
    page(0, 7);
    assert!(Arc::ptr_eq(&first, &reader.held_works().unwrap()), "a write that changes nothing shown reads nothing again");
    reader.lib.connection().execute("UPDATE tracks SET present = 0 WHERE id = 5", []).unwrap();
    page(0, 8);
    assert!(!Arc::ptr_eq(&first, &reader.held_works().unwrap()), "the window says when the library changed");
}

#[test]
fn discovery_composers_and_compositions_exclude_placeholders_and_applause_works() {
    let reader = Reader::of(chilpa_library::Library::in_memory().unwrap());
    let row = |track, album, album_title: &str, title: &str, work: &str, composers: &[&str], artists: &[&str]| SourceItem {
        track, album, plugin: "guest".into(), album_title: album_title.into(), title: title.into(), work: work.into(),
        composers: composers.iter().map(|s| (*s).into()).collect(), artists: artists.iter().map(|s| (*s).into()).collect(),
        genres: vec!["Classical".into()], saved_album: true, playable: true, ..Default::default()
    };
    let index = SourceIndex::new(vec![
        row(-1, -10, "Mahler: Symphonie No.4; Berg: 7 frühe Lieder (Live)", "Symphony No. 4: I. Bedächtig", "Symphony No. 4 in G major", &["Gustav Mahler"], &[]),
        row(-2, -10, "Mahler: Symphonie No.4; Berg: 7 frühe Lieder (Live)", "Applause (Live From Philharmonie, Berlin 2005)", "Non-Royalty Bearing: Applause", &["Non-applicable"], &["Gustav Mahler"]),
        row(-3, -11, "Mahler : Symphony No. 6 \"Tragic\" (Live, Berlin 2004)", "Applause", "コウキョウキョクダイ６バン", &["Not Applicable"], &[]),
        row(-4, -12, "Compilation", "Piece", "Real Work", &["Various Composers"], &[]),
    ], vec![]);
    assert_eq!(reader.discovery_names_checked(true, &[], &index).unwrap().into_iter().map(|(name, _)| name).collect::<Vec<_>>(), ["Gustav Mahler"]);
    for page in [reader.compositions_page("", "", 0, false, false, &index), reader.compositions_page("", "", 0, false, true, &index)] {
        let items = page["items"].as_array().unwrap();
        assert_eq!(items.iter().map(|item| item["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Real Work", "Symphony No. 4 in G major"]);
        assert!(items[0]["composers"].as_array().unwrap().is_empty());
    }
    assert_eq!((work_of(&index.items[1]), work_of(&index.items[2])), (None, None));
}
