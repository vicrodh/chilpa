//! How long each format says it lasts, to the millisecond, before and after
//! its tags are written.
//!
//! A collection knows a file of this computer by its length. If a new
//! version of the tag library rounds another way, every file of that format
//! that is read again stops being the one that was added. Whoever changes a
//! number here also writes the lengths that collections keep
//! (`mixtape_items.members`) again, for the files whose size and date are
//! the same.
//!
//! The files are silence of 14,935 samples at 44.1 kHz, or 2,709 at 8 kHz for
//! WAV and AIFF: 338.6 ms, so that cutting and rounding differ. The raw AAC is
//! noise, for its length is told by how many bytes it has. They are kept
//! and not made here, for another encoder would pad them its own way. DSF and
//! DFF, read by this crate, have theirs in `dsf.rs` and `dff.rs`.

use chilpa_tags::edit::{stage, Change, Cover, FileChanges, Options};
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::{Accessor, Tag, TagType};
use std::path::{Path, PathBuf};

mod support;

const LENGTHS: &[(&str, u128)] = &[
    ("flac.flac", 338),
    ("cbr.mp3", 392),
    ("vbr.mp3", 392),
    ("aac.m4a", 362),
    ("alac.m4a", 339),
    ("vorbis.ogg", 339),
    ("opus.opus", 339),
    ("pcm.wav", 339),
    ("pcm.aiff", 338),
];

fn copied(dir: &Path, name: &str) -> PathBuf {
    let copy = dir.join(name);
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lengths").join(name), &copy).unwrap();
    copy
}

fn length(path: &Path) -> u128 { chilpa_tags::read(path).unwrap().duration.as_millis() }

#[test]
fn a_format_lasts_the_same_before_and_after_a_tag() {
    let dir = tempfile::tempdir().unwrap();
    let lengths: Vec<(&str, u128, u128)> = LENGTHS.iter().map(|(name, _)| {
        let path = copied(dir.path(), name);
        let before = length(&path);
        let mut change = FileChanges::none(path.clone());
        change.title = Change::Set("A title".into());
        change.artist_credit = Change::Set("Somebody".into());
        // Larger than the padding of any of them: what follows the tag moves.
        let bytes = support::PNG_PIXEL.iter().copied().chain((0..300_000u32).map(|n| (n % 251) as u8)).collect();
        change.cover = Change::Set(Cover { bytes, mime: "image/png" });
        stage(&[change], Options::default(), &mut |_, _| {}).unwrap().commit().unwrap();
        assert_eq!(chilpa_tags::read(&path).unwrap().tags.title.as_deref(), Some("A title"), "{name}");
        (*name, before, length(&path))
    }).collect();
    let pinned: Vec<(&str, u128, u128)> = LENGTHS.iter().map(|(name, ms)| (*name, *ms, *ms)).collect();
    assert_eq!(lengths, pinned);
}

/// The tag's own header is counted as audio, so a collection dims it once.
#[test]
fn a_raw_aac_lasts_a_millisecond_more_with_its_first_tag() {
    let dir = tempfile::tempdir().unwrap();
    let path = copied(dir.path(), "adts.aac");
    let mut lengths = vec![length(&path)];
    for title in ["A title", "Another title, a longer one"] {
        let mut file = lofty::read_from_path(&path).unwrap();
        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_title(title.into());
        file.insert_tag(tag);
        file.save_to_path(&path, WriteOptions::default()).unwrap();
        lengths.push(length(&path));
    }
    assert_eq!(lengths, [385, 386, 386]);
}
