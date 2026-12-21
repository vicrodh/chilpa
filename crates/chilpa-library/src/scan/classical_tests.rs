//! What a read leaves of a file's works, roles and composers, through the
//! same `save_track` a scan and a metadata write use.

use super::save_track;
use crate::store::Library;
use chilpa_tags::{FileInfo, RoleCredit, Tags};
use std::path::Path;
use std::time::Duration;

const FATHER_ID: &str = "11111111-1111-4111-8111-111111111111";
const SON_ID: &str = "22222222-2222-4222-8222-222222222222";
const BROTHER_ID: &str = "33333333-3333-4333-8333-333333333333";
const FIRST_WRITER_ID: &str = "4d5447d7-c61c-4120-ba1b-d7f471d385b9";
const SECOND_WRITER_ID: &str = "ba550d0e-adac-4864-b88b-407cab5e76af";

fn read(lib: &Library, source: i64, file: &str, tags: Tags) -> i64 {
    let info = FileInfo { tags, duration: Duration::from_secs(60), sample_rate_hz: Some(44_100), bit_depth: Some(16), channels: Some(2) };
    save_track(lib, source, file, Some(&info), "track", Path::new(file), None, 1, None).unwrap().0
}

fn tagged(title: &str, album: &str, composers: &[&str]) -> Tags {
    Tags {
        title: Some(title.into()),
        album: Some(album.into()),
        album_artist: Some("Performer".into()),
        artists: vec!["Performer".into()],
        composers: composers.iter().map(|name| name.to_string()).collect(),
        ..Default::default()
    }
}

