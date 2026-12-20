//! What a read leaves of a file's works, roles and composers, through the
//! same `save_track` a scan and a metadata write use.

use super::save_track;
use crate::store::Library;
use chilpa_tags::{FileInfo, RoleCredit, Tags};
use std::path::Path;
use std::time::Duration;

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
