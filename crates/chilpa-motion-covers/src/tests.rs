use super::*;
use std::io::Cursor;

fn told(bytes: &[u8]) -> Option<Motion> {
    read(&mut Cursor::new(bytes), bytes.len() as u64)
}

fn chunk(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = [name.as_slice(), &(body.len() as u32).to_le_bytes(), body].concat();
    if body.len() % 2 == 1 {
        out.push(0);
    }
    out
}

/// An animated WebP of `side` pixels, each frame `millis` long. Its frames
/// have an odd size, so that the padding counts.
fn webp(side: u32, frames: usize, millis: u32) -> Vec<u8> {
    let edge = (side - 1).to_le_bytes();
    let mut extended = vec![0x02, 0, 0, 0];
    extended.extend_from_slice(&edge[..3]);
    extended.extend_from_slice(&edge[..3]);
    let mut frame = vec![0u8; 21];
    frame[12..15].copy_from_slice(&millis.to_le_bytes()[..3]);
    let mut body = [b"WEBP".to_vec(), chunk(b"VP8X", &extended), chunk(b"ANIM", &[0; 6])].concat();
    for _ in 0..frames {
        body.extend(chunk(b"ANMF", &frame));
    }
    chunk(b"RIFF", &body)
}

fn gif(frames: usize) -> Vec<u8> {
    let mut out = b"GIF89a".to_vec();
    out.extend_from_slice(&[44, 1, 200, 0, 0x80, 0, 0]);
    out.extend_from_slice(&[0; 6]);
    for _ in 0..frames {
        out.extend_from_slice(&[0x21, 0xF9, 4, 0, 5, 0, 0, 0]);
        out.extend_from_slice(&[0x2C, 0, 0, 0, 0, 44, 1, 200, 0, 0x80]);
        out.extend_from_slice(&[0; 6]);
        // The 0x3B among its data is not the end of the file.
        out.extend_from_slice(&[2, 3, 0x3B, 0x3B, 0x3B, 0]);
    }
    out.push(0x3B);
    out
}

fn boxed(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes(), name.as_slice(), body].concat()
}

fn track(handler: &[u8; 4], codec: &[u8; 4], side: u32, frames: u32) -> Vec<u8> {
    profiled(handler, codec, side, frames, 100)
}

fn profiled(handler: &[u8; 4], codec: &[u8; 4], side: u32, frames: u32, profile: u8) -> Vec<u8> {
    let mut shape = vec![0u8; 84];
    shape[76..80].copy_from_slice(&(side << 16).to_be_bytes());
    shape[80..84].copy_from_slice(&(side << 16).to_be_bytes());
    let mut clock = vec![0u8; 24];
    clock[12..16].copy_from_slice(&24u32.to_be_bytes());
    clock[16..20].copy_from_slice(&frames.to_be_bytes());
    let mut handled = vec![0u8; 24];
    handled[8..12].copy_from_slice(handler);
    let described = [vec![0u8; 8], boxed(codec, &[vec![0u8; 78], boxed(b"avcC", &[1, profile, 0, 40])].concat())].concat();
    let sizes = [vec![0u8; 8], frames.to_be_bytes().to_vec()].concat();
    let table = [boxed(b"stsd", &described), boxed(b"stsz", &sizes)].concat();
    let media = [boxed(b"mdhd", &clock), boxed(b"hdlr", &handled), boxed(b"minf", &boxed(b"stbl", &table))].concat();
    boxed(b"trak", &[boxed(b"tkhd", &shape), boxed(b"mdia", &media)].concat())
}

/// The index after the pictures, as most encoders leave it.
fn mp4(tracks: &[Vec<u8>]) -> Vec<u8> {
    [boxed(b"ftyp", b"isom0000"), boxed(b"mdat", &[7; 500]), boxed(b"moov", &tracks.concat())].concat()
}

