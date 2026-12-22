//! Edits to classical fields that must leave the rest of the file as it was.
//!
//! The FLAC, Ogg Vorbis, Opus and M4A files are silence made with ffmpeg;
//! the MP3 is made by hand. Nothing plays.

use chilpa_tags::edit::{snapshot, stage, Change, Cover, FileChanges, Id3Version, Options};
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::flac::FlacFile;
use lofty::id3::v2::{Frame, FrameId, Id3v2Tag, KeyValueFrame, TextInformationFrame};
use lofty::mpeg::MpegFile;
use lofty::ogg::tag::VorbisComments;
use lofty::ogg::{OpusFile, VorbisFile};
use lofty::tag::{Accessor, TagExt};
use lofty::TextEncoding;
use std::borrow::Cow;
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

/// A write that may be refused, with the refusal as text.
fn try_write(changes: FileChanges) -> Result<(), String> {
    let staged = stage(&[changes], Options::default(), &mut |_, _| {}).map_err(|error| format!("{error:?}"))?;
    staged.commit().map(|_| ()).map_err(|error| format!("{error:?}"))
}

/// The containers that keep Vorbis comments, with ffmpeg's encoder for each.
const VORBIS_KINDS: [(&str, &str); 3] = [("flac", "flac"), ("ogg", "libvorbis"), ("opus", "libopus")];

/// The bytes of every picture in the file's canonical tag, in order.
fn pictures(path: &Path) -> Vec<Vec<u8>> {
    let file = lofty::read_from_path(path).unwrap();
    file.primary_tag().map(|tag| tag.pictures().iter().map(|picture| picture.data().to_vec()).collect()).unwrap_or_default()
}

fn extension(path: &Path) -> &str {
    path.extension().and_then(|extension| extension.to_str()).unwrap_or_default()
}

/// Replaces a FLAC, Ogg Vorbis or Opus file's comments with these, in this
/// order.
fn set_comments(path: &Path, items: &[(&str, &str)]) {
    let fill = |comments: &mut VorbisComments| {
        drop(comments.take_items());
        for (key, value) in items {
            comments.push(key.to_string(), value.to_string());
        }
    };
    if extension(path) == "ogg" {
        let mut file = VorbisFile::read_from(&mut std::fs::File::open(path).unwrap(), Default::default()).unwrap();
        fill(file.vorbis_comments_mut());
        file.save_to_path(path, WriteOptions::default()).unwrap();
        return;
    }
    if extension(path) == "opus" {
        let mut file = OpusFile::read_from(&mut std::fs::File::open(path).unwrap(), Default::default()).unwrap();
        fill(file.vorbis_comments_mut());
        file.save_to_path(path, WriteOptions::default()).unwrap();
        return;
    }
    let mut file = FlacFile::read_from(&mut std::fs::File::open(path).unwrap(), Default::default()).unwrap();
    let mut comments = file.remove_vorbis_comments().unwrap_or_default();
    fill(&mut comments);
    file.set_vorbis_comments(comments);
    file.save_to_path(path, WriteOptions::default()).unwrap();
}

/// A FLAC, Ogg Vorbis or Opus file's comments as stored, keys in capitals.
fn comments(path: &Path) -> Vec<(String, String)> {
    let listed = |comments: &VorbisComments| -> Vec<(String, String)> {
        comments.items().map(|(key, value)| (key.to_ascii_uppercase(), value.to_string())).collect()
    };
    if extension(path) == "ogg" {
        let file = VorbisFile::read_from(&mut std::fs::File::open(path).unwrap(), Default::default()).unwrap();
        return listed(file.vorbis_comments());
    }
    if extension(path) == "opus" {
        let file = OpusFile::read_from(&mut std::fs::File::open(path).unwrap(), Default::default()).unwrap();
        return listed(file.vorbis_comments());
    }
    let file = FlacFile::read_from(&mut std::fs::File::open(path).unwrap(), Default::default()).unwrap();
    file.vorbis_comments().map(listed).unwrap_or_default()
}

/// The movement keys a file stores, PART and MVIN with them, in the order
/// it stores them: a rewrite stays where the comment was. Each write puts
/// the keys lofty maps, such as MOVEMENT and MOVEMENTNAME, after the ones
/// it does not, such as MOVEMENTNUMBER (lofty `ogg/tag.rs:544-585` and
/// `:675`).
fn movement_keys(path: &Path) -> Vec<(String, String)> {
    comments(path).into_iter().filter(|(key, _)| key.starts_with("MOVEMENT") || key == "PART" || key == "MVIN").collect()
}

