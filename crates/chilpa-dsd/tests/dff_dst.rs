//! A DSDIFF compressed with DST, read end to end.

mod dst_fixture;

use chilpa_dsd::{Container, DffReader, DsdError, DsdSource, Media};
use dst_fixture::*;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const PER_FRAME: u64 = RATE as u64 / 75;

/// Every block of a reader, joined per channel.
fn drain(reader: &mut dyn DsdSource) -> Vec<Vec<u8>> {
    let channels = usize::from(reader.info().channels);
    let mut out = vec![Vec::new(); channels];
    while let Some(block) = reader.next_block().unwrap() {
        assert_eq!(block.len(), channels);
        for (c, bytes) in block.into_iter().enumerate() {
            out[c].extend(bytes);
        }
    }
    out
}

fn open(build: &Build, name: &str) -> (DffReader, Fixture) {
    let (bytes, _) = bytes(build);
    let fixture = Fixture::new(name, &bytes);
    (DffReader::open(&fixture.0).unwrap(), fixture)
}

fn refused(build: &Build, name: &str) -> DsdError {
    let (bytes, _) = bytes(build);
    let fixture = Fixture::new(name, &bytes);
    DffReader::open(&fixture.0).err().expect("the file is refused")
}

#[test]
fn every_byte_of_every_channel_comes_out_as_it_went_in() {
    for crc in [false, true] {
        let build = Build { crc, ..Build::stereo(6) };
        let (mut reader, _file) = open(&build, if crc { "all-crc" } else { "all" });
        let info = reader.info().clone();
        assert_eq!((info.dsd_rate_hz, info.channels), (RATE, 2));
        assert_eq!(info.samples, 6 * PER_FRAME, "the frame count of FRTE, 75 a second");
        let got = drain(&mut reader);
        for c in 0..2 {
            assert_eq!(got[c], channel_bytes(&build, c), "channel {c}, crc {crc}");
        }
        assert!(reader.next_block().unwrap().is_none());
    }
}

#[test]
fn six_channels_and_a_faster_rate_come_out_per_channel_too() {
    for (channels, rate) in [(1usize, RATE), (6, RATE), (2, RATE * 2), (2, RATE * 4)] {
        let build = Build { channels, rate, ..Build::stereo(3) };
        let (mut reader, _file) = open(&build, &format!("layout-{channels}-{rate}"));
        let got = drain(&mut reader);
        assert_eq!(got.len(), channels);
        for c in 0..channels {
            assert_eq!(got[c], channel_bytes(&build, c), "{channels} channels at {rate}, channel {c}");
        }
    }
}

#[test]
fn a_dsdiff_read_from_a_server_reads_as_the_file_does() {
    let build = Build { index: Index::Payload, crc: true, ..Build::stereo(5) };
    let (bytes, _) = bytes(&build);
    let fixture = Fixture::new("media", &bytes);
    let mut media = Cursor::new(bytes);
    assert_eq!(Container::of(&mut media).unwrap(), Some(Container::Dff));
    let mut remote = Container::Dff.read(Box::new(media)).unwrap();
    let mut local = DffReader::open(&fixture.0).unwrap();
    assert_eq!(remote.info(), local.info());
    assert_eq!(drain(remote.as_mut()), drain(&mut local));
}

/// The ways a file can say where its frames are, and the file without a word.
const INDEXES: [(&str, Index); 6] = [
    ("odd", Index::Odd),
    ("none", Index::None),
    ("payload", Index::Payload),
    ("header", Index::Header),
    ("garbage", Index::Garbage),
    ("short", Index::Short),
];

