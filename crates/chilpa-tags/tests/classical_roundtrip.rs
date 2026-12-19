//! Round-trip tests for standard 3-level classical work tags and roles.
//!
//! Uses silent ffmpeg fixtures and synthetic MP3 frames. Nothing plays.

use chilpa_tags::edit::{placed, snapshot, stage, Change, FileChanges, Id3Version, Options};
use std::path::{Path, PathBuf};
use std::process::Command;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("chilpa-classical-roundtrip-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn silent(dir: &Path, name: &str, ext: &str, codec: &str) -> Option<PathBuf> {
    let target = dir.join(format!("{name}.{ext}"));
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-y", "-loglevel", "error", "-f", "lavfi", "-i", "anullsrc=r=44100:cl=stereo", "-t", "0.2", "-c:a", codec])
        .arg(&target)
        .output()
        .ok()?;
    output.status.success().then_some(target)
}

fn silent_mp3(dir: &Path, name: &str) -> PathBuf {
    const FRAME: usize = 417;
    let mut bytes = Vec::with_capacity(FRAME * 40);
    for _ in 0..40 {
        let mut frame = vec![0u8; FRAME];
        frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
        bytes.extend_from_slice(&frame);
    }
    let target = dir.join(format!("{name}.mp3"));
    std::fs::write(&target, bytes).unwrap();
    target
}

fn classical_changes(path: PathBuf) -> FileChanges {
    let mut changes = FileChanges::none(path);
    changes.title = Change::Set("Duettino: Cinque, dieci".into());
    changes.work = Change::Set("The Marriage of Figaro, K. 492".into());
    changes.section = Change::Set("Act I".into());
    changes.movement = Change::Set("No. 1 Duettino: Cinque, dieci".into());
    changes.movement_number = Change::Set(1);
    changes.movement_total = Change::Set(28);
    changes.work_type = Change::Set("Opera".into());
    changes.opus = Change::Set("K. 492".into());
    changes.composers = Change::Set(vec!["Wolfgang Amadeus Mozart".into()]);
    changes.composer_sort = Change::Set(vec!["Mozart, Wolfgang Amadeus".into()]);
    changes.musicbrainz_composer_ids = Change::Set(vec!["b972f589-fb0e-474e-b64a-803b0364fa75".into()]);
    changes.musicbrainz_work_id = Change::Set("11111111-1111-1111-1111-111111111111".into());
    changes.musicbrainz_recording_work_id = Change::Set("22222222-2222-2222-2222-222222222222".into());
    changes.album_composers = Change::Set(vec!["Wolfgang Amadeus Mozart".into()]);
    changes.lyricists = Change::Set(vec!["Example Librettist".into()]);
    changes.arrangers = Change::Set(vec!["Example Arranger".into()]);
    changes.conductors = Change::Set(vec!["Sir Georg Solti".into()]);
    changes.orchestras = Change::Set(vec!["London Philharmonic Orchestra".into()]);
    changes.ensembles = Change::Set(vec!["Example Chamber Ensemble".into()]);
    changes.choirs = Change::Set(vec!["London Opera Chorus".into()]);
    changes
}

