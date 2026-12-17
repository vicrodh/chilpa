//! A track of a CUE sheet plays its range of the audio file and nothing else.
//!
//! Written against the public queue only, so it runs on the code from before
//! CUE support to show what it caught: there, `cue:<sheet>#<n>` was no file.

use chilpa_audio::format::{SampleFormat, StreamFormat};
use chilpa_audio::negotiate::{DeviceCaps, Policy};
use chilpa_audio::sink::{AudioSink, SinkError};
use chilpa_core::queue_playback::{play_queue_with, Controls, SharedQueue};
use std::cell::RefCell;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;

const RATE: u32 = 44_100;
const FRAMES: u32 = 132_300;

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

fn write_ramp(path: &std::path::Path) {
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

#[test]
fn a_cue_track_opened_by_its_path_gets_only_its_range() {
    let dir = tempfile::tempdir().unwrap();
    write_ramp(&dir.path().join("image.wav"));
    // Three seconds: track 1 from 0:00, track 2 from 1 s, track 3 from 2 s.
    let sheet = dir.path().join("image.cue");
    std::fs::write(
        &sheet,
        "FILE \"image.wav\" WAVE\n TRACK 01 AUDIO\n  INDEX 01 00:00:00\n TRACK 02 AUDIO\n  INDEX 01 00:01:00\n TRACK 03 AUDIO\n  INDEX 01 00:02:00\n",
    )
    .unwrap();
    let track: PathBuf = format!("cue:{}#2", sheet.display()).into();

    let cap = Capture::default();
    let caps = DeviceCaps { sample_rates: vec![RATE], formats: vec![SampleFormat::S16, SampleFormat::S24In32], channels: vec![2], probed: true };
    play_queue_with(
        &SharedQueue::new(vec![track]),
        &caps,
        Policy::BitPerfect,
        &Controls::new(),
        |_| Ok(cap.clone()),
        &mut |_, _, _| {},
        &mut |_, _| {},
    )
    .expect("the queue runs");

    let samples = cap.0.borrow().clone();
    let left: Vec<i16> = samples.iter().step_by(2).copied().collect();
    let expected: Vec<i16> = (u64::from(RATE)..2 * u64::from(RATE)).map(|i| (i % 30_000) as i16).collect();
    assert_eq!(left.len(), expected.len(), "one second of audio came out: track 2 and nothing else");
    assert_eq!(left, expected, "and it is the second second of the file");
}
