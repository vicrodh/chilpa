//! The tracks of a CUE sheet in a queue, each on its own.
//!
//! One audio file is cut into tracks by a sheet. A track is
//! `cue:<sheet>#<number>`: it plays only its range of the file, and two
//! neighbours play back to back as the file does.

use chilpa_audio::format::{SampleFormat, StreamFormat};
use chilpa_audio::negotiate::{DeviceCaps, Policy};
use chilpa_audio::sink::{AudioSink, SinkError};
use chilpa_core::cue_tracks;
use chilpa_core::queue_playback::{play_queue_with, Controls, SharedQueue};
use std::cell::RefCell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const RATE: u32 = 44_100;
/// Four seconds of ramp.
const FRAMES: u32 = 176_400;

#[derive(Clone, Default)]
struct Capture(Rc<RefCell<Vec<i16>>>);

impl AudioSink for Capture {
    fn format(&self) -> StreamFormat {
        StreamFormat::new(SampleFormat::S16, RATE, 2)
    }
    fn write(&mut self, frames: &[u8]) -> Result<usize, SinkError> {
        let mut m = self.0.borrow_mut();
        for pair in frames.chunks_exact(2) {
            m.push(i16::from_le_bytes([pair[0], pair[1]]));
        }
        Ok(frames.len() / 4)
    }
    fn close(&mut self) -> Result<(), SinkError> {
        Ok(())
    }
}

fn write_ramp(path: &Path) {
    let data = FRAMES * 4;
    let mut f = std::fs::File::create(path).unwrap();
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&2u16.to_le_bytes()).unwrap();
    f.write_all(&RATE.to_le_bytes()).unwrap();
    f.write_all(&(RATE * 4).to_le_bytes()).unwrap();
    f.write_all(&4u16.to_le_bytes()).unwrap();
    f.write_all(&16u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&data.to_le_bytes()).unwrap();
    for i in 0..FRAMES {
        let v = (i % 30_000) as i16;
        f.write_all(&v.to_le_bytes()).unwrap();
        f.write_all(&(-v).to_le_bytes()).unwrap();
    }
}

/// An image and its sheet: track 1 from 0:00, track 2 from 0:01 with a
/// pregap before it, track 3 from 0:02 and 30 frames of 1/75 s.
fn album() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    write_ramp(&dir.path().join("image.wav"));
    let sheet = dir.path().join("image.cue");
    std::fs::write(
        &sheet,
        "PERFORMER \"The Band\"\nTITLE \"The Album\"\nFILE \"image.wav\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"One\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"Two\"\n    INDEX 00 00:00:70\n    INDEX 01 00:01:00\n  TRACK 03 AUDIO\n    TITLE \"Three\"\n    INDEX 01 00:02:30\n",
    )
    .unwrap();
    (dir, sheet)
}

fn caps() -> DeviceCaps {
    DeviceCaps { sample_rates: vec![RATE], formats: vec![SampleFormat::S16, SampleFormat::S24In32], channels: vec![2], probed: true }
}

fn play(tracks: &[PathBuf]) -> (Vec<i16>, usize) {
    let cap = Capture::default();
    let mut opens = 0;
    play_queue_with(
        &SharedQueue::new(tracks.to_vec()),
        &caps(),
        Policy::BitPerfect,
        &Controls::new(),
        |_| {
            opens += 1;
            Ok(cap.clone())
        },
        &mut |_, _, _| {},
        &mut |_, _| {},
    )
    .expect("the queue runs");
    let samples = cap.0.borrow().clone();
    (samples, opens)
}

fn left(samples: &[i16]) -> Vec<i16> {
    samples.iter().step_by(2).copied().collect()
}

fn ramp_of(from: u64, to: u64) -> Vec<i16> {
    (from..to).map(|i| (i % 30_000) as i16).collect()
}

#[test]
fn a_track_of_a_sheet_plays_only_its_range() {
    let (_dir, sheet) = album();
    // Track 2: from 1 s to the start of track 3, 2 s and 30/75 s.
    let (start, end) = (u64::from(RATE), 2 * u64::from(RATE) + 30 * 588);
    let (samples, opens) = play(&[cue_tracks::path_of(&sheet, 2)]);
    assert_eq!(opens, 1);
    assert_eq!(samples.len() as u64, (end - start) * 2, "only the frames of track 2 came out");
    assert_eq!(left(&samples), ramp_of(start, end), "from the start of track 2 to the start of track 3");
}

#[test]
fn the_last_track_runs_to_the_end_of_the_file() {
    let (_dir, sheet) = album();
    let start = 2 * u64::from(RATE) + 30 * 588;
    let (samples, _) = play(&[cue_tracks::path_of(&sheet, 3)]);
    assert_eq!(left(&samples), ramp_of(start, u64::from(FRAMES)));
}

#[test]
fn adjacent_cue_tracks_match_the_whole_file_byte_for_byte() {
    let (_dir, sheet) = album();
    let tracks: Vec<_> = (1..=3).map(|n| cue_tracks::path_of(&sheet, n)).collect();
    let (samples, opens) = play(&tracks);
    assert_eq!(opens, 1, "the device was opened once: the tracks joined with no gap");
    assert_eq!(left(&samples), ramp_of(0, u64::from(FRAMES)), "no frame lost, repeated or added at the joins");
}

#[test]
fn a_sheet_in_a_queue_becomes_its_tracks() {
    let (_dir, sheet) = album();
    let other = PathBuf::from("/music/other.flac");
    let expanded = chilpa_core::track_containers::expand(&[other.clone(), sheet.clone()]);
    assert_eq!(expanded, vec![other, cue_tracks::path_of(&sheet, 1), cue_tracks::path_of(&sheet, 2), cue_tracks::path_of(&sheet, 3)]);
}
