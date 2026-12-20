//! Reading tags from real files, generated with ffmpeg.

use chilpa_tags::read;
use std::path::PathBuf;
use std::process::Command;

mod support;

fn has_ffmpeg() -> bool {
    Command::new("ffmpeg").arg("-version").output().map(|o| o.status.success()).unwrap_or(false)
}

/// A one-second FLAC carrying whatever tags it is given. `None` without
/// ffmpeg, which fails under CI.
fn file(name: &str, tags: &[(&str, &str)]) -> Option<PathBuf> {
    if !has_ffmpeg() {
        support::without_ffmpeg(name);
        return None;
    }
    let mut target = std::env::temp_dir();
    target.push(format!("chilpa-tags-{name}.flac"));
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=1"]);
    cmd.args(["-c:a", "flac"]);
    for (key, value) in tags {
        cmd.arg("-metadata").arg(format!("{key}={value}"));
    }
    cmd.arg(&target);
    let made = cmd.output().is_ok_and(|output| output.status.success());
    if !made {
        support::without_ffmpeg(name);
    }
    made.then_some(target)
}

#[test]
fn the_basic_fields_and_the_duration_are_read() {
    let Some(path) = file(
        "basic",
        &[
            ("title", "A test song"),
            ("artist", "Artist"),
            ("album", "Album"),
            ("track", "3"),
            ("disc", "2/3"),
            ("date", "2019-03-15"),
        ],
    ) else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    let info = read(&path).unwrap();
    assert_eq!(info.tags.title.as_deref(), Some("A test song"));
    assert_eq!(info.tags.artist_line(), "Artist");
    assert_eq!(info.tags.album.as_deref(), Some("Album"));
    assert_eq!(info.tags.track_number, Some(3));
    assert_eq!(info.tags.position, None, "a number is no side");
    assert_eq!(info.tags.disc_number, Some(2));
    assert_eq!(info.tags.disc_total, Some(3));
    assert_eq!(info.tags.date.as_deref(), Some("2019-03-15"), "the date is not truncated");
    assert_eq!(info.tags.year(), Some(2019));
    assert!(info.duration.as_millis() >= 900, "it lasted {:?}", info.duration);
    assert_eq!(info.sample_rate_hz, Some(44_100));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_flac_reports_disc_subtitle_and_work() {
    let Some(path) = file("disc-work", &[("DISCSUBTITLE", "Scene One"), ("WORK", "Das Rheingold")]) else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    let info = read(&path).unwrap();
    assert_eq!(info.tags.disc_subtitle.as_deref(), Some("Scene One"));
    assert_eq!(info.tags.work.as_deref(), Some("Das Rheingold"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_file_without_tags_does_not_fail_and_reports_its_properties() {
    let Some(path) = file("no-tags", &[]) else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    let info = read(&path).unwrap();
    assert!(info.tags.title.is_none());
    assert!(info.tags.artists.is_empty());
    assert_eq!(info.bit_depth, Some(16));
    let _ = std::fs::remove_file(path);
}

#[test]
fn the_genre_is_read_as_a_list() {
    let Some(path) = file("genres", &[("GENRE", "Rock")]) else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    let info = read(&path).unwrap();
    assert_eq!(info.tags.genres, vec!["Rock".to_string()]);
    let _ = std::fs::remove_file(path);
}

/// A one-second file of the given kind, carrying whatever tags it is given.
fn encoded(name: &str, extension: &str, codec: &[&str], tags: &[(&str, &str)]) -> Option<PathBuf> {
    if !has_ffmpeg() {
        support::without_ffmpeg(name);
        return None;
    }
    let target = std::env::temp_dir().join(format!("chilpa-tags-{name}.{extension}"));
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=1"]);
    cmd.args(codec);
    for (key, value) in tags {
        cmd.arg("-metadata").arg(format!("{key}={value}"));
    }
    cmd.arg(&target);
    let made = cmd.output().is_ok_and(|output| output.status.success());
    if !made {
        support::without_ffmpeg(name);
    }
    made.then_some(target)
}

#[test]
fn a_flac_gives_its_track_and_album_replaygain() {
    let Some(path) = file(
        "replaygain",
        &[
            ("REPLAYGAIN_TRACK_GAIN", "-7.23 dB"),
            ("REPLAYGAIN_TRACK_PEAK", "0.987654"),
            ("REPLAYGAIN_ALBUM_GAIN", "-6.10 dB"),
            ("REPLAYGAIN_ALBUM_PEAK", "1.000000"),
        ],
    ) else {
        eprintln!("no ffmpeg: skipped");
        return;
    };
    let tags = read(&path).unwrap().tags;
    let track = tags.track_gain().expect("the track gain");
    assert_eq!((track.db, track.reference, track.peak), (-7.23, -18.0, Some(0.987654)));
    let album = tags.album_gain().expect("the album gain");
    assert_eq!((album.db, album.reference, album.peak), (-6.1, -18.0, Some(1.0)));
    let _ = std::fs::remove_file(path);
}

#[test]
fn an_opus_gives_its_own_r128_gains() {
    let Some(path) = encoded(
        "r128",
        "opus",
        &["-c:a", "libopus"],
        &[("R128_TRACK_GAIN", "-2283"), ("R128_ALBUM_GAIN", "-1792")],
    ) else {
        eprintln!("no ffmpeg with libopus: skipped");
        return;
    };
    let tags = read(&path).unwrap().tags;
    let track = tags.track_gain().expect("the track gain");
    assert_eq!((track.db, track.reference), (-2283.0 / 256.0, -23.0));
    assert!((track.lufs() - (-23.0 + 2283.0 / 256.0)).abs() < 0.001);
    assert_eq!(tags.album_gain().map(|gain| gain.db), Some(-7.0));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_flac_of_a_vinyl_rip_says_its_side_and_place() {
    for (written, position) in [("B1", Some("B1")), ("c4", Some("C4")), ("3/12", None), ("Track 3", None)] {
        let Some(path) = file(&format!("sided-{}", written.replace(['/', ' '], "-")), &[("TRACKNUMBER", written)]) else {
            eprintln!("no ffmpeg: skipped");
            return;
        };
        let tags = read(&path).unwrap().tags;
        assert_eq!(tags.position.as_deref(), position, "{written}");
        if position.is_some() {
            assert_eq!(tags.track_number, None, "{written}: a side is not a number");
        }
        let _ = std::fs::remove_file(path);
    }
}
