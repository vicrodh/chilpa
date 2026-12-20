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

/// The movement keys a FLAC file stores, sorted.
fn movement_keys(path: &Path) -> Vec<(String, String)> {
    let mut keys: Vec<_> = comments(path).into_iter().filter(|(key, _)| key.starts_with("MOVEMENT")).collect();
    keys.sort();
    keys
}

fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect()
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
fn a_standard_vorbis_movement_stays_standard_after_edits() {
    let dir = folder("standard-movement");
    let Some(path) = support::silence(&dir, "track", "flac", "flac") else { return };
    set_comments(&path, &[("TITLE", "Track"), ("MOVEMENTNAME", "Allegro"), ("MOVEMENT", "1"), ("MOVEMENTTOTAL", "4")]);
    let before = snapshot(&path).unwrap();
    assert_eq!((before.movement.as_deref(), before.movement_number, before.movement_total), (Some("Allegro"), Some(1), Some(4)));

    let mut name = FileChanges::none(path.clone());
    name.movement = Change::Set("Adagio".into());
    write(name, Options::default());
    assert_eq!(movement_keys(&path), pairs(&[("MOVEMENT", "1"), ("MOVEMENTNAME", "Adagio"), ("MOVEMENTTOTAL", "4")]));

    let mut number = FileChanges::none(path.clone());
    number.movement_number = Change::Set(2);
    write(number, Options::default());
    assert_eq!(movement_keys(&path), pairs(&[("MOVEMENT", "2"), ("MOVEMENTNAME", "Adagio"), ("MOVEMENTTOTAL", "4")]));

    let said = snapshot(&path).unwrap();
    assert_eq!((said.movement.as_deref(), said.movement_number, said.movement_total), (Some("Adagio"), Some(2), Some(4)));
    let scanned = chilpa_tags::read(&path).unwrap().tags;
    assert_eq!((scanned.movement.as_deref(), scanned.movement_number, scanned.movement_total), (Some("Adagio"), Some(2), Some(4)));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_movement_written_under_the_swapped_keys_reads_right_and_is_rewritten_standard() {
    let dir = folder("swapped-movement");
    let Some(path) = support::silence(&dir, "track", "flac", "flac") else { return };
    // The name under MOVEMENT and the number under MOVEMENTNUMBER, over a
    // numeric MOVEMENT that was already there.
    set_comments(&path, &[("TITLE", "Track"), ("MOVEMENT", "1"), ("MOVEMENT", "Adagio"), ("MOVEMENTNUMBER", "2"), ("MOVEMENTTOTAL", "4")]);
    let said = snapshot(&path).unwrap();
    assert_eq!((said.movement.as_deref(), said.movement_number, said.movement_total), (Some("Adagio"), Some(2), Some(4)));
    let scanned = chilpa_tags::read(&path).unwrap().tags;
    assert_eq!((scanned.movement.as_deref(), scanned.movement_number), (Some("Adagio"), Some(2)));

    let mut total = FileChanges::none(path.clone());
    total.movement_total = Change::Set(5);
    write(total, Options::default());
    assert_eq!(movement_keys(&path), pairs(&[("MOVEMENT", "2"), ("MOVEMENTNAME", "Adagio"), ("MOVEMENTTOTAL", "5")]));

    // Without the leftover number.
    let Some(plain) = support::silence(&dir, "plain", "flac", "flac") else { return };
    set_comments(&plain, &[("MOVEMENT", "Scherzo"), ("MOVEMENTNUMBER", "3")]);
    let said = snapshot(&plain).unwrap();
    assert_eq!((said.movement.as_deref(), said.movement_number), (Some("Scherzo"), Some(3)));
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
