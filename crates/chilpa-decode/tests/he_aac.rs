//! HE-AAC against another decoder: at its real rate, whatever its container
//! says of it, and from any place it is entered at.
use chilpa_decode::{Block, Decoded};
use std::{path::{Path, PathBuf}, process::Command};

fn fixture(name: &str) -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/he-aac").join(name) }

fn floats(block: Block) -> Vec<f32> {
    match block { Block::Float(data) => data, Block::Int { .. } => panic!("AAC decodes to floats") }
}

fn drain(decoded: &mut Decoded) -> Vec<f32> {
    let mut out = Vec::new();
    while let Some(block) = decoded.next_block().unwrap() { out.extend(floats(block)); }
    out
}

/// What ffmpeg decodes, whole; none without it.
fn reference(path: &Path) -> Option<Vec<f32>> {
    let made = Command::new("ffmpeg").args(["-v", "error", "-flags2", "+skip_manual", "-i"]).arg(path).args(["-f", "f32le", "-"]).output().ok()?;
    made.status.success().then(|| made.stdout.chunks_exact(4).map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap())).collect())
}

/// Every way of saying it, or of not saying it: the rate and channels heard.
const KINDS: [(&str, u32, u16); 8] = [
    ("explicit.mp4", 48_000, 2),
    ("downsampled.mp4", 48_000, 2),
    ("unsaid.aac", 48_000, 2),
    ("stereo-unsaid.mp4", 44_100, 2),
    ("stereo-explicit.mp4", 44_100, 2),
    ("stereo-appended.mp4", 44_100, 2),
    ("stereo-half-said.mp4", 44_100, 2),
    ("low-rate-lc.mp4", 22_050, 2),
];

#[test]
fn it_plays_at_its_real_rate_with_the_samples_of_another_decoder() {
    for (name, rate, channels) in KINDS {
        let path = fixture(name);
        let mut decoded = Decoded::open(&path).unwrap_or_else(|error| panic!("{name}: {error}"));
        let format = decoded.stream_format();
        assert_eq!((format.sample_rate_hz, format.channels, decoded.codec()), (rate, channels, "aac"), "{name}");
        let said = decoded.frame_count();
        let ours = drain(&mut decoded);
        let frames = ours.len() as u64 / u64::from(channels);
        // The length a file without a table gives is an estimate.
        if name.ends_with(".mp4") {
            assert!(said.is_some_and(|said| said.abs_diff(frames) < 2_048), "{name}: {said:?} said, {frames} played");
        }
        let Some(theirs) = reference(&path) else { eprintln!("no ffmpeg; {name} not compared"); continue };
        assert_eq!(ours.len(), theirs.len(), "{name}");
        let worst = ours.iter().zip(&theirs).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
        assert!(worst < 1.0 / 32_768.0, "{name}: {} of a 16-bit step", worst * 32_768.0);
    }
}

#[test]
fn a_seek_lands_on_the_frame_asked_for() {
    for (name, _, channels) in KINDS {
        let channels = usize::from(channels);
        let whole = drain(&mut Decoded::open(&fixture(name)).unwrap());
        for frame in [0u64, 1, 30_000, 61_234] {
            if frame as usize * channels + 8_192 > whole.len() { continue; }
            let mut decoded = Decoded::open(&fixture(name)).unwrap();
            decoded.next_block().unwrap();
            let plan = decoded.seek_to_frame(frame).unwrap();
            let skip = plan.discard as usize * channels;
            let mut heard = Vec::new();
            while heard.len() < skip + 8_192 { heard.extend(floats(decoded.next_block().unwrap().unwrap())); }
            let heard = &heard[skip..][..8_192];
            // The upper half is partly noise, drawn anew after a seek: what
            // is there must be the same music, not the same samples.
            let place = |at: usize| {
                let (mut same, mut a, mut b) = (0f64, 0f64, 0f64);
                for (x, y) in heard.iter().zip(&whole[at..]) { (same, a, b) = (same + f64::from(x * y), a + f64::from(x * x), b + f64::from(y * y)); }
                same / (a * b).sqrt().max(1e-9)
            };
            let at = frame as usize * channels;
            assert!(heard.iter().all(|sample| *sample == 0.0) || place(at) > 0.9, "{name} at {frame}: {}", place(at));
        }
    }
}

#[test]
fn a_whole_file_is_verified() {
    for name in ["explicit.mp4", "stereo-unsaid.mp4", "stereo-explicit.mp4"] {
        let file = std::fs::File::open(fixture(name)).unwrap();
        assert_eq!(chilpa_decode::verification::file(file, Some("mp4"), || false).unwrap(), "aac", "{name}");
    }
}

#[test]
fn damaged_packets_are_skipped_without_ending_the_track() {
    let bytes = std::fs::read(fixture("explicit.mp4")).unwrap();
    let whole = drain(&mut Decoded::open(&fixture("explicit.mp4")).unwrap()).len();
    let folder = tempfile::tempdir().unwrap();
    let mdat = bytes.windows(4).position(|kind| kind == b"mdat").unwrap() + 4;
    for seed in 1..=24usize {
        let mut hurt = bytes.clone();
        // Only audio: past the first unit, short of the tables after it.
        for step in 0..40 { hurt[mdat + 1_000 + (seed * 7_919 + step * 353) % 14_000] ^= (seed * 31 + step) as u8 | 1; }
        let path = folder.path().join("hurt.mp4");
        std::fs::write(&path, hurt).unwrap();
        let mut decoded = Decoded::open(&path).unwrap();
        let mut played = 0;
        while let Ok(Some(block)) = decoded.next_block() {
            let block = floats(block);
            assert!(block.iter().all(|sample| sample.is_finite()));
            played += block.len();
        }
        assert!(played <= whole && played > whole / 8, "seed {seed}: {played} of {whole}");
    }
}