/// Runs each edit and checks the movement keys after it. What goes wrong is
/// told in `wrong`, and the rest of the steps are skipped.
fn steps(path: &Path, what: &str, edits: Vec<(FileChanges, Vec<(String, String)>)>, wrong: &mut Vec<String>) {
    for (step, (changes, expected)) in edits.into_iter().enumerate() {
        if let Err(error) = try_write(changes) {
            wrong.push(format!("{what}, step {step}: {error}"));
            return;
        }
        let stored = movement_keys(path);
        if stored != expected {
            wrong.push(format!("{what}, step {step}: {stored:?}"));
            return;
        }
    }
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
    for (extension, codec) in VORBIS_KINDS {
        let Some(path) = support::silence(&dir, "track", extension, codec) else { continue };
        set_comments(&path, &[("TITLE", "Track"), ("MOVEMENTNAME", "Allegro"), ("MOVEMENT", "1"), ("MOVEMENTTOTAL", "4")]);
        let before = snapshot(&path).unwrap();
        assert_eq!((before.movement.as_deref(), before.movement_number, before.movement_total), (Some("Allegro"), Some(1), Some(4)), "{extension}");

        let mut name = FileChanges::none(path.clone());
        name.movement = Change::Set("Adagio".into());
        write(name, Options::default());
        assert_eq!(movement_keys(&path), pairs(&[("MOVEMENTNAME", "Adagio"), ("MOVEMENT", "1"), ("MOVEMENTTOTAL", "4")]), "{extension}");

        let mut number = FileChanges::none(path.clone());
        number.movement_number = Change::Set(2);
        write(number, Options::default());
        assert_eq!(movement_keys(&path), pairs(&[("MOVEMENTNAME", "Adagio"), ("MOVEMENT", "2"), ("MOVEMENTTOTAL", "4")]), "{extension}");

        let said = snapshot(&path).unwrap();
        assert_eq!((said.movement.as_deref(), said.movement_number, said.movement_total), (Some("Adagio"), Some(2), Some(4)), "{extension}");
        let scanned = chilpa_tags::read(&path).unwrap().tags;
        assert_eq!(
            (scanned.movement.as_deref(), scanned.movement_number, scanned.movement_total),
            (Some("Adagio"), Some(2), Some(4)),
            "{extension}"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_movement_written_under_the_swapped_keys_reads_right_and_moves_when_its_name_changes() {
    let dir = folder("swapped-movement");
    for (extension, codec) in VORBIS_KINDS {
        let Some(path) = support::silence(&dir, "track", extension, codec) else { continue };
        // The name under MOVEMENT and the number under MOVEMENTNUMBER, over a
        // numeric MOVEMENT that was already there.
        set_comments(&path, &[("TITLE", "Track"), ("MOVEMENT", "1"), ("MOVEMENT", "Adagio"), ("MOVEMENTNUMBER", "2"), ("MOVEMENTTOTAL", "4")]);
        let said = snapshot(&path).unwrap();
        assert_eq!((said.movement.as_deref(), said.movement_number, said.movement_total), (Some("Adagio"), Some(2), Some(4)), "{extension}");
        let scanned = chilpa_tags::read(&path).unwrap().tags;
        assert_eq!((scanned.movement.as_deref(), scanned.movement_number), (Some("Adagio"), Some(2)), "{extension}");

        // A total edit leaves the rest as it was.
        let mut total = FileChanges::none(path.clone());
        total.movement_total = Change::Set(5);
        write(total, Options::default());
        assert_eq!(
            movement_keys(&path),
            pairs(&[("MOVEMENTNUMBER", "2"), ("MOVEMENT", "1"), ("MOVEMENT", "Adagio"), ("MOVEMENTTOTAL", "5")]),
            "{extension}"
        );

        // A name edit moves the name to MOVEMENTNAME, in its place. The number
        // that showed, 2, goes where the reader now looks: the numeric MOVEMENT.
        let mut name = FileChanges::none(path.clone());
        name.movement = Change::Set("Andante".into());
        write(name, Options::default());
        assert_eq!(
            movement_keys(&path),
            pairs(&[("MOVEMENTNUMBER", "2"), ("MOVEMENT", "2"), ("MOVEMENTNAME", "Andante"), ("MOVEMENTTOTAL", "5")]),
            "{extension}"
        );
        let said = snapshot(&path).unwrap();
        assert_eq!((said.movement.as_deref(), said.movement_number, said.movement_total), (Some("Andante"), Some(2), Some(5)), "{extension}");

        // Without the leftover number.
        let Some(plain) = support::silence(&dir, "plain", extension, codec) else { continue };
        set_comments(&plain, &[("MOVEMENT", "Scherzo"), ("MOVEMENTNUMBER", "3")]);
        let said = snapshot(&plain).unwrap();
        assert_eq!((said.movement.as_deref(), said.movement_number), (Some("Scherzo"), Some(3)), "{extension}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn movement_values_the_reader_does_not_show_survive_a_movement_edit() {
    let dir = folder("hidden-movement");
    for (extension, codec) in VORBIS_KINDS {
        let Some(path) = support::silence(&dir, "track", extension, codec) else { continue };
        set_comments(&path, &[("TITLE", "Track"), ("MOVEMENTNAME", "Allegro"), ("MOVEMENT", "I"), ("MOVEMENTTOTAL", "3")]);
        let mut total = FileChanges::none(path.clone());
        total.movement_total = Change::Set(4);
        write(total, Options::default());
        assert_eq!(movement_keys(&path), pairs(&[("MOVEMENTNAME", "Allegro"), ("MOVEMENT", "I"), ("MOVEMENTTOTAL", "4")]), "{extension}");

        // A second name, a fraction, a zero and a number that is not one.
        let Some(other) = support::silence(&dir, "other", extension, codec) else { continue };
        set_comments(&other, &[
            ("TITLE", "Track"),
            ("MOVEMENTNAME", "Allegro"),
            ("MOVEMENTNAME", "Second Name"),
            ("MOVEMENT", "1/3"),
            ("MOVEMENT", "0"),
            ("MOVEMENTNUMBER", "two"),
            ("MOVEMENTTOTAL", "3"),
        ]);
        let mut name = FileChanges::none(other.clone());
        name.movement = Change::Set("Adagio".into());
        write(name, Options::default());
        let mut expected = pairs(&[
            ("MOVEMENTNUMBER", "two"),
            ("MOVEMENTNAME", "Adagio"),
            ("MOVEMENTNAME", "Second Name"),
            ("MOVEMENT", "1/3"),
            ("MOVEMENT", "0"),
            ("MOVEMENTTOTAL", "3"),
        ]);
        assert_eq!(movement_keys(&other), expected, "{extension}");

        let mut number = FileChanges::none(other.clone());
        number.movement_number = Change::Set(2);
        write(number, Options::default());
        expected.extend(pairs(&[("MOVEMENT", "2")]));
        assert_eq!(movement_keys(&other), expected, "{extension}");
        let said = snapshot(&other).unwrap();
        assert_eq!((said.movement.as_deref(), said.movement_number, said.movement_total), (Some("Adagio"), Some(2), Some(3)), "{extension}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_existing_movement_number_key_takes_the_new_number() {
    let dir = folder("movement-number-key");
    for (extension, codec) in VORBIS_KINDS {
        let Some(path) = support::silence(&dir, "track", extension, codec) else { continue };
        set_comments(&path, &[("TITLE", "Track"), ("MOVEMENT", "Scherzo"), ("MOVEMENTNUMBER", "3")]);
        let mut number = FileChanges::none(path.clone());
        number.movement_number = Change::Set(4);
        write(number, Options::default());
        assert_eq!(movement_keys(&path), pairs(&[("MOVEMENTNUMBER", "4"), ("MOVEMENT", "Scherzo")]), "{extension}");
        let said = snapshot(&path).unwrap();
        assert_eq!((said.movement.as_deref(), said.movement_number), (Some("Scherzo"), Some(4)), "{extension}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_lone_movement_that_is_not_a_number_stays_on_a_total_edit() {
    let dir = folder("lone-movement");
    let mut wrong = Vec::new();
    for (extension, codec) in VORBIS_KINDS {
        for (at, lone) in ["1/4", "II"].into_iter().enumerate() {
            let Some(path) = support::silence(&dir, &format!("track-{at}"), extension, codec) else { continue };
            set_comments(&path, &[("TITLE", "Track"), ("MOVEMENT", lone), ("MOVEMENTTOTAL", "3")]);
            let mut total = FileChanges::none(path.clone());
            total.movement_total = Change::Set(4);
            let what = format!("{lone} in {extension}");
            steps(&path, &what, vec![(total, pairs(&[("MOVEMENT", lone), ("MOVEMENTTOTAL", "4")]))], &mut wrong);
            let said = snapshot(&path).unwrap();
            if (said.movement.as_deref(), said.movement_number, said.movement_total) != (Some(lone), None, Some(4)) {
                wrong.push(format!("{what} reads {:?}", (said.movement, said.movement_number, said.movement_total)));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_movement_number_the_reader_skips_is_left_alone() {
    let dir = folder("skipped-number");
    for (extension, codec) in VORBIS_KINDS {
        let Some(path) = support::silence(&dir, "track", extension, codec) else { continue };
        set_comments(&path, &[("TITLE", "Track"), ("MOVEMENTNAME", "Allegro"), ("MOVEMENT", "2"), ("MOVEMENTNUMBER", "5"), ("MOVEMENTTOTAL", "3")]);
        assert_eq!(snapshot(&path).unwrap().movement_number, Some(2), "{extension}");

        let mut total = FileChanges::none(path.clone());
        total.movement_total = Change::Set(4);
        write(total, Options::default());
        assert_eq!(
            movement_keys(&path),
            pairs(&[("MOVEMENTNUMBER", "5"), ("MOVEMENTNAME", "Allegro"), ("MOVEMENT", "2"), ("MOVEMENTTOTAL", "4")]),
            "{extension}"
        );

        let mut number = FileChanges::none(path.clone());
        number.movement_number = Change::Set(3);
        write(number, Options::default());
        assert_eq!(
            movement_keys(&path),
            pairs(&[("MOVEMENTNUMBER", "5"), ("MOVEMENTNAME", "Allegro"), ("MOVEMENT", "3"), ("MOVEMENTTOTAL", "4")]),
            "{extension}"
        );
        assert_eq!(snapshot(&path).unwrap().movement_number, Some(3), "{extension}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn clearing_the_movement_clears_what_would_be_read_next() {
    let dir = folder("clear-movement");
    let mut wrong = Vec::new();
    for (extension, codec) in VORBIS_KINDS {
        let Some(path) = support::silence(&dir, "track", extension, codec) else { continue };
        set_comments(&path, &[
            ("TITLE", "Track"),
            ("MOVEMENTNAME", "Allegro"),
            ("MOVEMENT", "Scherzo"),
            ("MOVEMENT", "2"),
            ("MOVEMENT", "3"),
            ("MOVEMENTTOTAL", "4"),
        ]);
        let said = snapshot(&path).unwrap();
        assert_eq!((said.movement.as_deref(), said.movement_number), (Some("Allegro"), Some(2)));

        let mut name = FileChanges::none(path.clone());
        name.movement = Change::Clear;
        let mut number = FileChanges::none(path.clone());
        number.movement_number = Change::Clear;
        steps(&path, extension, vec![
            (name, pairs(&[("MOVEMENT", "2"), ("MOVEMENT", "3"), ("MOVEMENTTOTAL", "4")])),
            (number, pairs(&[("MOVEMENTTOTAL", "4")])),
        ], &mut wrong);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn clearing_the_movement_clears_a_part_and_an_index_pair_too() {
    let dir = folder("part-and-pair");
    let mut wrong = Vec::new();
    for (extension, codec) in VORBIS_KINDS {
        let Some(path) = support::silence(&dir, "track", extension, codec) else { continue };
        set_comments(&path, &[("TITLE", "Track"), ("MOVEMENTNAME", "Allegro"), ("PART", "Allegro"), ("MVIN", "2/5")]);
        let said = snapshot(&path).unwrap();
        assert_eq!((said.movement.as_deref(), said.movement_number, said.movement_total), (Some("Allegro"), Some(2), Some(5)));

        let mut name = FileChanges::none(path.clone());
        name.movement = Change::Clear;
        let mut number = FileChanges::none(path.clone());
        number.movement_number = Change::Clear;
        let mut total = FileChanges::none(path.clone());
        total.movement_total = Change::Clear;
        steps(&path, extension, vec![
            (name, pairs(&[("MVIN", "2/5")])),
            (number, pairs(&[("MVIN", "0/5")])),
            (total, Vec::new()),
        ], &mut wrong);
        let said = snapshot(&path).unwrap();
        if (said.movement.is_some(), said.movement_number, said.movement_total) != (false, None, None) {
            wrong.push(format!("{extension} reads {:?}", (said.movement, said.movement_number, said.movement_total)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_name_held_only_in_part_is_rewritten_there() {
    let dir = folder("part-name");
    let mut wrong = Vec::new();
    for (extension, codec) in VORBIS_KINDS {
        let Some(path) = support::silence(&dir, "track", extension, codec) else { continue };
        set_comments(&path, &[("TITLE", "Track"), ("PART", "Allegro")]);
        assert_eq!(snapshot(&path).unwrap().movement.as_deref(), Some("Allegro"), "{extension}");

        let mut name = FileChanges::none(path.clone());
        name.movement = Change::Set("Adagio".into());
        let before = wrong.len();
        steps(&path, extension, vec![(name, pairs(&[("PART", "Adagio")]))], &mut wrong);
        if wrong.len() > before {
            continue;
        }
        if snapshot(&path).unwrap().movement.as_deref() != Some("Adagio") {
            wrong.push(format!("{extension}: the new name does not read"));
            continue;
        }

        // Clearing still takes PART out.
        let mut clear = FileChanges::none(path.clone());
        clear.movement = Change::Clear;
        steps(&path, extension, vec![(clear, Vec::new())], &mut wrong);
        if snapshot(&path).unwrap().movement.is_some() {
            wrong.push(format!("{extension}: a name still reads after clearing"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_number_and_a_total_read_from_an_index_pair_are_written_there() {
    let dir = folder("pair-number");
    let mut wrong = Vec::new();
    for (extension, codec) in VORBIS_KINDS {
        let Some(path) = support::silence(&dir, "track", extension, codec) else { continue };
        // Beside a MOVEMENT that is not a number, the reader takes MVIN's
        // number over the numeric MOVEMENT.
        set_comments(&path, &[("TITLE", "Track"), ("MOVEMENT", "Scherzo"), ("MOVEMENT", "2"), ("MVIN", "3/5")]);
        let said = snapshot(&path).unwrap();
        assert_eq!((said.movement.as_deref(), said.movement_number, said.movement_total), (Some("Scherzo"), Some(3), Some(5)));

        let mut number = FileChanges::none(path.clone());
        number.movement_number = Change::Set(4);
        let mut total = FileChanges::none(path.clone());
        total.movement_total = Change::Set(6);
        steps(&path, extension, vec![
            (number, pairs(&[("MVIN", "4/5"), ("MOVEMENT", "Scherzo"), ("MOVEMENT", "2")])),
            (total, pairs(&[("MVIN", "4/6"), ("MOVEMENT", "Scherzo"), ("MOVEMENT", "2"), ("MOVEMENTTOTAL", "6")])),
        ], &mut wrong);
        let said = snapshot(&path).unwrap();
        if (said.movement.as_deref(), said.movement_number, said.movement_total) != (Some("Scherzo"), Some(4), Some(6)) {
            wrong.push(format!("{extension} reads {:?}", (said.movement, said.movement_number, said.movement_total)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_index_pair_keeps_its_number_as_written_when_its_total_changes() {
    let dir = folder("pair-text");
    let mut wrong = Vec::new();
    for (extension, codec) in VORBIS_KINDS {
        // "II" is not a number the reader takes; "02" is read as 2.
        for (at, (pair, number)) in [("II/4", None), ("02/4", Some(2))].into_iter().enumerate() {
            let Some(path) = support::silence(&dir, &format!("track-{at}"), extension, codec) else { continue };
            set_comments(&path, &[("TITLE", "Track"), ("MVIN", pair)]);
            let written = pair.split_once('/').unwrap().0;
            let with_total = format!("{written}/6");
            let mut set = FileChanges::none(path.clone());
            set.movement_total = Change::Set(6);
            let mut clear = FileChanges::none(path.clone());
            clear.movement_total = Change::Clear;
            let what = format!("{pair} in {extension}");
            steps(&path, &what, vec![
                (set, pairs(&[("MVIN", with_total.as_str()), ("MOVEMENTTOTAL", "6")])),
                (clear, pairs(&[("MVIN", written)])),
            ], &mut wrong);
            let said = snapshot(&path).unwrap();
            if (said.movement_number, said.movement_total) != (number, None) {
                wrong.push(format!("{what} reads {:?}", (said.movement_number, said.movement_total)));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// The roles and people of an MP3's involved people list.
fn involved_people(path: &Path) -> Vec<(String, String)> {
    let file = MpegFile::read_from(&mut std::fs::File::open(path).unwrap(), Default::default()).unwrap();
    let mut out = Vec::new();
    for frame in file.id3v2().into_iter().flatten() {
        if let Frame::KeyValue(list) = frame {
            if list.id().as_str() == "TIPL" {
                out.extend(list.key_value_pairs.iter().map(|(role, person)| (role.to_string(), person.to_string())));
            }
        }
    }
    out.sort();
    out
}

fn remix_credit(path: &Path) -> Option<String> {
    let file = MpegFile::read_from(&mut std::fs::File::open(path).unwrap(), Default::default()).unwrap();
    file.id3v2()?.get_text(&FrameId::Valid("TPE4".into())).map(str::to_string)
}

#[test]
fn an_mp3_remix_credit_is_not_an_arranger() {
    let dir = folder("remix-credit");
    for (name, id3) in [("v24", Id3Version::V24), ("v23", Id3Version::V23)] {
        let path = support::silent_mp3(&dir, name);
        let mut tag = Id3v2Tag::new();
        tag.set_title("Track".into());
        tag.insert(Frame::Text(TextInformationFrame::new(FrameId::Valid("TPE4".into()), TextEncoding::UTF8, "A Remix Artist".to_string())));
        tag.insert(Frame::KeyValue(KeyValueFrame::new(
            FrameId::Valid("TIPL".into()),
            TextEncoding::UTF8,
            vec![(Cow::Borrowed("producer"), Cow::Borrowed("A Producer"))],
        )));
        let mut options = WriteOptions::new();
        options.use_id3v23(id3 == Id3Version::V23);
        tag.save_to_path(&path, options).unwrap();
        let options = Options { id3, secondary_layers: false };

        assert!(snapshot(&path).unwrap().arrangers.is_empty(), "{name}: the editor reads no arranger");
        assert!(chilpa_tags::read(&path).unwrap().tags.arrangers.is_empty(), "{name}: the scan reads no arranger");

        let mut arrangers = FileChanges::none(path.clone());
        arrangers.arrangers = Change::Set(vec!["An Arranger".into()]);
        write(arrangers, options);
        assert_eq!(remix_credit(&path).as_deref(), Some("A Remix Artist"), "{name}: the remix credit stays");
        assert_eq!(involved_people(&path), pairs(&[("arranger", "An Arranger"), ("producer", "A Producer")]), "{name}");
        assert_eq!(snapshot(&path).unwrap().arrangers, ["An Arranger"], "{name}");
        assert_eq!(chilpa_tags::read(&path).unwrap().tags.arrangers, ["An Arranger"], "{name}");

        let mut cleared = FileChanges::none(path.clone());
        cleared.arrangers = Change::Clear;
        write(cleared, options);
        assert_eq!(remix_credit(&path).as_deref(), Some("A Remix Artist"), "{name}: the remix credit stays");
        assert_eq!(involved_people(&path), pairs(&[("producer", "A Producer")]), "{name}");
        assert!(snapshot(&path).unwrap().arrangers.is_empty(), "{name}");
    }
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

/// An MP3 whose involved people list holds these roles, in this encoding.
fn mp3_with_people(dir: &Path, name: &str, id3: Id3Version, encoding: TextEncoding, people: &[(&str, &str)]) -> PathBuf {
    let path = support::silent_mp3(dir, name);
    let mut tag = Id3v2Tag::new();
    tag.set_title("Track".into());
    let people: Vec<(Cow<'static, str>, Cow<'static, str>)> =
        people.iter().map(|(role, person)| (Cow::Owned(role.to_string()), Cow::Owned(person.to_string()))).collect();
    tag.insert(Frame::KeyValue(KeyValueFrame::new(FrameId::Valid("TIPL".into()), encoding, people)));
    let mut options = WriteOptions::new();
    options.use_id3v23(id3 == Id3Version::V23);
    tag.save_to_path(&path, options).unwrap();
    path
}

#[test]
fn an_arranger_beside_a_latin1_people_list_keeps_its_letters() {
    let dir = folder("latin1-people");
    for (name, id3) in [("v24", Id3Version::V24), ("v23", Id3Version::V23)] {
        // Lofty does not map "orchestrator", so the list stays in its
        // companion tag through the generic write, still in Latin-1.
        let path = mp3_with_people(&dir, name, id3, TextEncoding::Latin1, &[("orchestrator", "Example Orchestrator")]);
        assert_eq!(snapshot(&path).unwrap().arrangers, ["Example Orchestrator"], "{name}");
        let mut changes = FileChanges::none(path.clone());
        changes.arrangers = Change::Set(vec!["Пётр Ильич Чайковский".into()]);
        write(changes, Options { id3, secondary_layers: false });
        assert_eq!(snapshot(&path).unwrap().arrangers, ["Пётр Ильич Чайковский"], "{name}");
        assert_eq!(involved_people(&path), pairs(&[("arranger", "Пётр Ильич Чайковский")]), "{name}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_arranger_edit_keeps_the_role_of_each_arranger_it_keeps() {
    let dir = folder("arranger-roles");
    for (name, id3) in [("v24", Id3Version::V24), ("v23", Id3Version::V23)] {
        let path = mp3_with_people(&dir, name, id3, TextEncoding::UTF8, &[
            ("orchestrator", "Example Orchestrator"),
            ("vocal arranger", "A Vocal Arranger"),
            ("arranger", "Both Roles"),
            ("orchestrator", "Both Roles"),
            ("mastering", "A Mastering Engineer"),
        ]);
        let mut changes = FileChanges::none(path.clone());
        changes.arrangers = Change::Set(vec!["Example Orchestrator".into(), "New Arranger".into(), "Both Roles".into()]);
        write(changes, Options { id3, secondary_layers: false });
        assert_eq!(
            involved_people(&path),
            pairs(&[
                ("arranger", "Both Roles"),
                ("arranger", "New Arranger"),
                ("mastering", "A Mastering Engineer"),
                ("orchestrator", "Both Roles"),
                ("orchestrator", "Example Orchestrator"),
            ]),
            "{name}: nobody loses a role, and the one taken out is gone"
        );
        // "arranger" reads first, and the other roles after it.
        let read = ["New Arranger", "Both Roles", "Example Orchestrator"];
        assert_eq!(snapshot(&path).unwrap().arrangers, read, "{name}");
        assert_eq!(chilpa_tags::read(&path).unwrap().tags.arrangers, read, "{name}");

        // Saving what was read changes nothing.
        let mut again = FileChanges::none(path.clone());
        again.arrangers = Change::Set(read.map(String::from).to_vec());
        write(again, Options { id3, secondary_layers: false });
        assert_eq!(snapshot(&path).unwrap().arrangers, read, "{name}: a second save");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_arranger_respelled_in_another_case_keeps_its_role() {
    let dir = folder("arranger-case");
    let path = mp3_with_people(&dir, "track", Id3Version::V24, TextEncoding::UTF8, &[("orchestrator", "john smith"), ("Vocal Arranger", "Someone Else")]);
    let mut changes = FileChanges::none(path.clone());
    changes.arrangers = Change::Set(vec!["John Smith".into(), "Someone Else".into()]);
    write(changes, Options::default());
    assert_eq!(snapshot(&path).unwrap().arrangers, ["John Smith", "Someone Else"]);
    assert_eq!(involved_people(&path), pairs(&[("Vocal Arranger", "Someone Else"), ("orchestrator", "John Smith")]));
    let _ = std::fs::remove_dir_all(dir);
}

/// The reader takes TXXX:ARRANGER too, in the order of the frames.
#[test]
fn an_arranger_also_in_a_user_text_does_not_refuse_the_save() {
    let dir = folder("arranger-user-text");
    let path = support::silent_mp3(&dir, "track");
    let mut tag = Id3v2Tag::new();
    tag.insert_user_text("ARRANGER".into(), "Second".into());
    let people = [("orchestrator", "First"), ("orchestrator", "Second")].map(|(role, person)| (Cow::Borrowed(role), Cow::Borrowed(person)));
    tag.insert(Frame::KeyValue(KeyValueFrame::new(FrameId::Valid("TIPL".into()), TextEncoding::UTF8, people.to_vec())));
    tag.save_to_path(&path, WriteOptions::new()).unwrap();
    assert_eq!(snapshot(&path).unwrap().arrangers, ["Second", "First"], "the user text is read first");
    let mut changes = FileChanges::none(path.clone());
    changes.arrangers = Change::Set(vec!["First".into(), "Second".into()]);
    write(changes, Options::default());
    assert_eq!(involved_people(&path), pairs(&[("orchestrator", "First"), ("orchestrator", "Second")]));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn arrangers_of_one_role_keep_the_order_given() {
    let dir = folder("arranger-order");
    for role in ["arranger", "orchestrator"] {
        let path = mp3_with_people(&dir, role, Id3Version::V24, TextEncoding::UTF8, &[(role, "First"), (role, "Second"), (role, "Third")]);
        let mut changes = FileChanges::none(path.clone());
        changes.arrangers = Change::Set(vec!["Third".into(), "First".into(), "Second".into()]);
        write(changes, Options::default());
        assert_eq!(snapshot(&path).unwrap().arrangers, ["Third", "First", "Second"], "{role}");
        assert_eq!(involved_people(&path), pairs(&[(role, "First"), (role, "Second"), (role, "Third")]), "{role}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// The freeform atoms of an M4A whose name is `name` in any case, with
/// their values.
fn freeform(path: &Path, name: &str) -> Vec<(String, String)> {
    use lofty::mp4::{AtomData, AtomIdent, Mp4File};
    let file = Mp4File::read_from(&mut std::fs::File::open(path).unwrap(), Default::default()).unwrap();
    let mut out = Vec::new();
    for atom in file.ilst().into_iter().flatten() {
        if let AtomIdent::Freeform { name: found, .. } = atom.ident() {
            if found.eq_ignore_ascii_case(name) {
                for data in atom.data() {
                    if let AtomData::UTF8(value) = data {
                        out.push((found.to_string(), value.clone()));
                    }
                }
            }
        }
    }
    out
}

#[test]
fn an_m4a_arranger_stored_in_another_case_is_replaced_once() {
    use lofty::mp4::{Atom, AtomData, AtomIdent, Mp4File};
    let dir = folder("m4a-arranger-case");
    let Some(path) = support::silence(&dir, "track", "m4a", "aac") else { return };
    let mut ilst = Mp4File::read_from(&mut std::fs::File::open(&path).unwrap(), Default::default()).unwrap().remove_ilst().unwrap_or_default();
    ilst.insert(Atom::new(
        AtomIdent::Freeform { mean: "com.apple.iTunes".into(), name: "Arranger".into() },
        AtomData::UTF8("Old Arranger".into()),
    ));
    ilst.save_to_path(&path, WriteOptions::default()).unwrap();
    assert_eq!(snapshot(&path).unwrap().arrangers, ["Old Arranger"]);

    let mut changes = FileChanges::none(path.clone());
    changes.arrangers = Change::Set(vec!["New Arranger".into()]);
    write(changes, Options::default());
    assert_eq!(snapshot(&path).unwrap().arrangers, ["New Arranger"]);
    assert_eq!(freeform(&path, "ARRANGER"), [("Arranger".to_string(), "New Arranger".to_string())], "the name keeps the case it had");
    let _ = std::fs::remove_dir_all(dir);
}

/// Adds these pictures to a FLAC, Ogg Vorbis or Opus file, after the ones
/// it has, in this order and with this information. Each goes in as a
/// placeholder that is then replaced in place: lofty's `insert_picture`
/// keeps one icon of a kind (`ogg/picture_storage.rs:27-34`), and its
/// `set_picture` within range does not (`:114-120`).
fn add_pictures(path: &Path, added: Vec<(lofty::picture::Picture, lofty::picture::PictureInformation)>) {
    use lofty::ogg::OggPictureStorage;
    use lofty::picture::{Picture, PictureInformation, PictureType};
    fn put(storage: &mut impl OggPictureStorage, added: Vec<(Picture, PictureInformation)>) {
        for (picture, information) in added {
            let at = storage.pictures().len();
            let placeholder = Picture::unchecked(Vec::new()).pic_type(PictureType::Other).build();
            storage.insert_picture(placeholder, Some(PictureInformation::default())).unwrap();
            storage.set_picture(at, picture, information);
        }
    }
    if extension(path) == "ogg" {
        let mut file = VorbisFile::read_from(&mut std::fs::File::open(path).unwrap(), Default::default()).unwrap();
        put(file.vorbis_comments_mut(), added);
        file.save_to_path(path, WriteOptions::default()).unwrap();
        return;
    }
    if extension(path) == "opus" {
        let mut file = OpusFile::read_from(&mut std::fs::File::open(path).unwrap(), Default::default()).unwrap();
        put(file.vorbis_comments_mut(), added);
        file.save_to_path(path, WriteOptions::default()).unwrap();
        return;
    }
    let mut file = FlacFile::read_from(&mut std::fs::File::open(path).unwrap(), Default::default()).unwrap();
    put(&mut file, added);
    file.save_to_path(path, WriteOptions::default()).unwrap();
}

/// A FLAC, Ogg Vorbis or Opus file holding one picture under eight bytes,
/// of this kind. Lofty cannot read its size (picture/mod.rs:329-333), and
/// its Vorbis merge drops such a picture (ogg/tag.rs:676-680). Ogg and Opus
/// keep it in METADATA_BLOCK_PICTURE, FLAC in a PICTURE block.
fn with_a_tiny_picture(dir: &Path, extension: &str, codec: &str, kind: lofty::picture::PictureType) -> Option<(PathBuf, Vec<u8>)> {
    use lofty::picture::{MimeType, Picture, PictureInformation};
    let path = support::silence(dir, "track", extension, codec)?;
    let tiny = vec![1, 2, 3, 4];
    let picture = Picture::unchecked(tiny.clone()).pic_type(kind).mime_type(MimeType::Png).build();
    add_pictures(&path, vec![(picture, PictureInformation::default())]);
    assert_eq!(pictures(&path), [tiny.clone()], "{extension}");
    Some((path, tiny))
}

#[test]
fn a_picture_lofty_cannot_describe_survives_an_edit() {
    let dir = folder("tiny-front");
    let mut wrong = Vec::new();
    for (extension, codec) in VORBIS_KINDS {
        let Some((path, tiny)) = with_a_tiny_picture(&dir, extension, codec, lofty::picture::PictureType::CoverFront) else { continue };
        let mut changes = FileChanges::none(path.clone());
        changes.title = Change::Set("Renamed".into());
        if let Err(error) = try_write(changes) {
            wrong.push(format!("{extension}: {error}"));
            continue;
        }
        if snapshot(&path).unwrap().title.as_deref() != Some("Renamed") {
            wrong.push(format!("{extension}: the title did not change"));
        }
        if pictures(&path) != [tiny] {
            wrong.push(format!("{extension}: the picture went"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_cover_edit_keeps_a_picture_lofty_cannot_describe() {
    let dir = folder("tiny-back");
    let mut wrong = Vec::new();
    for (extension, codec) in VORBIS_KINDS {
        let Some((path, tiny)) = with_a_tiny_picture(&dir, extension, codec, lofty::picture::PictureType::CoverBack) else { continue };
        let mut set = FileChanges::none(path.clone());
        set.cover = Change::Set(Cover { bytes: support::PNG_PIXEL.to_vec(), mime: "image/png" });
        if let Err(error) = try_write(set) {
            wrong.push(format!("{extension}, set: {error}"));
            continue;
        }
        if pictures(&path) != [support::PNG_PIXEL.to_vec(), tiny.clone()] {
            wrong.push(format!("{extension}, set: the new cover is not first with the back kept"));
            continue;
        }
        let mut clear = FileChanges::none(path.clone());
        clear.cover = Change::Clear;
        if let Err(error) = try_write(clear) {
            wrong.push(format!("{extension}, clear: {error}"));
            continue;
        }
        if pictures(&path) != [tiny] {
            wrong.push(format!("{extension}, clear: the back did not stay alone"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_m4a_cover_is_replaced_and_cleared() {
    let dir = folder("m4a-covers");
    let Some(path) = support::silence(&dir, "track", "m4a", "aac") else { return };
    let first = support::PNG_PIXEL.to_vec();
    let mut second = support::PNG_PIXEL.to_vec();
    second.extend_from_slice(b"second");
    for bytes in [&first, &second] {
        let mut set = FileChanges::none(path.clone());
        set.cover = Change::Set(Cover { bytes: bytes.clone(), mime: "image/png" });
        write(set, Options::default());
    }
    assert_eq!(pictures(&path), [second], "the second cover replaces the first");
    let mut clear = FileChanges::none(path.clone());
    clear.cover = Change::Clear;
    write(clear, Options::default());
    assert!(pictures(&path).is_empty(), "clearing leaves no picture");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn two_icons_of_one_kind_survive_an_edit() {
    use lofty::picture::{MimeType, Picture, PictureInformation, PictureType};
    let dir = folder("two-icons");
    let first = support::PNG_PIXEL.to_vec();
    let mut second = first.clone();
    second.extend_from_slice(b"second");
    let mut wrong = Vec::new();
    for (extension, codec) in VORBIS_KINDS {
        let Some(path) = support::silence(&dir, "track", extension, codec) else { continue };
        let icons: Vec<(Picture, PictureInformation)> = [&first, &second]
            .into_iter()
            .map(|bytes| {
                let icon = Picture::unchecked(bytes.clone()).pic_type(PictureType::Icon).mime_type(MimeType::Png).build();
                let information = PictureInformation::from_picture(&icon).unwrap();
                (icon, information)
            })
            .collect();
        add_pictures(&path, icons);
        assert_eq!(pictures(&path), [first.clone(), second.clone()], "{extension}: two icons before the edit");

        let mut changes = FileChanges::none(path.clone());
        changes.title = Change::Set("Renamed".into());
        if let Err(error) = try_write(changes) {
            wrong.push(format!("{extension}: {error}"));
            continue;
        }
        if snapshot(&path).unwrap().title.as_deref() != Some("Renamed") {
            wrong.push(format!("{extension}: the title did not change"));
        }
        if pictures(&path) != [first.clone(), second.clone()] {
            wrong.push(format!("{extension}: the icons are not both there in their order"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// An M4A whose `covr` holds these PNG pictures, in this order.
fn m4a_with_pictures(dir: &Path, name: &str, images: &[&[u8]]) -> Option<PathBuf> {
    use lofty::mp4::Mp4File;
    use lofty::picture::{MimeType, Picture};
    let path = support::silence(dir, name, "m4a", "aac")?;
    let mut ilst = Mp4File::read_from(&mut std::fs::File::open(&path).unwrap(), Default::default()).unwrap().remove_ilst().unwrap_or_default();
    for image in images {
        ilst.insert_picture(Picture::unchecked(image.to_vec()).mime_type(MimeType::Png).build());
    }
    ilst.save_to_path(&path, WriteOptions::default()).unwrap();
    Some(path)
}

#[test]
fn an_m4a_cover_edit_replaces_only_the_first_picture() {
    let dir = folder("m4a-two-pictures");
    let front = support::PNG_PIXEL.to_vec();
    let mut back = front.clone();
    back.extend_from_slice(b"back");
    let Some(path) = m4a_with_pictures(&dir, "track", &[&front, &back]) else { return };
    assert_eq!(pictures(&path), [front.clone(), back.clone()], "two pictures before the edits");

    let mut title = FileChanges::none(path.clone());
    title.title = Change::Set("Renamed".into());
    write(title, Options::default());
    assert_eq!(pictures(&path), [front.clone(), back.clone()], "a title edit keeps both, in order");

    let mut classical = FileChanges::none(path.clone());
    classical.conductors = Change::Set(vec!["A Conductor".into()]);
    write(classical, Options::default());
    assert_eq!(pictures(&path), [front.clone(), back.clone()], "a classical edit keeps both, in order");

    let mut new = front.clone();
    new.extend_from_slice(b"new");
    let mut set = FileChanges::none(path.clone());
    set.cover = Change::Set(Cover { bytes: new.clone(), mime: "image/png" });
    write(set, Options::default());
    assert_eq!(pictures(&path), [new, back], "set replaces the first picture and keeps the rest");

    let mut clear = FileChanges::none(path.clone());
    clear.cover = Change::Clear;
    write(clear, Options::default());
    assert!(pictures(&path).is_empty(), "clearing leaves no picture");
    let _ = std::fs::remove_dir_all(dir);
}

/// Where the `index`th data atom of an M4A's `covr` starts: its size, then
/// `data`, the type set, the data type and the locale.
fn covr_data_atom(bytes: &[u8], index: usize) -> usize {
    let covr = bytes.windows(4).position(|window| window == b"covr").expect("a covr atom");
    let name = bytes[covr..]
        .windows(4)
        .enumerate()
        .filter(|(_, window)| *window == b"data")
        .map(|(at, _)| covr + at)
        .nth(index)
        .expect("that data atom");
    assert_eq!(bytes[name + 4..name + 8], [0, 0, 0, 14], "a PNG data atom");
    name - 4
}

/// Changes the bytes of an M4A's `index`th `covr` data atom, given where it
/// starts.
fn edit_m4a_picture(path: &Path, index: usize, edit: impl FnOnce(&mut Vec<u8>, usize)) {
    let mut bytes = std::fs::read(path).unwrap();
    let atom = covr_data_atom(&bytes, index);
    edit(&mut bytes, atom);
    std::fs::write(path, bytes).unwrap();
}

/// Gives the `index`th data atom of an M4A's `covr` a data type lofty does
/// not know, 99, in place of PNG's 14.
fn spoil_m4a_picture(path: &Path, index: usize) {
    edit_m4a_picture(path, index, |bytes, atom| bytes[atom + 11] = 99);
}

/// Gives the `index`th data atom of an M4A's `covr` a type set other than
/// the well-known one, 0.
fn spoil_m4a_type_set(path: &Path, index: usize) {
    edit_m4a_picture(path, index, |bytes, atom| bytes[atom + 8] = 1);
}

/// Cuts the `index`th data atom of an M4A's `covr` to 12 bytes, shorter
/// than a data atom can be, and makes the rest of its bytes a `free` atom.
fn shorten_m4a_picture(path: &Path, index: usize) {
    edit_m4a_picture(path, index, |bytes, atom| {
        let size = u32::from_be_bytes(bytes[atom..atom + 4].try_into().unwrap());
        bytes[atom..atom + 4].copy_from_slice(&12u32.to_be_bytes());
        bytes[atom + 12..atom + 16].copy_from_slice(&(size - 12).to_be_bytes());
        bytes[atom + 16..atom + 20].copy_from_slice(b"free");
    });
}

/// Stores an M4A's title as "Caf" and a Latin-1 e acute, where MP4 wants
/// UTF-8. Lofty reads past it at its default and leaves the title out
/// (lofty `mp4/ilst/read.rs:184-204`); read strictly, the file fails.
fn spoil_m4a_title(path: &Path) {
    use lofty::config::{ParseOptions, ParsingMode};
    use lofty::mp4::Mp4File;
    let mut ilst = Mp4File::read_from(&mut std::fs::File::open(path).unwrap(), Default::default()).unwrap().remove_ilst().unwrap_or_default();
    ilst.set_title("Cafe".into());
    ilst.save_to_path(path, WriteOptions::default()).unwrap();
    let mut bytes = std::fs::read(path).unwrap();
    let name = bytes.windows(4).position(|window| window == b"\xa9nam").expect("a title atom");
    let text = name + bytes[name..].windows(4).position(|window| window == b"Cafe").expect("its text");
    bytes[text + 3] = 0xE9;
    std::fs::write(path, bytes).unwrap();
    let strict = ParseOptions::new().read_cover_art(false).parsing_mode(ParsingMode::Strict);
    assert!(Mp4File::read_from(&mut std::fs::File::open(path).unwrap(), strict).is_err(), "read strictly, the title fails");
    assert_eq!(snapshot(path).unwrap().title, None, "lofty leaves the title out");
}

#[test]
fn an_m4a_picture_of_an_unknown_kind_stops_an_edit_that_would_drop_it() {
    let dir = folder("m4a-unknown-image");
    let front = support::PNG_PIXEL.to_vec();
    let mut back = front.clone();
    back.extend_from_slice(b"back");
    let Some(path) = m4a_with_pictures(&dir, "track", &[&front, &back]) else { return };
    spoil_m4a_picture(&path, 1);
    // Reading at its default, lofty drops the whole atom (mp4/ilst/read.rs:399-409).
    assert!(pictures(&path).is_empty(), "lofty reads no picture");
    let before = std::fs::read(&path).unwrap();

    let mut title = FileChanges::none(path.clone());
    title.title = Change::Set("Renamed".into());
    let error = try_write(title).expect_err("a title edit would drop both pictures");
    assert!(error.contains("cover"), "the refusal names the cover: {error}");
    let mut set = FileChanges::none(path.clone());
    set.cover = Change::Set(Cover { bytes: front.clone(), mime: "image/png" });
    let error = try_write(set).expect_err("setting the cover would drop the second picture");
    assert!(error.contains("cover"), "the refusal names the cover: {error}");
    assert_eq!(std::fs::read(&path).unwrap(), before, "the file is as it was");

    // Clearing takes every picture out, as it does in any M4A.
    let mut clear = FileChanges::none(path.clone());
    clear.cover = Change::Clear;
    write(clear, Options::default());
    assert!(!std::fs::read(&path).unwrap().windows(4).any(|window| window == b"covr"), "no covr atom is left");
    let _ = std::fs::remove_dir_all(dir);
}

/// A title edit on each file, as one batch.
fn retitle(paths: &[&PathBuf]) -> Vec<FileChanges> {
    paths
        .iter()
        .map(|path| {
            let mut changes = FileChanges::none((*path).clone());
            changes.title = Change::Set("Renamed".into());
            changes
        })
        .collect()
}

#[test]
fn an_m4a_that_fails_a_strict_read_elsewhere_keeps_its_pictures_through_an_edit() {
    let dir = folder("m4a-latin1-title");
    let front = support::PNG_PIXEL.to_vec();
    let mut back = front.clone();
    back.extend_from_slice(b"back");
    let Some(path) = m4a_with_pictures(&dir, "track", &[&front, &back]) else { return };
    spoil_m4a_title(&path);
    assert_eq!(pictures(&path), [front.clone(), back.clone()]);

    try_write(retitle(&[&path]).remove(0)).expect("every picture is read, so nothing would be dropped");
    assert_eq!(pictures(&path), [front, back], "both pictures stay, in order");
    assert_eq!(snapshot(&path).unwrap().title.as_deref(), Some("Renamed"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_m4a_that_fails_a_strict_read_elsewhere_still_stops_an_edit_that_would_drop_a_picture() {
    let dir = folder("m4a-latin1-title-unknown-image");
    let front = support::PNG_PIXEL.to_vec();
    let mut back = front.clone();
    back.extend_from_slice(b"back");
    let Some(path) = m4a_with_pictures(&dir, "track", &[&front, &back]) else { return };
    spoil_m4a_title(&path);
    spoil_m4a_picture(&path, 1);
    assert!(pictures(&path).is_empty(), "lofty reads no picture");
    let before = std::fs::read(&path).unwrap();

    let error = try_write(retitle(&[&path]).remove(0)).expect_err("a title edit would drop both pictures");
    assert!(error.contains("cover"), "the refusal names the cover: {error}");
    assert_eq!(std::fs::read(&path).unwrap(), before, "the file is as it was");

    let mut clear = FileChanges::none(path.clone());
    clear.cover = Change::Clear;
    try_write(clear).expect("clearing the cover goes through");
    assert!(!std::fs::read(&path).unwrap().windows(4).any(|window| window == b"covr"), "no covr atom is left");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_m4a_picture_behind_an_unknown_type_set_or_a_short_atom_stops_an_edit() {
    let dir = folder("m4a-type-set-short-atom");
    let front = support::PNG_PIXEL.to_vec();
    let mut back = front.clone();
    back.extend_from_slice(b"back");
    // Lofty skips a data atom of an unknown type set (mp4/ilst/read.rs:292-298)
    // and stops at one shorter than 16 bytes (:260-270).
    let cases: [(&str, fn(&Path, usize), Vec<Vec<u8>>); 2] =
        [("type-set", spoil_m4a_type_set, vec![back.clone()]), ("short", shorten_m4a_picture, Vec::new())];
    for (name, spoil, read) in cases {
        let Some(path) = m4a_with_pictures(&dir, name, &[&front, &back]) else { return };
        spoil(&path, 0);
        assert_eq!(pictures(&path), read, "{name}: what lofty reads");
        let before = std::fs::read(&path).unwrap();
        let error = try_write(retitle(&[&path]).remove(0)).expect_err("a title edit would drop a picture");
        assert!(error.contains("cover"), "{name}: the refusal names the cover: {error}");
        assert_eq!(std::fs::read(&path).unwrap(), before, "{name}: the file is as it was");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_batch_with_an_m4a_that_would_lose_a_picture_is_refused_before_any_file_is_written() {
    let dir = folder("m4a-batch-unknown-image");
    let front = support::PNG_PIXEL.to_vec();
    let mut back = front.clone();
    back.extend_from_slice(b"back");
    let Some(good) = m4a_with_pictures(&dir, "good", &[&front]) else { return };
    let Some(bad) = m4a_with_pictures(&dir, "bad", &[&front, &back]) else { return };
    spoil_m4a_picture(&bad, 1);
    let before = [std::fs::read(&good).unwrap(), std::fs::read(&bad).unwrap()];

    let mut written = 0;
    let Err(error) = stage(&retitle(&[&good, &bad]), Options::default(), &mut |done, _| written = done) else {
        panic!("the batch goes through and drops the pictures of bad.m4a");
    };
    let error = format!("{error:?}");
    assert!(error.contains("bad.m4a") && error.contains("cover"), "the refusal names the file and the cover: {error}");
    assert_eq!(written, 0, "no file is written before the refusal");
    assert_eq!([std::fs::read(&good).unwrap(), std::fs::read(&bad).unwrap()], before, "no file is replaced");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "no copy is left beside them");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_index_pair_with_a_total_that_is_not_a_number_keeps_it_as_written() {
    let dir = folder("pair-text-total");
    let mut wrong = Vec::new();
    for (extension, codec) in VORBIS_KINDS {
        let Some(path) = support::silence(&dir, "track", extension, codec) else { continue };
        // "x" is not a total the reader takes: MVIN gives only its number.
        set_comments(&path, &[("TITLE", "Track"), ("MVIN", "3/x")]);
        let said = snapshot(&path).unwrap();
        assert_eq!((said.movement_number, said.movement_total), (Some(3), None), "{extension}");

        let mut number = FileChanges::none(path.clone());
        number.movement_number = Change::Set(5);
        let mut total = FileChanges::none(path.clone());
        total.movement_total = Change::Set(6);
        let mut no_total = FileChanges::none(path.clone());
        no_total.movement_total = Change::Clear;
        let mut no_number = FileChanges::none(path.clone());
        no_number.movement_number = Change::Clear;
        // The number is rewritten beside the "x"; a total goes to its own
        // key, since MVIN's is not one; and without a number the MVIN is
        // "0/x", its total still as written.
        steps(&path, extension, vec![
            (number, pairs(&[("MVIN", "5/x")])),
            (total, pairs(&[("MVIN", "5/x"), ("MOVEMENTTOTAL", "6")])),
            (no_total, pairs(&[("MVIN", "5/x")])),
            (no_number, pairs(&[("MVIN", "0/x")])),
        ], &mut wrong);
        let said = snapshot(&path).unwrap();
        if (said.movement_number, said.movement_total) != (None, None) {
            wrong.push(format!("{extension} reads {:?}", (said.movement_number, said.movement_total)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let _ = std::fs::remove_dir_all(dir);
}
