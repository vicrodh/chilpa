//! Edits to classical fields that must leave the rest of the file as it was.
//!
//! The FLAC and M4A files are silence made with ffmpeg; the MP3 is made by
//! hand. Nothing plays.

use chilpa_tags::edit::{snapshot, stage, Change, Cover, FileChanges, Options};
use lofty::file::TaggedFileExt;
use std::path::{Path, PathBuf};

mod support;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("chilpa-classical-edits-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(changes: FileChanges, options: Options) {
    stage(&[changes], options, &mut |_, _| {}).expect("stage").commit().expect("commit");
}

/// The bytes of every picture in the file's canonical tag, in order.
fn pictures(path: &Path) -> Vec<Vec<u8>> {
    let file = lofty::read_from_path(path).unwrap();
    file.primary_tag().map(|tag| tag.pictures().iter().map(|picture| picture.data().to_vec()).collect()).unwrap_or_default()
}

#[test]
fn an_m4a_keeps_its_cover_when_a_classical_field_changes() {
    let dir = folder("m4a-cover");
    let Some(path) = support::silence(&dir, "track", "m4a", "aac") else { return };
    let mut seed = FileChanges::none(path.clone());
    seed.cover = Change::Set(Cover { bytes: support::PNG_PIXEL.to_vec(), mime: "image/png" });
    write(seed, Options::default());
    assert_eq!(pictures(&path), [support::PNG_PIXEL.to_vec()], "the cover is there before the edit");

    let mut changes = FileChanges::none(path.clone());
    changes.movement = Change::Set("Allegro".into());
    changes.conductors = Change::Set(vec!["A Conductor".into()]);
    write(changes, Options::default());
    assert_eq!(pictures(&path), [support::PNG_PIXEL.to_vec()], "a classical edit keeps the cover");
    let said = snapshot(&path).unwrap();
    assert_eq!(said.movement.as_deref(), Some("Allegro"));
    assert_eq!(said.conductors, ["A Conductor"]);
    let _ = std::fs::remove_dir_all(dir);
}
