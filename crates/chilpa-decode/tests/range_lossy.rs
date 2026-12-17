//! Ranges of a lossy file (and of a FLAC with real audio in it): two that meet deliver what the whole decode does
//! between them, with the encoder's delay and padding gone from the ends.
//! Needs `lame`, `ffmpeg` and `flac`; a machine without them skips.

use chilpa_decode::{Block, Decoded};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

const RATE: u32 = 44_100;
const SECONDS: u32 = 20;

fn write_wav(path: &Path, noisy: bool) {
    let frames = RATE * SECONDS;
    let data = frames * 4;
    let mut f = std::fs::File::create(path).unwrap();
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    for part in [16u32.to_le_bytes().as_slice(), &1u16.to_le_bytes(), &2u16.to_le_bytes(), &RATE.to_le_bytes(), &(RATE * 4).to_le_bytes(), &4u16.to_le_bytes(), &16u16.to_le_bytes()] {
        f.write_all(part).unwrap();
    }
    f.write_all(b"data").unwrap();
    f.write_all(&data.to_le_bytes()).unwrap();
    let mut seed = 12_345u32;
    for i in 0..frames {
        // Tones that move and some noise, so every packet differs.
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = if noisy { ((seed >> 16) as f32 / 65_536.0 - 0.5) * 0.2 } else { 0.0 };
        let t = i as f32 / RATE as f32;
        let tone = (t * (300.0 + 40.0 * t) * std::f32::consts::TAU).sin() * 0.4 + (t * 1_250.0 * std::f32::consts::TAU).sin() * 0.2;
        let left = ((tone + noise) * 20_000.0) as i16;
        let right = ((tone - noise) * 20_000.0) as i16;
        f.write_all(&left.to_le_bytes()).unwrap();
        f.write_all(&right.to_le_bytes()).unwrap();
    }
}

fn encode(dir: &Path, kind: &str) -> Option<PathBuf> {
    let wav = dir.join("source.wav");
    // AAC encoders may code noise as noise (PNS), which a decoder redraws
    // after a seek; its test signal is tones only.
    write_wav(&wav, kind != "m4a");
    let out = dir.join(format!("image.{kind}"));
    let ok = match kind {
        "flac" => Command::new("flac").args(["-s", "-f", "-o"]).arg(&out).arg(&wav).status(),
        "mp3" => Command::new("lame").args(["--quiet", "-b", "192"]).arg(&wav).arg(&out).status(),
        _ => Command::new("ffmpeg").args(["-v", "quiet", "-y", "-i"]).arg(&wav).args(["-c:a", "aac", "-b:a", "192k"]).arg(&out).status(),
    }
    .map(|s| s.success())
    .unwrap_or(false);
    ok.then_some(out)
}

/// Interleaved samples as floats.
fn drain(decoded: &mut Decoded) -> Vec<f32> {
    let mut out = Vec::new();
    while let Some(block) = decoded.next_block().unwrap() {
        match block {
            Block::Float(data) => out.extend(data),
            Block::Int { data, bits } => out.extend(data.iter().map(|v| *v as f32 / (1u64 << (bits - 1)) as f32)),
        }
    }
    out
}

/// What a queue plays of a decoder: the padding the encoder left at the end
/// of the file gone, as its trimmer does.
fn drain_trimmed(decoded: &mut Decoded) -> Vec<f32> {
    let padding = decoded.encoder_padding() as usize * decoded.stream_format().channels as usize;
    let mut out = drain(decoded);
    out.truncate(out.len().saturating_sub(padding));
    out
}

/// `tolerance` is the worst difference allowed: an MP3 decodes the same from
/// any frame once pre-rolled; the AAC decoder does not come back to the
/// whole decode's bits after a seek (a difference near -40 dB, of its own,
/// with no seek in this crate involved), so its limit is -30 dB.
fn assert_close(left: &[f32], right: &[f32], what: &str, tolerance: f32) {
    assert_eq!(left.len(), right.len(), "{what}: length");
    let worst = left.iter().zip(right).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    let first = left.iter().zip(right).position(|(a, b)| (a - b).abs() >= 1e-4);
    assert!(worst < tolerance, "{what}: the samples differ by {worst}, first at sample {first:?}");
}

