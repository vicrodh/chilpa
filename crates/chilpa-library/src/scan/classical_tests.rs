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

fn symphony(lib: &Library, source: i64) -> i64 {
    read(lib, source, "/m/rvw/01.flac", work_by("Allegro", "A Sea Symphony", "Ralph Vaughan Williams", None))
}

#[test]
fn a_song_with_a_lyricist_keeps_its_writers_as_written() {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let classical = symphony(&lib, source);
    let mut credited = tagged("Angels", "Life thru a Lens", &["R. Williams / G. Chambers"]);
    credited.lyricists = vec!["R. Williams".into()];
    let song = read(&lib, source, "/m/pop/01.flac", credited);
    let writers: Vec<String> = composers_of(&lib, song).into_iter().map(|(_, name)| name).collect();
    assert_eq!(writers, ["G. Chambers", "R. Williams"], "a lyricist does not make a song classical");
    let plain = read(&lib, source, "/m/pop/02.flac", tagged("Rock DJ", "Sing When You're Winning", &["R. Williams"]));
    let writer = composer_of(&lib, plain);
    assert_eq!(writer.1, "R. Williams");
    assert_ne!(writer.0, composer_of(&lib, classical).0, "and a song read after it does not reach the symphony's composer either");
    assert_eq!(composer_of(&lib, classical).1, "Ralph Vaughan Williams");
}

#[test]
fn williams_r_on_a_song_is_not_vaughan_williams() {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let classical = symphony(&lib, source);
    let mut credited = tagged("Feel", "Escapology", &["Williams, R."]);
    credited.performers = vec!["Robbie Williams (vocals)".into()];
    let song = read(&lib, source, "/m/pop/feel.flac", credited);
    let writer = composer_of(&lib, song);
    assert_eq!(writer.1, "Williams, R.", "performers do not make a song classical");
    assert_ne!(writer.0, composer_of(&lib, classical).0);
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

fn haydn_read(reversed: bool) {
    let lib = Library::in_memory().unwrap();
    let tracks = read_all(&lib, haydn_files(), reversed);
    let of = |file: &str| identity_of(&lib, tracks[file]);
    let joseph = of("/m/haydn/j1.flac");
    assert_eq!((joseph.1.as_str(), joseph.2.as_deref()), ("Joseph Haydn", Some(JOSEPH_ID)));
    assert_eq!(of("/m/haydn/j2.flac"), joseph, "his id names him");
    assert_eq!(of("/m/haydn/j3.flac"), joseph, "\"Haydn\" with no id is the table's Haydn");
    let michael = of("/m/haydn/m1.flac");
    assert_eq!((michael.1.as_str(), michael.2.as_deref()), ("Michael Haydn", Some(BROTHER_ID)));
    assert_eq!(of("/m/haydn/m2.flac"), michael, "\"Haydn\" with Michael's id is Michael");
    assert_eq!(unlinked_composers(&lib), 0);
}

#[test]
fn haydn_read_joseph_first() {
    haydn_read(false);
}

#[test]
fn haydn_read_michael_s_id_first() {
    haydn_read(true);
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

fn strauss_read(reversed: bool) {
    let lib = Library::in_memory().unwrap();
    let tracks = read_all(&lib, strauss_files(), reversed);
    let of = |file: &str| identity_of(&lib, tracks[file]);
    let father = of("/m/strauss/march.flac");
    assert_eq!((father.1.as_str(), father.2.as_deref()), ("Johann Strauss", Some(FATHER_ID)));
    let son = of("/m/strauss/waltz.flac");
    assert_eq!((son.1.as_str(), son.2.as_deref()), ("Johann Strauss II", Some(SON_ID)));
    assert_eq!(of("/m/strauss/polka.flac"), son, "the son's id names the son");
    assert_eq!(unlinked_composers(&lib), 0);
}

#[test]
fn strauss_read_the_father_first() {
    strauss_read(false);
}

#[test]
fn strauss_read_the_son_s_concert_first() {
    strauss_read(true);
}

/// Bach by his name with a work, by his initials without one, and by his
/// initials with one.
fn bach_files() -> Vec<(&'static str, Tags)> {
    vec![
        ("/m/mass/01.flac", work_by("Kyrie", "Mass in B minor", "Johann Sebastian Bach", None)),
        ("/m/suites/01.flac", tagged("Prelude", "Cello Suites", &["J.S. Bach"])),
        ("/m/mass/02.flac", work_by("Gloria", "Mass in B minor", "J.S. Bach", None)),
    ]
}

fn bach_read(reversed: bool) {
    let lib = Library::in_memory().unwrap();
    let tracks = read_all(&lib, bach_files(), reversed);
    let of = |file: &str| composer_of(&lib, tracks[file]);
    let bach = of("/m/mass/01.flac");
    assert_eq!(bach.1, "Johann Sebastian Bach");
    assert_eq!(of("/m/mass/02.flac"), bach, "initials on a file with a work are the table's");
    let suite = of("/m/suites/01.flac");
    assert_eq!(suite.1, "J.S. Bach", "a file with no work keeps the name as written");
    assert_ne!(suite.0, bach.0);
    assert_eq!(unlinked_composers(&lib), 0);
}

#[test]
fn bach_read_the_full_name_first() {
    bach_read(false);
}

#[test]
fn bach_read_the_initials_first() {
    bach_read(true);
}