fn composer_of(lib: &Library, track: i64) -> (i64, String) {
    lib.connection()
        .query_row(
            "SELECT c.id, c.name FROM track_composers tc JOIN composers c ON c.id = tc.composer_id WHERE tc.track_id = ?1",
            [track],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}

fn unlinked_composers(lib: &Library) -> i64 {
    lib.connection()
        .query_row(
            "SELECT count(*) FROM composers WHERE id NOT IN (SELECT composer_id FROM track_composers)
                AND id NOT IN (SELECT composer_id FROM album_composers)",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn a_file_read_again_without_its_work_and_roles_leaves_neither_behind() {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let mut tags = tagged("Allegro con brio", "Symphonies", &["Ludwig van Beethoven"]);
    tags.work = Some("Symphony No. 5".into());
    tags.roles = vec![RoleCredit { role: "conductor", name: "Carlos Kleiber".into() }];
    let track = read(&lib, source, "/m/5/01.flac", tags.clone());
    let rows = |lib: &Library| -> (i64, i64) {
        let count = |table: &str| lib.connection().query_row(&format!("SELECT count(*) FROM {table} WHERE track_id = ?1"), [track], |r| r.get(0)).unwrap();
        (count("track_works"), count("track_credits"))
    };
    assert_eq!(rows(&lib), (1, 1));
    assert_eq!(lib.compositions("", "", 0).unwrap().1, 1);

    tags.work = None;
    tags.roles.clear();
    read(&lib, source, "/m/5/01.flac", tags);
    assert_eq!(rows(&lib), (0, 0), "the work and the conductor the file dropped are gone");
    assert_eq!(lib.compositions("", "", 0).unwrap().1, 0, "and the track is in no composition");
}

#[test]
fn composer_ids_that_do_not_pair_with_the_names_are_given_to_none_of_them() {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let mut pair = tagged("Help!", "Help!", &["Lennon & McCartney"]);
    pair.musicbrainz_composer_ids = vec![FIRST_WRITER_ID.into(), SECOND_WRITER_ID.into()];
    let both = read(&lib, source, "/m/help/01.flac", pair);
    let mut one = tagged("Imagine", "Imagine", &["John Lennon"]);
    one.musicbrainz_composer_ids = vec![FIRST_WRITER_ID.into()];
    let alone = read(&lib, source, "/m/imagine/01.flac", one);
    lib.rebuild_composers().unwrap();
    assert_eq!(composer_of(&lib, alone).1, "John Lennon", "his id is his, not the pair's");
    let pair_id: Option<String> = lib.connection()
        .query_row("SELECT c.mbid FROM track_composers tc JOIN composers c ON c.id = tc.composer_id WHERE tc.track_id = ?1", [both], |r| r.get(0))
        .unwrap();
    assert_eq!(pair_id, None, "two ids for one name give it neither");
}

const JOSEPH_ID: &str = "55555555-5555-4555-8555-555555555555";

/// A movement of `work` credited to `composer`, with the composer's id when
/// the file gives one.
fn work_by(title: &str, work: &str, composer: &str, id: Option<&str>) -> Tags {
    let mut tags = tagged(title, work, &[composer]);
    tags.work = Some(work.into());
    tags.musicbrainz_composer_ids = id.map(|id| vec![id.to_string()]).unwrap_or_default();
    tags
}

/// Every composer a track names, by name.
fn composers_of(lib: &Library, track: i64) -> Vec<(i64, String)> {
    lib.connection()
        .prepare("SELECT c.id, c.name FROM track_composers tc JOIN composers c ON c.id = tc.composer_id WHERE tc.track_id = ?1 ORDER BY c.name")
        .unwrap()
        .query_map([track], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// The one composer a track names: its row, its name and its id.
fn identity_of(lib: &Library, track: i64) -> (i64, String, Option<String>) {
    lib.connection()
        .query_row(
            "SELECT c.id, c.name, c.mbid FROM track_composers tc JOIN composers c ON c.id = tc.composer_id WHERE tc.track_id = ?1",
            [track],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
}

/// Reads the files in the order given, or the other way round, and says
/// which track each file became.
fn read_all(lib: &Library, files: Vec<(&'static str, Tags)>, reversed: bool) -> std::collections::HashMap<&'static str, i64> {
    let source = lib.source_id("local", "default").unwrap();
    let mut files = files;
    if reversed {
        files.reverse();
    }
    files.into_iter().map(|(file, tags)| (file, read(lib, source, file, tags))).collect()
}

/// Joseph Haydn as his name, with his id and as the table's "Haydn"; his
/// brother Michael as his name and as "Haydn" with Michael's id.
fn haydn_files() -> Vec<(&'static str, Tags)> {
    vec![
        ("/m/haydn/j1.flac", work_by("Symphony", "Symphony No. 94", "Joseph Haydn", None)),
        ("/m/haydn/j2.flac", work_by("Quartet", "Quartet Op. 76", "Joseph Haydn", Some(JOSEPH_ID))),
        ("/m/haydn/m1.flac", work_by("Requiem", "Requiem in C minor", "Michael Haydn", Some(BROTHER_ID))),
        ("/m/haydn/m2.flac", work_by("Mass", "Missa sub titulo Sancti Francisci", "Haydn", Some(BROTHER_ID))),
        ("/m/haydn/j3.flac", work_by("Sonata", "Sonata No. 59", "Haydn", None)),
    ]
}

/// The father as "Johann Strauss" with his id; the son as "Johann Strauss
/// II" and as "Johann Strauss", both with the son's id.
fn strauss_files() -> Vec<(&'static str, Tags)> {
    vec![
        ("/m/strauss/march.flac", work_by("March", "Radetzky March", "Johann Strauss", Some(FATHER_ID))),
        ("/m/strauss/waltz.flac", work_by("Waltz", "The Blue Danube", "Johann Strauss II", Some(SON_ID))),
        ("/m/strauss/polka.flac", work_by("Polka", "Tritsch-Tratsch-Polka", "Johann Strauss", Some(SON_ID))),
    ]
}

const VAUGHAN_WILLIAMS_ID: &str = "66666666-6666-4666-8666-666666666666";
const MAHLER_ID: &str = "77777777-7777-4777-8777-777777777777";

/// The same tags on a record of the Classical genre family.
fn classical(mut tags: Tags) -> Tags {
    tags.genres = vec!["Classical".into()];
    tags
}

/// The same tags on a record of another genre.
fn genre(name: &str, mut tags: Tags) -> Tags {
    tags.genres = vec![name.into()];
    tags
}

/// What the scan runs when a batch wrote credits or genres.
fn rebuild(lib: &Library) {
    lib.rebuild_composers().unwrap();
}

/// Every composer: its name, its id and the files that credit it.
fn composer_shelf(lib: &Library, tracks: &std::collections::HashMap<&'static str, i64>) -> Vec<(String, Option<String>, Vec<&'static str>)> {
    let file_of: std::collections::HashMap<i64, &'static str> = tracks.iter().map(|(file, track)| (*track, *file)).collect();
    let rows: Vec<(i64, String, Option<String>)> = lib
        .connection()
        .prepare("SELECT id, name, mbid FROM composers")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut shelf: Vec<_> = rows
        .into_iter()
        .map(|(id, name, mbid)| {
            let mut files: Vec<&'static str> = lib
                .connection()
                .prepare("SELECT track_id FROM track_composers WHERE composer_id = ?1")
                .unwrap()
                .query_map([id], |r| r.get::<_, i64>(0))
                .unwrap()
                .filter_map(|track| file_of.get(&track.unwrap()).copied())
                .collect();
            files.sort_unstable();
            (name, mbid, files)
        })
        .filter(|(_, _, files)| !files.is_empty())
        .collect();
    shelf.sort();
    shelf
}

fn permutations(items: Vec<usize>) -> Vec<Vec<usize>> {
    if items.len() <= 1 {
        return vec![items];
    }
    let mut all = Vec::new();
    for (at, &first) in items.iter().enumerate() {
        let mut rest = items.clone();
        rest.remove(at);
        for mut tail in permutations(rest) {
            tail.insert(0, first);
            all.push(tail);
        }
    }
    all
}

/// Reads `files` in every order, each into a library of its own, and checks
/// every order ends with `expected`.
fn every_order_ends_with(files: Vec<(&'static str, Tags)>, expected: &[(&str, Option<&str>, &[&'static str])]) {
    let expected: Vec<(String, Option<String>, Vec<&'static str>)> =
        expected.iter().map(|(name, id, files)| (name.to_string(), id.map(str::to_string), files.to_vec())).collect();
    for order in permutations((0..files.len()).collect()) {
        let lib = Library::in_memory().unwrap();
        let ordered: Vec<(&'static str, Tags)> = order.iter().map(|at| files[*at].clone()).collect();
        let tracks = read_all(&lib, ordered, false);
        rebuild(&lib);
        assert_eq!(composer_shelf(&lib, &tracks), expected, "read in the order {order:?}");
    }
}

#[test]
fn a_song_credited_by_initials_stays_apart_from_the_symphonist() {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let symphony = read(&lib, source, "/m/rvw/01.flac", classical(work_by("Allegro", "A Sea Symphony", "Ralph Vaughan Williams", None)));
    let with_id = read(&lib, source, "/m/fantasia/01.flac", classical(work_by("Fantasia", "Fantasia on a Theme", "R. Williams", Some(VAUGHAN_WILLIAMS_ID))));
    let mut song = genre("Pop", tagged("Angels", "Life thru a Lens", &["R. Williams / G. Chambers"]));
    song.lyricists = vec!["R. Williams".into()];
    song.roles = vec![RoleCredit { role: "conductor", name: "Some Conductor".into() }];
    song.performers = vec!["Some Orchestra (orchestra)".into()];
    let song = read(&lib, source, "/m/pop/01.flac", song);
    rebuild(&lib);
    let writers = composers_of(&lib, song);
    let names: Vec<&str> = writers.iter().map(|(_, name)| name.as_str()).collect();
    assert_eq!(names, ["G. Chambers", "R. Williams"], "a song keeps its writers as written, whatever roles it credits");
    let symphonist = composer_of(&lib, symphony);
    assert_eq!(symphonist.1, "Ralph Vaughan Williams");
    let fantasia = identity_of(&lib, with_id);
    assert_eq!(fantasia.2.as_deref(), Some(VAUGHAN_WILLIAMS_ID));
    for (id, name) in &writers {
        assert_ne!(*id, symphonist.0, "{name} is not the symphony's composer");
        assert_ne!(*id, fantasia.0, "nor the one an id names");
    }
}

#[test]
fn a_soundtrack_with_a_work_and_a_choir_names_its_composers_as_written() {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let mut score = genre("Soundtrack", work_by("Main Theme", "Main Theme", "J. Adams; F. Martin; Weber", None));
    score.performers = vec!["Some Choir (choir vocals)".into()];
    let track = read(&lib, source, "/m/score/01.flac", score);
    rebuild(&lib);
    let names: Vec<String> = composers_of(&lib, track).into_iter().map(|(_, name)| name).collect();
    assert_eq!(names, ["F. Martin", "J. Adams", "Weber"], "neither a work nor a choir makes a record classical");
}

#[test]
fn haydn_ends_on_the_same_shelf_in_every_order() {
    let files: Vec<(&'static str, Tags)> = haydn_files().into_iter().map(|(file, tags)| (file, classical(tags))).collect();
    every_order_ends_with(files, &[
        ("Joseph Haydn", Some(JOSEPH_ID), &["/m/haydn/j1.flac", "/m/haydn/j2.flac", "/m/haydn/j3.flac"]),
        ("Michael Haydn", Some(BROTHER_ID), &["/m/haydn/m1.flac", "/m/haydn/m2.flac"]),
    ]);
}

#[test]
fn strauss_ends_on_the_same_shelf_in_every_order() {
    let mut files: Vec<(&'static str, Tags)> = strauss_files().into_iter().map(|(file, tags)| (file, classical(tags))).collect();
    files.push(("/m/strauss/galop.flac", classical(work_by("Galop", "Some galop", "Johann Strauss", None))));
    every_order_ends_with(files, &[
        ("Johann Strauss", Some(FATHER_ID), &["/m/strauss/galop.flac", "/m/strauss/march.flac"]),
        ("Johann Strauss II", Some(SON_ID), &["/m/strauss/polka.flac", "/m/strauss/waltz.flac"]),
    ]);
}

#[test]
fn bach_by_initials_is_bach_only_on_a_classical_record_in_every_order() {
    let files = vec![
        ("/m/mass/01.flac", classical(work_by("Kyrie", "Mass in B minor", "Johann Sebastian Bach", None))),
        ("/m/mass/02.flac", classical(work_by("Gloria", "Mass in B minor", "J.S. Bach", None))),
        ("/m/suites/01.flac", tagged("Prelude", "Cello Suites", &["J.S. Bach"])),
        ("/m/pop/bach.flac", genre("Pop", tagged("Air", "Hooked on Bach", &["Johann Sebastian Bach"]))),
    ];
    every_order_ends_with(files, &[
        ("J.S. Bach", None, &["/m/suites/01.flac"]),
        ("Johann Sebastian Bach", None, &["/m/mass/01.flac", "/m/mass/02.flac", "/m/pop/bach.flac"]),
    ]);
}

/// Every composer as the window sees it: name, id, key and switch.
fn composer_rows(lib: &Library) -> Vec<(String, Option<String>)> {
    let mut rows: Vec<(String, Option<String>)> = lib
        .connection()
        .prepare("SELECT name, mbid FROM composers")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    rows.sort();
    rows
}

#[test]
fn a_file_added_and_taken_away_leaves_the_composers_as_they_were() {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let waltz = read(&lib, source, "/m/w/1.flac", classical(work_by("Waltz", "The Blue Danube", "Johann Strauss II", Some(SON_ID))));
    let galop = read(&lib, source, "/m/w/2.flac", classical(work_by("Galop", "Some galop", "Johann Strauss", None)));
    rebuild(&lib);
    let before = (composer_rows(&lib), composer_of(&lib, waltz).1, composer_of(&lib, galop).1);
    assert_eq!((before.1.as_str(), before.2.as_str()), ("Johann Strauss II", "Johann Strauss"));

    let polka = read(&lib, source, "/m/w/3.flac", classical(work_by("Polka", "Tritsch-Tratsch-Polka", "Johann Strauss", Some(SON_ID))));
    rebuild(&lib);
    assert_eq!(composer_of(&lib, galop).1, "Johann Strauss II", "the son's spelling names the son while his file is here");
    lib.connection().execute("UPDATE tracks SET present = 0 WHERE id = ?1", [polka]).unwrap();
    rebuild(&lib);
    let after = (composer_rows(&lib), composer_of(&lib, waltz).1, composer_of(&lib, galop).1);
    assert_eq!(after, before, "and once it is gone, the spelling is nobody's again");
}

#[test]
fn rebuilding_twice_writes_nothing_the_second_time() {
    let lib = Library::in_memory().unwrap();
    let mut files: Vec<(&'static str, Tags)> = haydn_files().into_iter().chain(strauss_files()).map(|(file, tags)| (file, classical(tags))).collect();
    files.push(("/m/pop/bach.flac", genre("Pop", tagged("Air", "Hooked on Bach", &["J.S. Bach"]))));
    read_all(&lib, files, false);
    rebuild(&lib);
    let written = lib.connection().total_changes();
    rebuild(&lib);
    assert_eq!(lib.connection().total_changes(), written, "a rebuild over the same credits changes no row");
}

#[test]
fn the_best_spelling_wins_in_either_order() {
    for reversed in [false, true] {
        let lib = Library::in_memory().unwrap();
        let by_writer = |file: &'static str, name: &str| {
            let mut tags = genre("Rock", tagged("Song", file, &[name]));
            tags.musicbrainz_composer_ids = vec![FIRST_WRITER_ID.into()];
            (file, tags)
        };
        let files = vec![
            ("/m/k/1.flac", genre("Ambient", tagged("One", "Into the Trees", &["ZOE KEATING"]))),
            ("/m/k/2.flac", genre("Ambient", tagged("Two", "Into the Trees", &["Zoe\u{a0}Keating"]))),
            ("/m/k/3.flac", genre("Ambient", tagged("Three", "Into the Trees", &["Zoë Keating"]))),
            ("/m/k/4.flac", genre("Ambient", tagged("Four", "Into the Trees", &["Zoe Keating"]))),
            by_writer("/m/l/1.flac", "Lennon, John"),
            by_writer("/m/l/2.flac", "JOHN LENNON"),
            by_writer("/m/l/3.flac", "John Lennon"),
        ];
        let tracks = read_all(&lib, files, reversed);
        rebuild(&lib);
        let shelf: Vec<(String, usize)> = composer_shelf(&lib, &tracks).into_iter().map(|(name, _, files)| (name, files.len())).collect();
        assert_eq!(shelf, [("John Lennon".to_string(), 3), ("Zoë Keating".to_string(), 4)], "reversed: {reversed}");
    }
}

#[test]
fn one_id_with_several_spellings_is_one_person_named_as_the_table_names_him() {
    let lib = Library::in_memory().unwrap();
    let files = vec![
        ("/m/mahler/1.flac", classical(work_by("I", "Symphony No. 1", "G. Mahler", Some(MAHLER_ID)))),
        ("/m/mahler/2.flac", classical(work_by("II", "Symphony No. 2", "Mahler", Some(MAHLER_ID)))),
        ("/m/mahler/3.flac", classical(work_by("III", "Symphony No. 3", "Gustav Mahler", Some(MAHLER_ID)))),
    ];
    let tracks = read_all(&lib, files, false);
    rebuild(&lib);
    assert_eq!(
        composer_shelf(&lib, &tracks),
        [("Gustav Mahler".to_string(), Some(MAHLER_ID.to_string()), vec!["/m/mahler/1.flac", "/m/mahler/2.flac", "/m/mahler/3.flac"])]
    );
}

#[test]
fn two_ids_that_end_with_one_name_are_two_people_and_the_blacklist_hides_both() {
    for reversed in [false, true] {
        let lib = Library::in_memory().unwrap();
        let by = |file: &'static str, id: &str, kind: &str| {
            let mut tags = genre(kind, tagged("Theme", file, &["John Williams"]));
            tags.musicbrainz_composer_ids = vec![id.into()];
            (file, tags)
        };
        let files = vec![by("/m/film/01.flac", FIRST_WRITER_ID, "Soundtrack"), by("/m/guitar/01.flac", SECOND_WRITER_ID, "Jazz")];
        let tracks = read_all(&lib, files, reversed);
        rebuild(&lib);
        let film = identity_of(&lib, tracks["/m/film/01.flac"]);
        let guitar = identity_of(&lib, tracks["/m/guitar/01.flac"]);
        assert_ne!(film.0, guitar.0, "two ids are two people");
        assert_eq!(film.1, "John Williams (4d5447d7)", "reversed: {reversed}");
        assert_eq!(guitar.1, "John Williams (ba550d0e)", "reversed: {reversed}");

        let entry = crate::store::blacklist::BlacklistEntry {
            kind: crate::store::blacklist::BlacklistKind::Artist,
            key: "John Williams".into(),
            name: "John Williams".into(),
            artist: String::new(),
            artwork: String::new(),
            origin: String::new(),
            added_at: 1,
        };
        lib.blacklist_add(&entry).unwrap();
        lib.refresh_blacklist(&[]).unwrap();
        let ids = [tracks["/m/film/01.flac"], tracks["/m/guitar/01.flac"]];
        assert_eq!(lib.blacklist_hidden_tracks(&ids).unwrap().len(), 2, "the spelling on the list hides both");
    }
}

#[test]
fn a_lyricist_does_not_make_a_record_classical() {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let mut song = genre("Pop", tagged("Song", "Songs", &["G. Mahler"]));
    song.lyricists = vec!["Somebody".into()];
    let track = read(&lib, source, "/m/pop/song.flac", song);
    rebuild(&lib);
    assert_eq!(composer_of(&lib, track).1, "G. Mahler");
}

/// The record's composers as the album page reads them.
fn record_composers(lib: &Library, track: i64) -> Vec<(i64, String)> {
    lib.connection()
        .prepare(
            "SELECT c.id, c.name FROM album_composers ac JOIN composers c ON c.id = ac.composer_id
              WHERE ac.album_id = (SELECT album_id FROM tracks WHERE id = ?1) ORDER BY ac.ordering",
        )
        .unwrap()
        .query_map([track], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn an_album_composer_follows_the_same_rule_and_outlasts_a_rebuild() {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let mut mass = classical(work_by("Kyrie", "Mass in B minor", "Johann Sebastian Bach", None));
    mass.album_composers = vec!["J.S. Bach".into()];
    let mass = read(&lib, source, "/m/mass/01.flac", mass);
    let mut pop = genre("Pop", tagged("Air", "Hooked on Bach", &["Somebody"]));
    pop.album_composers = vec!["J.S. Bach".into()];
    let pop = read(&lib, source, "/m/pop/air.flac", pop);
    for _ in 0..2 {
        rebuild(&lib);
        assert_eq!(record_composers(&lib, mass), [composer_of(&lib, mass)], "the record's composer is the track's person");
        let names: Vec<String> = record_composers(&lib, pop).into_iter().map(|(_, name)| name).collect();
        assert_eq!(names, ["J.S. Bach"], "on a record of another genre, as written");
    }
}

#[test]
fn a_record_whose_genre_turns_classical_names_its_composer_the_classical_way_without_a_read() {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let track = read(&lib, source, "/m/mahler/adagietto.flac", genre("Pop", tagged("Adagietto", "Symphony No. 5", &["G. Mahler"])));
    rebuild(&lib);
    assert_eq!(composer_of(&lib, track).1, "G. Mahler");
    let read_flag = |lib: &Library| -> i64 {
        lib.connection().query_row("SELECT release_evidence_read FROM tracks WHERE id = ?1", [track], |r| r.get(0)).unwrap()
    };
    let before = read_flag(&lib);
    lib.set_track_genres(track, &["Classical".to_string()]).unwrap();
    rebuild(&lib);
    assert_eq!(composer_of(&lib, track).1, "Gustav Mahler");
    assert_eq!(read_flag(&lib), before, "and its file is not read again for it");
}

/// A library shaped like the owner's V66 one: no composer ids, nobody filed
/// by initials, and a row spelled otherwise than its file.
#[test]
fn a_v66_library_like_the_owner_s_ends_where_a_new_library_does_with_and_without_a_read() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("library.db");
    let db = rusqlite::Connection::open(&path).unwrap();
    crate::schema::apply_pragmas(&db).unwrap();
    crate::schema::stop_at(&db, 66);
    db.execute_batch(
        "INSERT INTO sources(id, provider, instance) VALUES(1, 'local', 'default');
         INSERT INTO roots(id, source_id, path) VALUES(1, 1, '/m');
         INSERT INTO albums(id, title, album_artist, folder) VALUES(1, 'A Sea Symphony', 'Performer', '/m/rvw'),
             (2, 'New World', 'Performer', '/m/dvorak'), (3, 'Life thru a Lens', 'Performer', '/m/pop');
         INSERT INTO composers(id, name) VALUES(1, 'Ralph Vaughan Williams'), (2, 'Antonin Dvorak'), (3, 'R. Williams');
         INSERT INTO works(id, title, sort_title, work_key) VALUES(1, 'A Sea Symphony', 'a sea symphony', 'a sea symphony');
         INSERT INTO tracks(id, source_id, external_id, title, album_id, work, credit_roles, release_evidence_read, added_at)
             VALUES(1, 1, '/m/rvw/01.flac', 'Allegro', 1, 'A Sea Symphony', '', 1, 1),
                   (2, 1, '/m/dvorak/01.flac', 'Largo', 2, '', '', 1, 1),
                   (3, 1, '/m/pop/01.flac', 'Angels', 3, '', '', 1, 1);
         INSERT INTO track_works(track_id, root_work_id, source) VALUES(1, 1, 'tag');
         INSERT INTO genres(id, name) VALUES(1, 'Classical'), (2, 'Pop');
         INSERT INTO track_genres(track_id, genre_id) VALUES(1, 1), (2, 1), (3, 2);
         INSERT INTO track_composers(track_id, composer_id) VALUES(1, 1), (2, 2), (3, 3);
         INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at) VALUES
             (1, '/m/rvw/01.flac', 1, 1, 1, 1), (1, '/m/dvorak/01.flac', 1, 1, 2, 1), (1, '/m/pop/01.flac', 1, 1, 3, 1);",
    )
    .unwrap();
    drop(db);
    crate::schema::upgrade::run(&path, &mut |_| {}, &crate::schema::upgrade::Stop::default()).unwrap();

    let files = || {
        vec![
            ("/m/rvw/01.flac", classical(work_by("Allegro", "A Sea Symphony", "Ralph Vaughan Williams", None))),
            ("/m/dvorak/01.flac", classical(tagged("Largo", "New World", &["Antonín Dvořák"]))),
            ("/m/pop/01.flac", genre("Pop", tagged("Angels", "Life thru a Lens", &["R. Williams"]))),
        ]
    };
    let fresh = Library::in_memory().unwrap();
    let read_new = read_all(&fresh, files(), false);
    rebuild(&fresh);
    let expected = composer_shelf(&fresh, &read_new);

    let upgraded = Library::open(&path).unwrap();
    let marked: i64 = upgraded.connection().query_row("SELECT count(*) FROM tracks WHERE release_evidence_read = 0", [], |r| r.get(0)).unwrap();
    assert_eq!(marked, 0, "no file waits for a read to know its composer");
    let as_upgraded: std::collections::HashMap<&'static str, i64> =
        [("/m/rvw/01.flac", 1), ("/m/dvorak/01.flac", 2), ("/m/pop/01.flac", 3)].into_iter().collect();
    assert_eq!(composer_shelf(&upgraded, &as_upgraded), expected, "the upgrade alone ends where a new library does");
    let read_again = read_all(&upgraded, files(), false);
    rebuild(&upgraded);
    assert_eq!(composer_shelf(&upgraded, &read_again), expected, "and so does a read of every file");
}