#[test]
fn a_seek_lands_on_the_frame_whatever_the_index_says() {
    for (name, index) in INDEXES {
        for crc in [false, true] {
            let build = Build { index, crc, ..Build::stereo(8) };
            let (mut reader, _file) = open(&build, &format!("seek-{name}-{crc}"));
            let frame = |n: u32, c: usize| channel_bytes(&build, c)[n as usize * FRAME_BYTES..(n as usize + 1) * FRAME_BYTES].to_vec();
            let first = |reader: &mut DffReader, n: u32| {
                let block = reader.next_block().unwrap().unwrap();
                assert_eq!(block[0], frame(n, 0), "{name} crc {crc}: left of frame {n}");
                assert_eq!(block[1], frame(n, 1), "{name} crc {crc}: right of frame {n}");
            };
            // Into the middle of a frame lands on its start.
            assert_eq!(reader.seek(5 * PER_FRAME + 77).unwrap(), Some(5 * PER_FRAME), "{name}");
            first(&mut reader, 5);
            first(&mut reader, 6);
            // Back, to the start, forward again, and to a frame never passed.
            assert_eq!(reader.seek(2 * PER_FRAME).unwrap(), Some(2 * PER_FRAME));
            first(&mut reader, 2);
            assert_eq!(reader.seek(0).unwrap(), Some(0));
            first(&mut reader, 0);
            assert_eq!(reader.seek(7 * PER_FRAME).unwrap(), Some(7 * PER_FRAME));
            first(&mut reader, 7);
            assert!(reader.next_block().unwrap().is_none(), "{name}: frame 7 is the last");
            // Past the end is the end.
            assert_eq!(reader.seek(u64::MAX).unwrap(), Some(8 * PER_FRAME));
            assert!(reader.next_block().unwrap().is_none());
            // And a seek out of the end plays again.
            assert_eq!(reader.seek(PER_FRAME).unwrap(), Some(PER_FRAME));
            first(&mut reader, 1);
        }
    }
}

#[test]
fn the_end_of_the_file_before_the_end_of_the_frames_is_an_error() {
    let build = Build::stereo(6);
    let (bytes, headers) = bytes(&build);
    // Cut in the middle of frame 3's data.
    let fixture = Fixture::new("cut", &bytes[..headers[3] + 100]);
    let mut reader = DffReader::open(&fixture.0).unwrap();
    for _ in 0..3 {
        assert!(reader.next_block().unwrap().is_some());
    }
    assert!(
        matches!(reader.next_block(), Err(DsdError::Open(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof),
        "missing audio must reach the playback error path"
    );
}

#[test]
fn fewer_frames_than_the_count_says_is_an_error_and_not_the_end() {
    let build = Build { counted_frames: Some(9), ..Build::stereo(6) };
    let (mut reader, _file) = open(&build, "few");
    for _ in 0..6 {
        assert!(reader.next_block().unwrap().is_some());
    }
    assert!(matches!(reader.next_block(), Err(DsdError::Corrupt(_))), "the track would have ended as if played");
    // A seek past the frames there are does not end up there either.
    let (mut reader, _file) = open(&build, "few-seek");
    assert!(reader.seek(8 * PER_FRAME).is_err());
}

#[test]
fn a_frame_that_does_not_decode_is_an_error_and_never_the_silence_the_decoder_leaves() {
    let build = Build::stereo(4);
    let (mut bytes, headers) = bytes(&build);
    // Not coded, but with stuffing bits that are not zero: the decoder
    // refuses it and leaves a frame of 0x55.
    bytes[headers[2] + 12] = 0x03;
    let fixture = Fixture::new("bad-frame", &bytes);
    let mut reader = DffReader::open(&fixture.0).unwrap();
    assert!(reader.next_block().unwrap().is_some());
    assert!(reader.next_block().unwrap().is_some());
    assert!(matches!(reader.next_block(), Err(DsdError::Corrupt(_))));
}

#[test]
fn the_compression_a_file_names_and_the_audio_chunk_it_holds_must_agree() {
    let wrong = Build { compression: *b"DSD ", ..Build::stereo(2) };
    assert!(matches!(refused(&wrong, "cmpr-dsd-chunk-dst"), DsdError::Corrupt(_)));
    let wrong = Build { audio: *b"DSD ", ..Build::stereo(2) };
    assert!(matches!(refused(&wrong, "cmpr-dst-chunk-dsd"), DsdError::Corrupt(_)));
}

#[test]
fn a_frame_rate_of_zero_is_damage_and_another_one_is_not_supported() {
    let zero = Build { frame_rate: 0, ..Build::stereo(2) };
    assert!(matches!(refused(&zero, "rate-zero"), DsdError::Corrupt(_)));
    let other = Build { frame_rate: 60, ..Build::stereo(2) };
    assert!(matches!(refused(&other, "rate-60"), DsdError::Unsupported(_)));
}

/// A medium that counts what is asked of it, as a server's would cost.
struct Counting {
    inner: Cursor<Vec<u8>>,
    reads: Arc<AtomicUsize>,
    bytes: Arc<AtomicUsize>,
    seeks: Arc<AtomicUsize>,
}

impl Read for Counting {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.bytes.fetch_add(n, Ordering::Relaxed);
        Ok(n)
    }
}

impl Seek for Counting {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.seeks.fetch_add(1, Ordering::Relaxed);
        self.inner.seek(to)
    }
}

