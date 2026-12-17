//! How long it takes to reach the first block of a CUE track against a
//! normal file, on a 30-minute image. Heavy, so it only runs on request:
//!
//! `cargo test -p chilpa-core --test cue_switch_cost -- --ignored --nocapture`
//!
//! The numbers print; the assertions only say a CUE switch costs no more
//! than a small multiple of a normal file's, plus a floor for timer noise.

use chilpa_core::cue_tracks::{open_decoder, path_of};
use chilpa_decode::Decoded;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const RATE: u32 = 44_100;
const MINUTES: u32 = 30;
const FRAMES: u32 = MINUTES * 60 * RATE;

fn write_wav(path: &Path) {
    let data = FRAMES * 4;
    let mut f = BufWriter::new(std::fs::File::create(path).unwrap());
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    for part in [16u32.to_le_bytes().as_slice(), &1u16.to_le_bytes(), &2u16.to_le_bytes(), &RATE.to_le_bytes(), &(RATE * 4).to_le_bytes(), &4u16.to_le_bytes(), &16u16.to_le_bytes()] {
        f.write_all(part).unwrap();
    }
    f.write_all(b"data").unwrap();
    f.write_all(&data.to_le_bytes()).unwrap();
    for i in 0..FRAMES {
        let v = ((i % 3000) as i16 - 1500) * 8;
        f.write_all(&v.to_le_bytes()).unwrap();
        f.write_all(&v.to_le_bytes()).unwrap();
    }
    f.flush().unwrap();
}

/// A sheet cutting `audio` into one track a minute.
fn sheet(dir: &Path, audio: &str) -> PathBuf {
    let mut text = format!("FILE \"{audio}\" WAVE\n");
    for n in 0..MINUTES {
        text.push_str(&format!(" TRACK {:02} AUDIO\n  INDEX 01 {:02}:00:00\n", n + 1, n));
    }
    let path = dir.join("image.cue");
    std::fs::write(&path, text).unwrap();
    path
}

fn first_block(mut d: Decoded) -> Duration {
    let started = Instant::now();
    d.next_block().unwrap().expect("a block");
    started.elapsed()
}

/// Median of seven runs, each a fresh open to the first block.
fn median(mut run: impl FnMut() -> Duration) -> Duration {
    let mut all: Vec<Duration> = (0..7).map(|_| run()).collect();
    all.sort();
    all[3]
}

fn measure(label: &str, audio: &Path, sheet_path: &Path) -> (Duration, Duration) {
    let plain = median(|| {
        let t = Instant::now();
        let d = Decoded::open(audio).unwrap();
        let open = t.elapsed();
        open + first_block(d)
    });
    let late = path_of(sheet_path, MINUTES as u16);
    // The first track started from an image reads its tags; the ones after
    // it, in the same image, reuse them.
    let cold = {
        let t = Instant::now();
        let d = open_decoder(&late).unwrap();
        let open = t.elapsed();
        open + first_block(d)
    };
    println!("{label}: first CUE track of an image (tags read) {cold:?}");
    let cue_late = median(|| {
        let t = Instant::now();
        let d = open_decoder(&late).unwrap();
        let open = t.elapsed();
        open + first_block(d)
    });
    let first = path_of(sheet_path, 1);
    let cue_first = median(|| {
        let t = Instant::now();
        let d = open_decoder(&first).unwrap();
        let open = t.elapsed();
        open + first_block(d)
    });
    // Seeking: a normal file to minute 20, against a track to 20 s inside it.
    let seek_plain = median(|| {
        let mut d = Decoded::open(audio).unwrap();
        let t = Instant::now();
        d.seek_to_frame(u64::from(RATE) * 20 * 60).unwrap();
        d.next_block().unwrap();
        t.elapsed()
    });
    let mid = path_of(sheet_path, 10);
    let seek_cue = median(|| {
        let mut d = open_decoder(&mid).unwrap();
        let t = Instant::now();
        d.seek_to_frame(u64::from(RATE) * 20).unwrap();
        d.next_block().unwrap();
        t.elapsed()
    });
    println!("{label}: normal file open+first block {plain:?}; CUE track 1 {cue_first:?}; CUE track {MINUTES} (at {}:00) {cue_late:?}", MINUTES - 1);
    println!("{label}: seek+first block, normal file to 20:00 {seek_plain:?}; inside a CUE track to +20 s {seek_cue:?}");
    (plain.max(seek_plain), cue_late.max(cue_first).max(seek_cue))
}

#[test]
#[ignore = "heavy: writes a 30-minute file"]
fn switching_to_a_cue_track_costs_what_opening_a_file_costs() {
    let dir = tempfile::tempdir_in(std::env::var("CUE_BENCH_DIR").unwrap_or_else(|_| std::env::temp_dir().display().to_string())).unwrap();
    let wav = dir.path().join("image.wav");
    write_wav(&wav);
    let cue = sheet(dir.path(), "image.wav");
    let (normal, cut) = measure("wav", &wav, &cue);
    assert!(cut <= normal * 3 + Duration::from_millis(20), "a CUE switch ({cut:?}) is far slower than a plain open ({normal:?})");

    // The same image as FLAC, when an encoder is on the machine.
    let flac = dir.path().join("image.flac");
    let encoded = std::process::Command::new("flac").args(["-s", "-f", "-o"]).arg(&flac).arg(&wav).status();
    if matches!(encoded, Ok(status) if status.success()) {
        let cue = sheet(dir.path(), "image.flac");
        let (normal, cut) = measure("flac", &flac, &cue);
        assert!(cut <= normal * 3 + Duration::from_millis(20), "a CUE switch ({cut:?}) is far slower than a plain open ({normal:?})");
    } else {
        println!("flac: no encoder on this machine, skipped");
    }
}
