//! The editor's Artists field, saved to a sidecar: the library files the
//! track under those names as soon as the save lands, and a scan keeps it.
//! Emptied, the track is filed under its credit again, the same way.
//!
//! One test on purpose: it points the library, the settings and the cache
//! at a temporary directory, and those belong to the whole process. Nothing
//! plays and nothing goes out to the network.

use chilpa_api::Chilpa;
use std::path::Path;
use std::time::{Duration, Instant};

fn synchsafe(n: usize) -> [u8; 4] {
    [(n >> 21) as u8 & 0x7f, (n >> 14) as u8 & 0x7f, (n >> 7) as u8 & 0x7f, n as u8 & 0x7f]
}

/// An ID3v2.4 tag of text frames.
fn id3(frames: &[(&[u8; 4], &str)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (id, value) in frames {
        let mut text = vec![3];
        text.extend(value.as_bytes());
        body.extend(id.iter());
        body.extend(synchsafe(text.len()));
        body.extend([0, 0]);
        body.extend(text);
    }
    let mut tag = b"ID3\x04\x00\x00".to_vec();
    tag.extend(synchsafe(body.len()));
    tag.extend(body);
    tag
}

fn chunk(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend((payload.len() as u64).to_be_bytes());
    out.extend(payload);
    if payload.len() % 2 == 1 {
        out.push(0);
    }
    out
}

/// A DSDIFF file with a little DSD and its ID3 tag after it: a file the
/// editor cannot write into.
fn dsdiff(title: &str, track: u32) -> Vec<u8> {
    let tag = id3(&[
        (b"TIT2", title),
        (b"TPE1", "Lead feat. Guest"),
        (b"TPE2", "Lead feat. Guest"),
        (b"TALB", "Fused"),
        (b"TRCK", &track.to_string()),
    ]);
    let mut prop = b"SND ".to_vec();
    prop.extend(chunk(b"FS  ", &2_822_400u32.to_be_bytes()));
    prop.extend(chunk(b"CHNL", b"\x00\x02SLFTSRGT"));
    let mut form = b"DSD ".to_vec();
    form.extend(chunk(b"FVER", &0x0105_0000u32.to_be_bytes()));
    form.extend(chunk(b"PROP", &prop));
    form.extend(chunk(b"DSD ", &[0x69; 4096]));
    form.extend(chunk(b"ID3 ", &tag));
    chunk(b"FRM8", &form)
}

/// Three seconds of 16-bit stereo silence.
fn wav() -> Vec<u8> {
    let data = 44_100 * 3 * 4;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(44_100u32.to_le_bytes());
    out.extend((44_100u32 * 4).to_le_bytes());
    out.extend(4u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((data as u32).to_le_bytes());
    out.extend(vec![0u8; data]);
    out
}

const SHEET: &str = "PERFORMER \"Singer feat. Band\"\nTITLE \"Sheet record\"\nFILE \"image.wav\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"First\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"Second\"\n    INDEX 01 00:01:00\n";

/// Polls until the editor is in that state.
fn until(chilpa: &mut Chilpa, state: &str) {
    let limit = Instant::now() + Duration::from_secs(20);
    while Instant::now() < limit {
        if chilpa.metadata_poll().state == state {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the editor never got to \"{state}\": {:?}", chilpa.metadata_view());
}

fn album_titled(chilpa: &mut Chilpa, title: &str) -> i64 {
    chilpa.albums_sorted(chilpa_api::AlbumSort::Title, 100, 0).into_iter().find(|a| a.title == title).map(|a| a.id).unwrap_or(0)
}

/// Opens the record, says its first track is by `artist` alone, and saves
/// that to its sidecar.
fn say_artists(chilpa: &mut Chilpa, album: i64, artist: &str, performers: &str) {
    assert!(chilpa.metadata_open(album, 0));
    until(chilpa, "ready");
    let first = chilpa.metadata_view().tracks[0].id;
    assert!(chilpa.metadata_set_mode("sidecar"));
    assert!(chilpa.metadata_set_track(first, "artists", artist));
    assert!(chilpa.metadata_set_track(first, "performers", performers));
    assert!(chilpa.metadata_save());
    until(chilpa, "closed");
    assert!(chilpa.metadata_view().error.is_empty(), "{}", chilpa.metadata_view().error);
}

/// The same bytes written again: the scan sees a changed file.
fn touch(path: &Path) {
    let bytes = std::fs::read(path).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn the_artists_field_saved_to_a_sidecar_files_the_track_under_them() {
    let dir = std::env::temp_dir().join("chilpa-api-metadata-artists");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("XDG_DATA_HOME", dir.join("data"));
    std::env::set_var("XDG_CONFIG_HOME", dir.join("config"));
    std::env::set_var("XDG_CACHE_HOME", dir.join("cache"));

    let music = dir.join("music");
    let dsd = music.join("Fused");
    std::fs::create_dir_all(&dsd).unwrap();
    std::fs::write(dsd.join("A1. Dopamine.dff"), dsdiff("Dopamine", 1)).unwrap();
    std::fs::write(dsd.join("A2. Wasted Again.dff"), dsdiff("Wasted Again", 2)).unwrap();
    let sheet = music.join("Image/image.cue");
    std::fs::create_dir_all(sheet.parent().unwrap()).unwrap();
    std::fs::write(sheet.with_file_name("image.wav"), wav()).unwrap();
    std::fs::write(&sheet, SHEET).unwrap();

    let mut chilpa = Chilpa::new();
    chilpa.scan(&music);
    let fused = album_titled(&mut chilpa, "Fused");
    let image = album_titled(&mut chilpa, "Sheet record");
    assert_ne!(fused, 0, "the DSDIFF record was scanned");
    assert_ne!(image, 0, "the sheet's record was scanned");
    assert_eq!(chilpa.credit_names("Lead feat. Guest"), ["Lead feat. Guest"]);
    assert_eq!(chilpa.credit_names("Singer feat. Band"), ["Singer feat. Band"]);

    // a_dsdiff_record_takes_its_artists_when_the_save_lands
    say_artists(&mut chilpa, fused, "Lead", "Lead; Guest");
    assert!(dsd.join(".chilpa.json").is_file());
    assert_eq!(chilpa.credit_names("Lead feat. Guest"), ["Lead"], "no scan in between");
    let rows = chilpa.album_track_rows(fused);
    assert!(rows.iter().all(|r| r.artist == "Lead feat. Guest"), "the credit is what the Artist field says");

    // a_sheet_s_track_takes_its_artists_when_the_save_lands
    say_artists(&mut chilpa, image, "Singer", "Singer; Band");
    assert!(music.join("Image/image.cue.chilpa.json").is_file(), "the sheet's own sidecar");
    assert_eq!(chilpa.credit_names("Singer feat. Band"), ["Singer"]);

    // a_scan_that_reads_them_again_keeps_it
    touch(&dsd.join("A1. Dopamine.dff"));
    touch(&dsd.join("A2. Wasted Again.dff"));
    touch(&sheet);
    let report = chilpa.scan(&music);
    assert!(report.read >= 4, "every track read again: {report:?}");
    assert_eq!(chilpa.credit_names("Lead feat. Guest"), ["Lead"]);
    assert_eq!(chilpa.credit_names("Singer feat. Band"), ["Singer"]);

    // an_emptied_artists_field_leaves_the_credit_whole_when_the_save_lands
    say_artists(&mut chilpa, fused, "", "");
    assert_eq!(chilpa.credit_names("Lead feat. Guest"), ["Lead feat. Guest"], "no scan in between");
    say_artists(&mut chilpa, image, "", "");
    assert_eq!(chilpa.credit_names("Singer feat. Band"), ["Singer feat. Band"]);

    // and_a_scan_that_reads_them_again_keeps_it_whole
    touch(&dsd.join("A1. Dopamine.dff"));
    touch(&dsd.join("A2. Wasted Again.dff"));
    touch(&sheet);
    let report = chilpa.scan(&music);
    assert!(report.read >= 4, "every track read again: {report:?}");
    assert_eq!(chilpa.credit_names("Lead feat. Guest"), ["Lead feat. Guest"]);
    assert_eq!(chilpa.credit_names("Singer feat. Band"), ["Singer feat. Band"]);

    let _ = std::fs::remove_dir_all(dir);
}