#[test]
fn finding_a_frame_without_an_index_walks_the_headers_once_through_a_buffer() {
    const FRAMES: u32 = 300;
    let build = Build::stereo(FRAMES);
    let (bytes, _) = bytes(&build);
    let file_len = bytes.len();
    let counters = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let media: Box<dyn Media> =
        Box::new(Counting { inner: Cursor::new(bytes), reads: counters.0.clone(), bytes: counters.1.clone(), seeks: counters.2.clone() });
    let mut reader = DffReader::read(media).unwrap();
    let (reads, bytes_read, seeks) = (|| counters.0.load(Ordering::Relaxed), || counters.1.load(Ordering::Relaxed), || counters.2.load(Ordering::Relaxed));

    let (seeks_before, bytes_before) = (seeks(), bytes_read());
    assert_eq!(reader.seek(250 * PER_FRAME).unwrap(), Some(250 * PER_FRAME));
    let walk_seeks = seeks() - seeks_before;
    assert!(walk_seeks < 60, "{walk_seeks} seeks to walk 250 headers: a seek for each would be 250");
    assert!(bytes_read() - bytes_before <= file_len, "the walk reads forward, never more than the file");

    // Everything passed is known: seeks to it read nothing at all.
    let (reads_before, bytes_before) = (reads(), bytes_read());
    for frame in [3u64, 120, 249, 250, 7] {
        assert_eq!(reader.seek(frame * PER_FRAME).unwrap(), Some(frame * PER_FRAME));
    }
    assert_eq!(reads(), reads_before, "an indexed frame is a lookup");
    assert_eq!(bytes_read(), bytes_before);

    // Further on, the walk goes on from where it stopped and not from the start.
    let bytes_before = bytes_read();
    assert_eq!(reader.seek(299 * PER_FRAME).unwrap(), Some(299 * PER_FRAME));
    let further = bytes_read() - bytes_before;
    assert!(further < file_len / 4, "{further} bytes for the last 49 of 300 frames");
    let block = reader.next_block().unwrap().unwrap();
    assert_eq!(block[0], channel_bytes(&build, 0)[299 * FRAME_BYTES..300 * FRAME_BYTES]);
}

#[test]
fn an_index_that_holds_up_needs_no_walk() {
    for index in [Index::Payload, Index::Header] {
        let build = Build { index, ..Build::stereo(300) };
        let (bytes, _) = bytes(&build);
        let file_len = bytes.len();
        let counters = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let media: Box<dyn Media> =
            Box::new(Counting { inner: Cursor::new(bytes), reads: counters.0.clone(), bytes: counters.1.clone(), seeks: counters.2.clone() });
        let mut reader = DffReader::read(media).unwrap();
        let before = counters.1.load(Ordering::Relaxed);
        assert_eq!(reader.seek(290 * PER_FRAME).unwrap(), Some(290 * PER_FRAME));
        let spent = counters.1.load(Ordering::Relaxed) - before;
        assert!(spent < file_len / 8, "{spent} of {file_len} bytes to find a frame the index names");
        let block = reader.next_block().unwrap().unwrap();
        assert_eq!(block[1], channel_bytes(&build, 1)[290 * FRAME_BYTES..291 * FRAME_BYTES]);
    }
}

