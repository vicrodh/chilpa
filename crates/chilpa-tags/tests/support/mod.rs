// Each test file takes the builders it needs.
#![allow(dead_code)]

fn syncsafe(size: usize) -> [u8; 4] {
    let size = size as u32;
    [((size >> 21) & 0x7f) as u8, ((size >> 14) & 0x7f) as u8, ((size >> 7) & 0x7f) as u8, (size & 0x7f) as u8]
}

fn frame(id: &[u8; 4], value: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend_from_slice(&syncsafe(value.len()));
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(value);
    out
}

fn tag(frames: Vec<u8>) -> Vec<u8> {
    let mut tag = b"ID3\x04\0\0".to_vec();
    tag.extend_from_slice(&syncsafe(frames.len()));
    tag.extend(frames);
    tag
}

/// ID3v2.4 with the two frames used by disc subtitles and works. DSF and
/// DFF only read ID3; their tests must not depend on lofty writing those
/// container formats.
pub fn id3_disc_work() -> Vec<u8> {
    let mut frames = frame(b"TSST", b"\x03Scene One");
    frames.extend(frame(b"TXXX", b"\x03WORK\0Das Rheingold"));
    tag(frames)
}

/// ID3v2.4 with these text frames as they are given, in UTF-8: a TRCK that
/// is not a number is written as it is, which lofty's writer would not do.
pub fn id3_texts(texts: &[(&[u8; 4], &str)]) -> Vec<u8> {
    let mut frames = Vec::new();
    for (id, text) in texts {
        let mut value = vec![3u8];
        value.extend_from_slice(text.as_bytes());
        frames.extend(frame(id, &value));
    }
    tag(frames)
}

/// A fifth of a second of silence in that container, made by ffmpeg. `None`
/// when ffmpeg is missing or cannot encode it, and the case is skipped; under
/// CI (`CI` set) that fails instead, so a runner without ffmpeg cannot pass
/// by skipping.
pub fn silence(dir: &std::path::Path, name: &str, extension: &str, codec: &str) -> Option<std::path::PathBuf> {
    let target = dir.join(format!("{name}.{extension}"));
    let made = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-y", "-loglevel", "error", "-f", "lavfi", "-i", "anullsrc=r=44100:cl=stereo", "-t", "0.2", "-c:a", codec])
        .arg(&target)
        .output()
        .is_ok_and(|output| output.status.success());
    if !made {
        without_ffmpeg(&format!("a {extension} file with {codec}"));
    }
    made.then_some(target)
}

/// What a test does when ffmpeg could not make its file: a local run skips
/// the case, and CI (`CI` set) fails it.
pub fn without_ffmpeg(what: &str) {
    assert!(std::env::var_os("CI").is_none(), "ffmpeg could not make {what}; CI does not skip it");
    eprintln!("ffmpeg could not make {what}: skipped");
}

/// Forty frames of silence, 128 kbps at 44.1 kHz: an MP3 with no tag.
pub fn silent_mp3(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    const FRAME: usize = 417;
    let mut bytes = Vec::with_capacity(FRAME * 40);
    for _ in 0..40 {
        let mut frame = vec![0u8; FRAME];
        frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
        bytes.extend_from_slice(&frame);
    }
    let target = dir.join(format!("{name}.mp3"));
    std::fs::write(&target, bytes).unwrap();
    target
}

/// A cover: one pixel, PNG. 70 bytes.
pub const PNG_PIXEL: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x38, 0x21, 0xA7, 0xF1,
    0x1F, 0x00, 0x04, 0xCE, 0x02, 0x0E, 0x62, 0xCF, 0x94, 0xA5, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];