fn assert_roundtrip(path: &Path, options: Options, check_album_composer: bool) {
    let supported = placed(path).expect("placed fields");
    for field in [
        "section",
        "movement",
        "movement_number",
        "movement_total",
        "work_type",
        "opus",
        "composer_sort",
        "musicbrainz_composer_ids",
        "musicbrainz_work_id",
        "musicbrainz_recording_work_id",
        "album_composers",
        "lyricists",
        "arrangers",
        "conductors",
        "orchestras",
        "ensembles",
        "choirs",
    ] {
        assert!(supported.contains(&field), "missing {field} in placed() for {}", path.display());
    }

    let changes = classical_changes(path.to_path_buf());
    stage(&[changes], options, &mut |_, _| {}).expect("stage classical write").commit().expect("commit classical write");

    let snap = snapshot(path).expect("snapshot after write");
    assert_eq!(snap.work.as_deref(), Some("The Marriage of Figaro, K. 492"));
    assert_eq!(snap.section.as_deref(), Some("Act I"));
    assert_eq!(snap.movement.as_deref(), Some("No. 1 Duettino: Cinque, dieci"));
    assert_eq!(snap.movement_number, Some(1));
    assert_eq!(snap.movement_total, Some(28));
    assert_eq!(snap.work_type.as_deref(), Some("Opera"));
    assert_eq!(snap.opus.as_deref(), Some("K. 492"));
    assert_eq!(snap.composers, ["Wolfgang Amadeus Mozart"]);
    assert_eq!(snap.composer_sort, ["Mozart, Wolfgang Amadeus"]);
    assert_eq!(snap.musicbrainz_composer_ids, ["b972f589-fb0e-474e-b64a-803b0364fa75"]);
    assert_eq!(snap.musicbrainz_work_id.as_deref(), Some("11111111-1111-1111-1111-111111111111"));
    assert_eq!(snap.musicbrainz_recording_work_id.as_deref(), Some("22222222-2222-2222-2222-222222222222"));
    if check_album_composer {
        assert_eq!(snap.album_composers, ["Wolfgang Amadeus Mozart"]);
    }
    assert_eq!(snap.lyricists, ["Example Librettist"]);
    assert_eq!(snap.arrangers, ["Example Arranger"]);
    assert_eq!(snap.conductors, ["Sir Georg Solti"]);
    assert_eq!(snap.orchestras, ["London Philharmonic Orchestra"]);
    assert_eq!(snap.ensembles, ["Example Chamber Ensemble"]);
    assert_eq!(snap.choirs, ["London Opera Chorus"]);

    let info = chilpa_tags::read(path).expect("read after write");
    assert_eq!(info.tags.work.as_deref(), Some("The Marriage of Figaro, K. 492"));
    assert_eq!(info.tags.section.as_deref(), Some("Act I"));
    assert_eq!(info.tags.movement.as_deref(), Some("No. 1 Duettino: Cinque, dieci"));
    assert_eq!(info.tags.movement_number, Some(1));
    assert_eq!(info.tags.movement_total, Some(28));
    assert_eq!(info.tags.work_type.as_deref(), Some("Opera"));
    assert_eq!(info.tags.opus.as_deref(), Some("K. 492"));
    assert_eq!(info.tags.musicbrainz_work_id.as_deref(), Some("11111111-1111-1111-1111-111111111111"));
    assert_eq!(info.tags.musicbrainz_recording_work_id.as_deref(), Some("22222222-2222-2222-2222-222222222222"));
    let roles: Vec<(&str, &str)> = info.tags.roles.iter().map(|r| (r.role, r.name.as_str())).collect();
    assert!(roles.contains(&("conductor", "Sir Georg Solti")), "{roles:?}");
    assert!(roles.contains(&("orchestra", "London Philharmonic Orchestra")), "{roles:?}");
    assert!(roles.contains(&("ensemble", "Example Chamber Ensemble")), "{roles:?}");
    assert!(roles.contains(&("choir", "London Opera Chorus")), "{roles:?}");

    // Clear a subset and confirm the rest stay untouched.
    let mut clear = FileChanges::none(path.to_path_buf());
    clear.section = Change::Clear;
    clear.choirs = Change::Clear;
    clear.movement = Change::Set("Updated Movement".into());
    clear.movement_number = Change::Set(2);
    clear.ensembles = Change::Set(vec!["Updated Ensemble".into()]);
    stage(&[clear], options, &mut |_, _| {}).expect("stage clear").commit().expect("commit clear");
    let after_clear = snapshot(path).expect("snapshot after clear");
    assert_eq!(after_clear.section, None);
    assert!(after_clear.choirs.is_empty());
    assert_eq!(after_clear.movement.as_deref(), Some("Updated Movement"));
    assert_eq!(after_clear.movement_number, Some(2));
    assert_eq!(after_clear.movement_total, Some(28), "untouched total survives movement number update in {}", path.display());
    assert_eq!(after_clear.ensembles, ["Updated Ensemble"]);
    assert_eq!(after_clear.work.as_deref(), Some("The Marriage of Figaro, K. 492"));
    assert_eq!(after_clear.orchestras, ["London Philharmonic Orchestra"]);
}

#[test]
fn standard_classical_fields_roundtrip_across_formats() {
    let dir = temp_dir("formats");
    if let Some(flac) = silent(&dir, "track", "flac", "flac") {
        assert_roundtrip(&flac, Options::default(), true);
    }
    if let Some(opus) = silent(&dir, "track", "opus", "libopus") {
        assert_roundtrip(&opus, Options::default(), true);
    }
    if let Some(m4a) = silent(&dir, "track", "m4a", "aac") {
        assert_roundtrip(&m4a, Options::default(), true);
    }
    let mp3_24 = silent_mp3(&dir, "track-v24");
    assert_roundtrip(&mp3_24, Options { id3: Id3Version::V24, secondary_layers: false }, true);
    let mp3_23 = silent_mp3(&dir, "track-v23");
    assert_roundtrip(&mp3_23, Options { id3: Id3Version::V23, secondary_layers: false }, true);
    let _ = std::fs::remove_dir_all(&dir);
}