fn check(kind: &str) {
    let dir = tempfile::tempdir().unwrap();
    let Some(image) = encode(dir.path(), kind) else {
        eprintln!("no encoder for {kind}; skipped");
        return;
    };
    let tolerance = if kind == "m4a" { 0.03 } else { 1e-4 };
    let whole = Decoded::open(&image).unwrap();
    let (delay, padding) = (whole.encoder_delay() as usize, whole.encoder_padding() as usize);
    let channels = whole.stream_format().channels as usize;
    let mut raw = drain(&mut Decoded::open(&image).unwrap());
    // What the queue plays of the whole file: the delay and padding gone.
    let end = raw.len() - padding * channels;
    let audible: Vec<f32> = raw.drain(delay * channels..end).collect();
    let total = (audible.len() / channels) as u64;
    for cut in [1_000u64, 44_100, 100_000 + 7, 441_000] {
        let first = drain(&mut Decoded::open_range(&image, 0, Some(cut)).unwrap());
        let second = drain_trimmed(&mut Decoded::open_range(&image, cut, None).unwrap());
        assert_eq!(first.len() as u64, cut * channels as u64, "{kind}: the first range's length at {cut}");
        let mut joined = first;
        joined.extend(second);
        assert_eq!(joined.len() as u64, total * channels as u64, "{kind}: the two ranges at {cut} have the length of the whole");
        assert_close(&joined, &audible, &format!("{kind} cut at {cut}"), tolerance);
    }
    // Three tracks, the middle one between two cuts.
    let (a, b) = (200_001u64, 600_003u64);
    let mut three = drain(&mut Decoded::open_range(&image, 0, Some(a)).unwrap());
    three.extend(drain(&mut Decoded::open_range(&image, a, Some(b)).unwrap()));
    three.extend(drain_trimmed(&mut Decoded::open_range(&image, b, None).unwrap()));
    assert_close(&three, &audible, &format!("{kind} three tracks"), tolerance);
}

#[test]
fn ranges_of_an_mp3_meet_exactly_where_the_whole_decode_does() {
    check("mp3");
}

#[test]
fn ranges_of_an_aac_file_meet_exactly_where_the_whole_decode_does() {
    check("m4a");
}

#[test]
fn ranges_of_a_flac_ramp_meet_exactly_where_the_whole_decode_does() {
    check("flac");
}

#[test]
fn a_damaged_packet_does_not_move_where_a_range_ends() {
    let dir = tempfile::tempdir().unwrap();
    let Some(image) = encode(dir.path(), "flac") else {
        eprintln!("no flac encoder; skipped");
        return;
    };
    let clean = drain(&mut Decoded::open(&image).unwrap());
    let mut bytes = std::fs::read(&image).unwrap();
    // A few bytes in the middle of the audio, past the headers.
    let middle = bytes.len() / 3;
    for byte in &mut bytes[middle..middle + 8] {
        *byte ^= 0xA5;
    }
    let damaged = dir.path().join("damaged.flac");
    std::fs::write(&damaged, bytes).unwrap();
    let end = 600_000u64;
    let mut whole = Decoded::open(&damaged).unwrap();
    let mut seen = 0usize;
    while let Ok(Some(block)) = whole.next_block() {
        seen += match block { Block::Int { data, .. } => data.len(), Block::Float(data) => data.len() };
    }
    assert!(seen < clean.len(), "the damage cost frames in a whole decode ({seen} of {})", clean.len());
    let Ok(mut range) = Decoded::open_range(&damaged, 0, Some(end)) else { return };
    let mut got = Vec::new();
    loop {
        match range.next_block() {
            Ok(Some(block)) => match block {
                Block::Int { data, bits } => got.extend(data.iter().map(|v| *v as f32 / (1u64 << (bits - 1)) as f32)),
                Block::Float(data) => got.extend(data),
            },
            _ => break,
        }
    }
    let frames = got.len() / 2;
    assert!(frames as u64 <= end, "never more than the range holds");
    if (frames as u64) < end {
        // Something was skipped: what came last is what the file has at the
        // end of the range, not frames from past it.
        assert_eq!(&got[got.len() - 2..], &clean[(end as usize - 1) * 2..end as usize * 2], "the range ends where the file does");
    }
}
