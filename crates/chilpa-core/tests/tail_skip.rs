//! A Next in the last seconds of a track goes to the track after it.
//!
//! The source is read ahead of the device, two seconds for a file and ten
//! over the network, so it reaches its end that long before the device does.
//! A Next in those seconds was kept for the next track: the rest of the
//! track played, the next one was skipped at its start, and the one after it
//! played.

use chilpa_audio::format::{SampleFormat, StreamFormat};
use chilpa_audio::negotiate::{DeviceCaps, Policy};
use chilpa_audio::sink::{AudioSink, SinkError};
use chilpa_core::queue_playback::{play_queue_with, Controls, SharedQueue};
use std::cell::RefCell;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;

/// A second of 16 bit stereo at 44.1 kHz whose every sample is `mark`.
fn wav(name: &str, mark: i16) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("chilpa-tail-skip-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.wav"));
    let data = 44_100u32 * 4;
    let mut f = std::fs::File::create(&path).unwrap();
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&2u16.to_le_bytes()).unwrap();
    f.write_all(&44_100u32.to_le_bytes()).unwrap();
    f.write_all(&176_400u32.to_le_bytes()).unwrap();
    f.write_all(&4u16.to_le_bytes()).unwrap();
    f.write_all(&16u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&data.to_le_bytes()).unwrap();
    for _ in 0..44_100 * 2 {
        f.write_all(&mark.to_le_bytes()).unwrap();
    }
    path
}

/// A device that takes at most 1,024 frames every 10 ms: the source, read
/// two seconds ahead, reaches the end of a one second track long before the
/// device does. It keeps the left sample of every frame it takes.
#[derive(Clone)]
struct Paced(Rc<RefCell<Vec<i16>>>);

impl AudioSink for Paced {
    fn format(&self) -> StreamFormat {
        StreamFormat::new(SampleFormat::S16, 44_100, 2)
    }
    fn write(&mut self, frames: &[u8]) -> Result<usize, SinkError> {
        std::thread::sleep(std::time::Duration::from_millis(10));
        let taken = (frames.len() / 4).min(1_024);
        let mut heard = self.0.borrow_mut();
        for frame in frames[..taken * 4].chunks_exact(4) {
            heard.push(i16::from_le_bytes([frame[0], frame[1]]));
        }
        Ok(taken)
    }
    fn close(&mut self) -> Result<(), SinkError> {
        Ok(())
    }
}

fn caps() -> DeviceCaps {
    DeviceCaps { sample_rates: vec![44_100], formats: vec![SampleFormat::S16], channels: vec![2], probed: true }
}

#[test]
fn a_next_after_the_source_was_read_to_its_end_goes_to_the_next_track() {
    let paths = vec![wav("first", 1_000), wav("second", 2_000), wav("third", 3_000)];
    let controls = Controls::new();
    let asked = controls.skip.clone();
    let heard = Rc::new(RefCell::new(Vec::new()));
    let device = Rc::clone(&heard);
    let mut skipped = false;
    let results = play_queue_with(
        &SharedQueue::new(paths.clone()),
        &caps(),
        Policy::BitPerfect,
        &controls,
        |_| Ok(Paced(Rc::clone(&device))),
        &mut |_, _, _| {},
        &mut |index, progress| {
            // Sixteen blocks in, at least 160 ms: a one second file was read
            // to its end into its two seconds ahead long before.
            if index == 0 && !skipped && progress.delivered >= 16 * 1_024 {
                asked.skip();
                skipped = true;
            }
        },
    )
    .expect("the queue plays");
    assert!(skipped);
    let frames: Vec<u64> = results.iter().map(|result| result.frames()).collect();
    assert_eq!(frames.len(), 3, "each track had its turn: {frames:?}");
    assert!(frames[0] < 44_100, "the first is left where the Next came: {frames:?}");
    assert_eq!(frames[1], 44_100, "the second plays whole: {frames:?}");
    assert_eq!(frames[2], 44_100, "the third plays whole: {frames:?}");
    let heard = heard.borrow();
    let next = heard.get(frames[0] as usize).copied();
    assert_eq!(next, Some(2_000), "the second is what was heard after the first");
    if let Some(dir) = paths[0].parent() {
        let _ = std::fs::remove_dir_all(dir);
    }
}
