use super::*;

fn reader() -> Reader {
    let lib = chilpa_library::Library::in_memory().unwrap();
    lib.connection().execute_batch("INSERT INTO sources(id,provider,instance) VALUES (1,'local','default');
        INSERT INTO albums(id,title,album_artist,year,artwork_path) VALUES (1,'Local interpretation','Player',1987,'/covers/local.jpg');
        INSERT INTO tracks(id,source_id,external_id,title,artist,album_id,work,added_at,duration_ms) VALUES
            (1,1,'/part','Part I','Player',1,'Suite',1,500);").unwrap();
    lib.set_track_composers(1, &["Writer".into()]).unwrap();
    Reader::of(lib)
}

fn source(id: i64, number: i64) -> SourceItem {
    SourceItem { track:id, album:-10, plugin:"guest".into(), work:"Suite".into(), composers:vec!["Writer".into()],
        album_title:"Source interpretation".into(), title:format!("Part {number}"), artists:vec!["Quartet".into()],
        number:Some(number), disc:Some(1), duration_ms:1000, year:Some(2007), saved_album:true, playable:true, ..Default::default() }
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
    let mut part = cantata.clone(); part.track = -2; part.number = Some(2); part.title = "Cantata, JLB 5: II. Aria".into();
    let mut song = source(-3, 1); song.work.clear(); song.title = "Song - Live".into(); song.composers = vec!["Band Member".into()];
    let mut riff = source(-4, 1); riff.work = "Riff".into(); riff.composers = vec!["Band Member".into()];
    let index = SourceIndex::new(vec![cantata, part, song, riff], vec![]);
    assert_eq!(reader.compositions_page("", "", 0, false, false, &index)["total"], 3, "Suite, the cantata and Riff; a song title names no work");
    let only = reader.compositions_page("", "", 0, false, true, &index);
    assert_eq!(only["total"], 1, "only the composer in the table is classical");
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
            artists: vec![artist.into()], composers: vec!["Gustav Mahler".into()],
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
            artists: vec![artist.into()], composers: vec!["Johann Sebastian Bach".into()],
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
            composers: vec!["Gustav Mahler".into()], number: Some(number), disc: Some(disc), duration_ms: 1000, ..Default::default()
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
        INSERT INTO track_composers(track_id,composer_id) VALUES (10,2),(11,2),(12,2);").unwrap();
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
        INSERT INTO track_composers(track_id,composer_id) VALUES (10,2),(11,2);").unwrap();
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
        INSERT INTO track_composers(track_id,composer_id) VALUES (10,2),(11,2);").unwrap();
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
fn canonical_composer_filter_matches_aliased_source_items_and_legacy_work_keys() {
    let reader = reader();
    reader.lib.connection().execute_batch("
        INSERT INTO albums(id, title, album_artist) VALUES (2, 'Local Mass', 'Choir');
        INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, work, added_at) VALUES
        (10, 1, '/10', 'I. Kyrie', 'Choir', 2, 'Mass in B minor', 1);
        INSERT INTO composers(id, name) VALUES (2, 'J.S. Bach');
        INSERT INTO track_composers(track_id, composer_id) VALUES (10, 2);").unwrap();
    let mut remote_part = source(-10, 1);
    remote_part.work = "Mass in B minor".into();
    remote_part.composers = vec!["Bach, J.S.".into()];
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
    let mut baroque_symphony = source(-3, 2);
    baroque_symphony.work.clear();
    baroque_symphony.title = "Sinfonia in F Major, Fk. 67: I. Vivace".into();
    baroque_symphony.composers = vec!["Wilhelm Friedemann Bach".into()];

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
