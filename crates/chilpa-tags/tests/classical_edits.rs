//! Edits to classical fields that must leave the rest of the file as it was.
//!
//! The FLAC and M4A files are silence made with ffmpeg; the MP3 is made by
//! hand. Nothing plays.

use chilpa_tags::edit::{snapshot, stage, Change, Cover, FileChanges, Options};
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::flac::FlacFile;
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

/// Replaces a FLAC file's comments with these, in this order.
fn set_comments(path: &Path, items: &[(&str, &str)]) {
    let mut file = FlacFile::read_from(&mut std::fs::File::open(path).unwrap(), Default::default()).unwrap();
    let mut comments = file.remove_vorbis_comments().unwrap_or_default();
    drop(comments.take_items());
    for (key, value) in items {
        comments.push(key.to_string(), value.to_string());
    }
    file.set_vorbis_comments(comments);
    file.save_to_path(path, WriteOptions::default()).unwrap();
}

/// A FLAC file's comments as stored, keys in capitals.
fn comments(path: &Path) -> Vec<(String, String)> {
    let file = FlacFile::read_from(&mut std::fs::File::open(path).unwrap(), Default::default()).unwrap();
    file.vorbis_comments()
        .map(|comments| comments.items().map(|(key, value)| (key.to_ascii_uppercase(), value.to_string())).collect())
        .unwrap_or_default()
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

#[test]
fn editing_conductors_keeps_the_artist_order() {
    let dir = folder("artist-order");
    let Some(path) = support::silence(&dir, "track", "flac", "flac") else { return };
    set_comments(&path, &[("ARTIST", "First Artist"), ("ARTIST", "Second Artist"), ("TITLE", "Track"), ("CONDUCTOR", "Old Conductor")]);

    let mut changes = FileChanges::none(path.clone());
    changes.conductors = Change::Set(vec!["New Conductor".into()]);
    write(changes, Options::default());

    let stored = comments(&path);
    let artists: Vec<&str> = stored.iter().filter(|(key, _)| key == "ARTIST").map(|(_, value)| value.as_str()).collect();
    assert_eq!(artists, ["First Artist", "Second Artist"]);
    let said = snapshot(&path).unwrap();
    assert_eq!(said.artist_credit, ["First Artist", "Second Artist"]);
    assert_eq!(said.conductors, ["New Conductor"]);
    let _ = std::fs::remove_dir_all(dir);
}