struct Folder(std::path::PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("chilpa-motion-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn with(self, name: &str, bytes: &[u8]) -> Self {
        std::fs::write(self.0.join(name), bytes).unwrap();
        self
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn an_animated_webp_says_its_size_frames_and_length() {
    assert_eq!(told(&webp(640, 48, 40)), Some(Motion { kind: Kind::WebP, width: 640, height: 640, frames: 48, millis: 1920 }));
}

#[test]
fn a_gif_is_walked_to_its_end() {
    assert_eq!(told(&gif(3)), Some(Motion { kind: Kind::Gif, width: 300, height: 200, frames: 3, millis: 150 }));
}

#[test]
fn an_mp4_is_told_by_its_picture_track() {
    let film = mp4(&[track(b"soun", b"mp4a", 0, 900), track(b"vide", b"avc1", 1080, 192)]);
    assert_eq!(told(&film), Some(Motion { kind: Kind::Mp4, width: 1080, height: 1080, frames: 192, millis: 8000 }));
}

#[test]
fn a_picture_that_does_not_move_is_not_one() {
    assert_eq!(told(&webp(640, 1, 40)), None);
    assert_eq!(told(&gif(1)), None);
    assert_eq!(told(&chunk(b"RIFF", &[b"WEBP".to_vec(), chunk(b"VP8 ", &[0; 40])].concat())), None);
    assert_eq!(told(b"\xFF\xD8\xFF\xE0 a jpeg, and nothing else"), None);
}

#[test]
fn a_video_the_hardware_may_not_decode_is_not_one() {
    assert_eq!(told(&mp4(&[track(b"vide", b"av01", 640, 48)])), None);
}

#[test]
fn a_file_cut_short_is_what_its_decoder_draws_of_it() {
    let (film, moving) = (mp4(&[track(b"vide", b"avc1", 64, 4)]), webp(64, 4, 40));
    // The last byte of this one only pads.
    for cut in 0..moving.len() - 1 {
        assert_eq!(told(&moving[..cut]), None, "a WebP cut at {cut}");
    }
    for cut in 0..film.len() {
        assert_eq!(told(&film[..cut]), None, "an MP4 cut at {cut}");
    }
    let whole = gif(4);
    for cut in 0..whole.len() {
        let frames = told(&whole[..cut]).map_or(0, |motion| motion.frames);
        let there = (cut.saturating_sub(19) / 30) as u32;
        assert_eq!(frames, if there > 1 { there.min(4) } else { 0 }, "a GIF cut at {cut}");
    }
}

#[test]
fn a_gif_with_something_odd_at_its_end_still_moves() {
    let mut odd = gif(3);
    let end = odd.len() - 1;
    odd.insert(end, 0);
    assert_eq!(told(&odd).map(|motion| motion.frames), Some(3));
}

#[test]
fn sizes_that_lie_do_not_send_the_reader_around() {
    let mut film = mp4(&[track(b"vide", b"avc1", 64, 4)]);
    film[0..4].copy_from_slice(&4u32.to_be_bytes());
    assert_eq!(told(&film), None);
    let huge = [boxed(b"ftyp", b"isom0000"), u32::MAX.to_be_bytes().to_vec(), b"moov".to_vec()].concat();
    assert_eq!(told(&huge), None);
}

#[test]
fn a_film_is_not_a_cover() {
    assert!(told(&webp(8, MAX_FRAMES as usize, 40)).is_some());
    assert_eq!(told(&webp(8, MAX_FRAMES as usize + 1, 40)), None);
}

#[test]
fn eight_seconds_fit_at_the_album_page_and_not_at_twice_its_size() {
    let cover = Motion { kind: Kind::WebP, width: 1000, height: 1000, frames: 192, millis: 8000 };
    assert_eq!(cover.held(220), 220 * 220 * 4 * 192);
    assert!(cover.fits(220));
    assert!(!cover.fits(440));
    assert_eq!(cover.held(4000), cover.held(1000), "never made larger than it comes");
    assert!(!Motion { kind: Kind::Mp4, ..cover }.fits(220), "a video is not kept as frames");
}

#[test]
fn a_folder_gives_one_of_each_and_skips_the_still_one() {
    let folder = Folder::new("both")
        .with("cover.jpg", b"\xFF\xD8\xFF\xE0")
        .with("cover.webp", &webp(64, 1, 40))
        .with("Folder.GIF", &gif(3))
        .with("cover.mp4", &mp4(&[track(b"vide", b"avc1", 64, 4)]))
        .with("concert.mp4", &mp4(&[track(b"vide", b"avc1", 64, 9)]));
    let found = beside(&folder.0);
    assert_eq!(found.frames.map(|(path, _)| path), Some(folder.0.join("Folder.GIF")));
    assert_eq!(found.video.map(|(path, motion)| (path, motion.frames)), Some((folder.0.join("cover.mp4"), 4)));
}

#[test]
fn a_folder_with_nothing_that_moves_has_none() {
    let folder = Folder::new("none").with("cover.jpg", b"\xFF\xD8\xFF\xE0").with("cover.mp4", b"not a video at all");
    assert_eq!(beside(&folder.0), Beside::default());
    assert_eq!(beside(&folder.0.join("missing")), Beside::default());
}

/// Counts what is asked of it.
struct Counted<R>(R, u64);
impl<R: Read> Read for Counted<R> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let read = self.0.read(into)?;
        self.1 += read as u64;
        Ok(read)
    }
}
impl<R: Seek> Seek for Counted<R> {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        self.0.seek(to)
    }
}

