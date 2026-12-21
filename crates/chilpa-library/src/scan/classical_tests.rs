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
fn one_spelling_links_to_one_composer_whether_or_not_its_file_names_a_work() {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let mut full = tagged("Kyrie", "Mass", &["Johann Sebastian Bach"]);
    full.work = Some("Mass in B minor".into());
    read(&lib, source, "/m/mass/01.flac", full);
    let mut initials = tagged("Gloria", "Mass", &["J.S. Bach"]);
    initials.work = Some("Mass in B minor".into());
    let with_work = read(&lib, source, "/m/mass/02.flac", initials);
    let without_work = read(&lib, source, "/m/suites/01.flac", tagged("Prelude", "Suites", &["J.S. Bach"]));
    assert_eq!(composer_of(&lib, with_work).0, composer_of(&lib, without_work).0, "the same name, the same composer");
    assert_eq!(unlinked_composers(&lib), 0, "no composer is left without a track");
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

#[test]
fn initials_on_a_song_stay_the_song_writers_own() {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    for (n, (full, initials)) in [("Ralph Vaughan Williams", "R. Williams"), ("John Adams", "J. Adams"), ("Frank Martin", "F. Martin")].into_iter().enumerate() {
        let mut work = tagged("Movement", "Works", &[full]);
        work.work = Some(format!("Work {n}"));
        let classical = read(&lib, source, &format!("/m/works/{n}.flac"), work);
        let song = read(&lib, source, &format!("/m/songs/{n}.flac"), tagged("Song", "Songs", &[initials]));
        let (by_work, by_song) = (composer_of(&lib, classical), composer_of(&lib, song));
        assert_ne!(by_work.0, by_song.0, "{initials} on a song is not {full}");
        assert_eq!(by_song.1, initials);
    }
}

#[test]
fn a_composer_id_names_its_composer_before_the_spelling_does() {
    let lib = Library::in_memory().unwrap();
    let source = lib.source_id("local", "default").unwrap();
    let classical = |title: &str, file: &str, composer: &str, id: Option<&str>| {
        let mut tags = tagged(title, "Concert", &[composer]);
        tags.work = Some(title.into());
        tags.musicbrainz_composer_ids = id.map(|id| vec![id.to_string()]).unwrap_or_default();
        read(&lib, source, file, tags)
    };
    classical("March", "/m/a/01.flac", "Johann Strauss", Some(FATHER_ID));
    let son = classical("Waltz", "/m/a/02.flac", "Johann Strauss II", Some(SON_ID));
    let concert = classical("Polka", "/m/b/01.flac", "Johann Strauss", Some(SON_ID));
    assert_eq!(composer_of(&lib, concert).0, composer_of(&lib, son).0, "the son's id names the son");
    classical("Symphony", "/m/c/01.flac", "Joseph Haydn", None);
    let brother = classical("Requiem", "/m/c/02.flac", "Michael Haydn", Some(BROTHER_ID));
    let credited = classical("Mass", "/m/c/03.flac", "Haydn", Some(BROTHER_ID));
    assert_eq!(composer_of(&lib, credited).0, composer_of(&lib, brother).0, "the brother's id names the brother");
}