#[test]
fn a_frame_larger_than_any_frame_is_refused_before_it_is_read() {
    let mut payloads = vec![vec![0u8; 9409]];
    payloads.push(vec![0u8; 100_000]);
    let build = Build { payloads: Some(payloads), ..Build::stereo(2) };
    let (mut reader, _file) = open(&build, "huge-frame");
    assert!(reader.next_block().unwrap().is_some());
    assert!(matches!(reader.next_block(), Err(DsdError::Corrupt(_))));
    let build = Build { payloads: Some(vec![Vec::new(), vec![0u8; 9409]]), ..Build::stereo(2) };
    let (mut reader, _file) = open(&build, "empty-frame");
    assert!(matches!(reader.next_block(), Err(DsdError::Corrupt(_))), "a frame of no bytes is no frame");
}

#[test]
fn a_frame_size_that_runs_past_everything_is_refused_without_allocating_it() {
    let build = Build::stereo(3);
    let (mut bytes, headers) = bytes(&build);
    bytes[headers[1] + 4..headers[1] + 12].copy_from_slice(&u64::MAX.to_be_bytes());
    let fixture = Fixture::new("size-max", &bytes);
    let mut reader = DffReader::open(&fixture.0).unwrap();
    assert!(reader.next_block().unwrap().is_some());
    assert!(matches!(reader.next_block(), Err(DsdError::Corrupt(_))));
    // The seek that has to walk over it says the same.
    let mut reader = DffReader::open(&fixture.0).unwrap();
    assert!(matches!(reader.seek(2 * PER_FRAME), Err(DsdError::Corrupt(_))));
}

#[test]
fn a_frame_count_chunk_too_short_to_count_is_refused() {
    let build = Build::stereo(2);
    let (mut bytes, headers) = bytes(&build);
    // FRTE is the 18 bytes before the first frame.
    let count_chunk = headers[0] - 18;
    bytes[count_chunk + 4..count_chunk + 12].copy_from_slice(&4u64.to_be_bytes());
    let fixture = Fixture::new("short-count", &bytes);
    assert!(matches!(DffReader::open(&fixture.0), Err(DsdError::Corrupt(_))));
}

#[test]
fn a_file_with_no_frame_count_is_refused() {
    let build = Build::stereo(2);
    let (mut bytes, headers) = bytes(&build);
    let count_chunk = headers[0] - 18;
    bytes[count_chunk..count_chunk + 4].copy_from_slice(b"JUNK");
    let fixture = Fixture::new("no-count", &bytes);
    assert!(matches!(DffReader::open(&fixture.0), Err(DsdError::Corrupt(_))));
}

#[test]
fn a_dst_chunk_with_no_frames_is_a_track_with_no_samples() {
    let build = Build { audio: *b"DST ", ..Build::stereo(0) };
    let (bytes, _) = bytes(&build);
    let fixture = Fixture::new("no-frames", &bytes);
    let mut reader = DffReader::open(&fixture.0).expect("zero frames is a track with no samples");
    assert_eq!(reader.info().samples, 0);
    assert!(reader.next_block().unwrap().is_none());
}

#[test]
fn a_count_of_zero_over_frames_that_are_there_is_damage() {
    let build = Build { counted_frames: Some(0), ..Build::stereo(3) };
    assert!(matches!(refused(&build, "zero-over-frames"), DsdError::Corrupt(_)));
}

#[test]
fn a_last_frame_whose_pad_byte_is_outside_the_chunk_still_ends_cleanly() {
    for index in [Index::None, Index::Payload] {
        let build = Build { bare_last_pad: true, index, ..Build::stereo(4) };
        let (mut reader, _file) = open(&build, "bare-pad");
        let got = drain(&mut reader);
        for c in 0..2 {
            assert_eq!(got[c], channel_bytes(&build, c), "channel {c}");
        }
        assert_eq!(reader.seek(3 * PER_FRAME).unwrap(), Some(3 * PER_FRAME));
        let block = reader.next_block().unwrap().unwrap();
        assert_eq!(block[0], channel_bytes(&build, 0)[3 * FRAME_BYTES..]);
        assert!(reader.next_block().unwrap().is_none());
    }
}