#[test]
fn a_webp_of_empty_chunks_is_left_soon() {
    let body = [b"WEBP".to_vec(), chunk(b"JUNK", &[]).repeat(200_000)].concat();
    let whole = chunk(b"RIFF", &body);
    let mut from = BufReader::new(Counted(Cursor::new(&whole), 0));
    assert_eq!(read(&mut from, whole.len() as u64), None);
    assert!(from.get_ref().1 <= 64 * 1024, "read {} bytes", from.get_ref().1);
}

#[test]
fn an_index_over_its_limit_is_not_read() {
    let mut whole = boxed(b"ftyp", b"isom0000");
    whole.extend(boxed(b"moov", &[track(b"vide", b"avc1", 64, 4), boxed(b"free", &vec![0; 5 * 1024 * 1024])].concat()));
    let mut from = BufReader::new(Counted(Cursor::new(&whole), 0));
    assert_eq!(read(&mut from, whole.len() as u64), None);
    assert!(from.get_ref().1 <= 64 * 1024, "read {} bytes", from.get_ref().1);
}

#[test]
fn a_video_in_fragments_moves_though_it_keeps_no_count() {
    let index = [track(b"vide", b"avc1", 640, 0), boxed(b"mvex", &[])].concat();
    let film = [boxed(b"ftyp", b"iso50000"), boxed(b"moov", &index)].concat();
    assert_eq!(told(&film).map(|motion| (motion.width, motion.frames)), Some((640, 0)));
    assert_eq!(told(&mp4(&[track(b"vide", b"avc1", 640, 0)])), None, "without fragments it is empty");
}

#[test]
fn a_profile_hardware_leaves_to_software_is_refused() {
    for (profile, taken) in [(66, true), (77, true), (100, true), (110, false), (122, false), (244, false)] {
        assert_eq!(told(&mp4(&[profiled(b"vide", b"avc1", 640, 48, profile)])).is_some(), taken, "profile {profile}");
    }
}

#[test]
fn boxes_with_a_wide_size_or_up_to_the_end_are_followed() {
    let inner = track(b"vide", b"avc1", 640, 48);
    let wide = [&1u32.to_be_bytes(), b"trak".as_slice(), &(inner.len() as u64 + 8).to_be_bytes(), &inner[8..]].concat();
    assert_eq!(told(&mp4(&[wide])).map(|motion| motion.frames), Some(48));
    let mut last = mp4(&[inner]);
    let index = 16 + 508;
    last[index..index + 4].copy_from_slice(&0u32.to_be_bytes());
    assert_eq!(told(&last).map(|motion| motion.frames), Some(48));
}

#[test]
fn a_canvas_past_what_is_decoded_is_refused() {
    assert!(told(&webp(MAX_EDGE, 2, 40)).is_some());
    assert_eq!(told(&webp(MAX_EDGE + 1, 2, 40)), None);
    assert!(told(&mp4(&[track(b"vide", b"avc1", MAX_VIDEO_EDGE, 48)])).is_some());
    assert_eq!(told(&mp4(&[track(b"vide", b"avc1", MAX_VIDEO_EDGE + 1, 48)])), None);
}

#[test]
fn a_tall_cover_is_measured_by_its_short_edge() {
    let cover = Motion { kind: Kind::Gif, width: 500, height: 1000, frames: 10, millis: 400 };
    assert_eq!(cover.held(250), 250 * 500 * 4 * 10);
    assert_eq!(Motion { width: 1000, height: 500, ..cover }.held(250), 250 * 500 * 4 * 10);
}

#[test]
fn a_film_as_a_gif_is_not_a_cover_either() {
    assert_eq!(told(&gif(MAX_FRAMES as usize + 1)), None);
}

#[test]
fn between_two_that_move_the_likelier_name_wins() {
    let folder = Folder::new("names").with("motion.webp", &webp(64, 4, 40)).with("cover.gif", &gif(3)).with("front.webp", &webp(64, 4, 40));
    assert_eq!(beside(&folder.0).frames.map(|(path, _)| path), Some(folder.0.join("cover.gif")));
}

#[test]
fn a_file_past_the_limit_is_not_looked_at() {
    let folder = Folder::new("large").with("cover.gif", &gif(3));
    let path = folder.0.join("cover.gif");
    assert!(probe(&path).is_some());
    File::options().write(true).open(&path).unwrap().set_len(MAX_FILE + 1).unwrap();
    assert_eq!(probe(&path), None);
}

#[cfg(unix)]
#[test]
fn a_pipe_with_the_name_of_a_cover_does_not_hold_the_reader() {
    let folder = Folder::new("pipe");
    let made = std::process::Command::new("mkfifo").arg(folder.0.join("cover.gif")).status().unwrap();
    assert!(made.success());
    let (say, heard) = std::sync::mpsc::channel();
    let path = folder.0.clone();
    std::thread::spawn(move || say.send(beside(&path)));
    assert_eq!(heard.recv_timeout(std::time::Duration::from_secs(10)), Ok(Beside::default()));
}
