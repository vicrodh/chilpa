//! Playing a frame range of a file: what a CUE sheet's track is.
//!
//! A WAV is written whose frame N carries N, so the first frame out of a
//! range says where it started, and the last, where it stopped.

use chilpa_decode::{Block, Decoded};
use std::io::Write;
use std::path::{Path, PathBuf};

const RATE: u32 = 44_100;
const FRAMES: u32 = 100_000;

fn write_ramp(path: &Path, frames: u32) {
    let data_len = frames * 4;
    let mut f = std::fs::File::create(path).unwrap();
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data_len).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    for part in [16u32.to_le_bytes().as_slice(), &1u16.to_le_bytes(), &2u16.to_le_bytes(), &RATE.to_le_bytes(), &(RATE * 4).to_le_bytes(), &4u16.to_le_bytes(), &16u16.to_le_bytes()] {
        f.write_all(part).unwrap();
    }
    f.write_all(b"data").unwrap();
    f.write_all(&data_len.to_le_bytes()).unwrap();
    for i in 0..frames {
        // Left: the frame number modulo 30,000, right: its negation.
        let v = (i % 30_000) as i16;
        f.write_all(&v.to_le_bytes()).unwrap();
        f.write_all(&(-v).to_le_bytes()).unwrap();
    }
}

fn ramp(dir: &tempfile::TempDir) -> PathBuf {
    let path = dir.path().join("image.wav");
    write_ramp(&path, FRAMES);
    path
}

/// Every sample a decoder delivers, interleaved.
fn drain(decoded: &mut Decoded) -> Vec<i32> {
    let mut out = Vec::new();
    while let Some(block) = decoded.next_block().unwrap() {
        let Block::Int { data, .. } = block else { panic!("the WAV is integer") };
        out.extend(data);
    }
    out
}

#[test]
fn a_range_delivers_exactly_its_frames() {
    let dir = tempfile::tempdir().unwrap();
    let path = ramp(&dir);
    for (start, end) in [(0u64, 1u64), (0, 5_000), (7, 8), (12_345, 67_890), (99_999, 100_000), (4_096, 8_192), (4_095, 4_097)] {
        let mut range = Decoded::open_range(&path, start, Some(end)).unwrap();
        assert_eq!(range.frame_count(), Some(end - start));
        let samples = drain(&mut range);
        assert_eq!(samples.len() as u64, (end - start) * 2, "{start}..{end}");
        for (i, frame) in samples.chunks(2).enumerate() {
            let n = start + i as u64;
            assert_eq!(frame, [(n % 30_000) as i32, -((n % 30_000) as i32)], "frame {n} of {start}..{end}");
        }
    }
}

#[test]
fn a_range_without_an_end_runs_to_the_end_of_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = ramp(&dir);
    let mut range = Decoded::open_range(&path, 90_000, None).unwrap();
    assert_eq!(range.frame_count(), Some(10_000));
    assert_eq!(drain(&mut range).len(), 20_000);
}

#[test]
fn two_ranges_that_meet_make_the_whole_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = ramp(&dir);
    let whole = drain(&mut Decoded::open(&path).unwrap());
    assert_eq!(whole.len(), FRAMES as usize * 2);
    for cut in [1u64, 588, 4_096, 44_100, 51_001, 99_999] {
        let mut joined = drain(&mut Decoded::open_range(&path, 0, Some(cut)).unwrap());
        joined.extend(drain(&mut Decoded::open_range(&path, cut, None).unwrap()));
        assert!(joined == whole, "two ranges cut at {cut} are not the file");
    }
    // Three tracks.
    let mut three = Vec::new();
    for (start, end) in [(0, Some(33_333)), (33_333, Some(70_000)), (70_000, None)] {
        three.extend(drain(&mut Decoded::open_range(&path, start, end).unwrap()));
    }
    assert!(three == whole);
}

#[test]
fn a_seek_in_a_range_counts_from_its_start_and_is_exact() {
    let dir = tempfile::tempdir().unwrap();
    let path = ramp(&dir);
    let mut range = Decoded::open_range(&path, 20_000, Some(60_000)).unwrap();
    for at in [0u64, 1, 10_000, 39_999, 5, 0] {
        let plan = range.seek_to_frame(at).unwrap();
        assert!(plan.is_exact(), "the range drops what it lands ahead by");
        let rest = drain(&mut range);
        assert_eq!(rest.len() as u64, (40_000 - at) * 2, "seek to {at}");
        let n = 20_000 + at;
        assert_eq!(rest[0], (n % 30_000) as i32, "the first frame after a seek to {at}");
        // Its end did not move.
        let last = 59_999u64;
        assert_eq!(rest[rest.len() - 2], (last % 30_000) as i32);
    }
    // Past the end is the end.
    range.seek_to_frame(1_000_000).unwrap();
    assert!(drain(&mut range).is_empty());
}

#[test]
fn a_range_has_no_encoder_delay_or_padding_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let path = ramp(&dir);
    let range = Decoded::open_range(&path, 10, Some(20)).unwrap();
    assert_eq!((range.encoder_delay(), range.encoder_padding()), (0, 0));
}

#[test]
fn a_range_that_ends_before_it_starts_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = ramp(&dir);
    assert!(Decoded::open_range(&path, 10, Some(9)).is_err());
}

#[test]
fn ranges_of_a_compressed_file_deliver_their_frames_too() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/offline/silence.flac");
    let whole = drain(&mut Decoded::open(&fixture).unwrap()).len() / 2;
    assert!(whole > 4_000, "the fixture is a second of silence");
    let cut = 1_234u64;
    let first = drain(&mut Decoded::open_range(&fixture, 0, Some(cut)).unwrap());
    let second = drain(&mut Decoded::open_range(&fixture, cut, None).unwrap());
    assert_eq!(first.len() as u64, cut * 2);
    assert_eq!(first.len() + second.len(), whole * 2);
}