#[test]
fn a_walk_out_of_time_leaves_the_source_where_it_was_and_keeps_what_it_passed() {
    let build = Build::stereo(40);
    let (mut reader, _file) = open(&build, "budget");
    let frame = |n: usize, c: usize| channel_bytes(&build, c)[n * FRAME_BYTES..(n + 1) * FRAME_BYTES].to_vec();
    for n in 0..2 {
        assert_eq!(reader.next_block().unwrap().unwrap()[0], frame(n, 0));
    }
    reader.set_walk_budget(std::time::Duration::ZERO);
    assert_eq!(reader.seek(30 * PER_FRAME).unwrap(), None, "it cannot move: it goes on from where it was");
    let block = reader.next_block().unwrap().unwrap();
    assert_eq!((block[0].clone(), block[1].clone()), (frame(2, 0), frame(2, 1)), "playing goes on at the next frame");
    // Indexed ground is still a lookup without time.
    assert_eq!(reader.seek(PER_FRAME).unwrap(), Some(PER_FRAME));
    assert_eq!(reader.next_block().unwrap().unwrap()[0], frame(1, 0));
    reader.set_walk_budget(std::time::Duration::from_secs(5));
    assert_eq!(reader.seek(30 * PER_FRAME).unwrap(), Some(30 * PER_FRAME));
    assert_eq!(reader.next_block().unwrap().unwrap()[0], frame(30, 0));
}

#[test]
fn a_frame_refused_midway_is_refused_again_and_never_read_as_a_header() {
    let mut payloads = vec![vec![0u8; 9409]; 3];
    payloads[1] = vec![0u8; 100_000];
    let build = Build { payloads: Some(payloads), ..Build::stereo(3) };
    let (mut reader, _file) = open(&build, "refused-twice");
    assert!(reader.next_block().unwrap().is_some());
    for _ in 0..3 {
        assert!(matches!(reader.next_block(), Err(DsdError::Corrupt(_))));
    }
}

#[test]
fn a_rate_the_decoder_does_not_read_is_refused_in_the_window_s_language() {
    let build = Build { rate: RATE * 8, ..Build::stereo(2) };
    let error = refused(&build, "dsd512");
    assert!(matches!(error, DsdError::Unsupported(_)));
    assert!(!error.to_string().contains("Unsupported sample rate"), "{error}");
}

#[test]
fn an_index_that_ran_out_of_time_is_tried_again_at_the_next_seek() {
    let build = Build { index: Index::Payload, ..Build::stereo(300) };
    let (bytes, _) = bytes(&build);
    let file_len = bytes.len();
    let spent = Arc::new(AtomicUsize::new(0));
    let media: Box<dyn Media> = Box::new(Counting {
        inner: Cursor::new(bytes),
        reads: Arc::new(AtomicUsize::new(0)),
        bytes: spent.clone(),
        seeks: Arc::new(AtomicUsize::new(0)),
    });
    let mut reader = DffReader::read(media).unwrap();
    reader.set_walk_budget(std::time::Duration::ZERO);
    for _ in 0..2 {
        assert_eq!(reader.seek(290 * PER_FRAME).unwrap(), None, "out of time for the index and the walk alike");
    }
    reader.set_walk_budget(std::time::Duration::from_secs(5));
    let before = spent.load(Ordering::Relaxed);
    assert_eq!(reader.seek(290 * PER_FRAME).unwrap(), Some(290 * PER_FRAME));
    let used = spent.load(Ordering::Relaxed) - before;
    assert!(used < file_len / 8, "{used} of {file_len} bytes: the index was read, not the headers walked");
    let block = reader.next_block().unwrap().unwrap();
    assert_eq!(block[0], channel_bytes(&build, 0)[290 * FRAME_BYTES..291 * FRAME_BYTES]);
}
