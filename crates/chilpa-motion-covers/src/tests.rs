use super::*;
use image::codecs::gif::{GifEncoder, Repeat};
use image::codecs::webp::WebPEncoder;
use image::{Delay, ExtendedColorType, Frame as Drawn, Rgba, RgbaImage};
use std::cell::Cell;
use std::fs::File;
use std::io::{Cursor, Read, Seek};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

const ON: GoOn = &|| true;
const COLORS: [[u8; 4]; 3] = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];

fn chunk(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = [name.as_slice(), &(body.len() as u32).to_le_bytes(), body].concat();
    if body.len() % 2 == 1 {
        out.push(0);
    }
    out
}

fn plain(width: u32, height: u32, color: [u8; 4]) -> RgbaImage {
    RgbaImage::from_pixel(width, height, Rgba(color))
}

/// An animated WebP of `count` frames, red, green, blue and again.
fn webp_of(width: u32, height: u32, count: usize, millis: u32) -> Vec<u8> {
    let three = |number: u32| number.to_le_bytes()[..3].to_vec();
    let extended = [vec![0x02, 0, 0, 0], three(width - 1), three(height - 1)].concat();
    let mut body = [b"WEBP".to_vec(), chunk(b"VP8X", &extended), chunk(b"ANIM", &[0; 6])].concat();
    let mut pieces = Vec::new();
    for color in COLORS {
        let mut still = Vec::new();
        WebPEncoder::new_lossless(&mut still).encode(&plain(width, height, color), width, height, ExtendedColorType::Rgba8).unwrap();
        pieces.push(still[12..].to_vec());
    }
    for at in 0..count {
        let head = [vec![0; 6], three(width - 1), three(height - 1), three(millis), vec![0]].concat();
        body.extend(chunk(b"ANMF", &[head, pieces[at % 3].clone()].concat()));
    }
    chunk(b"RIFF", &body)
}

fn webp(side: u32, count: usize) -> Vec<u8> {
    webp_of(side, side, count, 40)
}

fn gif_of(width: u32, height: u32, count: usize, millis: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = GifEncoder::new(&mut out);
    encoder.set_repeat(Repeat::Infinite).unwrap();
    for at in 0..count {
        encoder.encode_frame(Drawn::from_parts(plain(width, height, COLORS[at % 3]), 0, 0, Delay::from_numer_denom_ms(millis, 1))).unwrap();
    }
    drop(encoder);
    out
}

fn gif(side: u32, count: usize) -> Vec<u8> {
    gif_of(side, side, count, 40)
}

fn boxed(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes(), name.as_slice(), body].concat()
}

fn track(handler: &[u8; 4], codec: &[u8; 4], side: u16) -> Vec<u8> {
    described(handler, codec, side, u32::from(side), 100)
}

/// `side` is the size of its pictures, and `shown` the one it says it has.
fn described(handler: &[u8; 4], codec: &[u8; 4], side: u16, shown: u32, profile: u8) -> Vec<u8> {
    let mut shape = vec![0u8; 84];
    shape[76..80].copy_from_slice(&(shown << 16).to_be_bytes());
    shape[80..84].copy_from_slice(&(shown << 16).to_be_bytes());
    let mut handled = vec![0u8; 24];
    handled[8..12].copy_from_slice(handler);
    let mut entry = vec![0u8; 78];
    entry[24..26].copy_from_slice(&side.to_be_bytes());
    entry[26..28].copy_from_slice(&side.to_be_bytes());
    let table = boxed(b"stsd", &[vec![0u8; 8], boxed(codec, &[entry, boxed(b"avcC", &[1, profile, 0, 40])].concat())].concat());
    let media = [boxed(b"hdlr", &handled), boxed(b"minf", &boxed(b"stbl", &table))].concat();
    boxed(b"trak", &[boxed(b"tkhd", &shape), boxed(b"mdia", &media)].concat())
}

/// The index after the pictures, as most encoders leave it.
fn mp4(tracks: &[Vec<u8>]) -> Vec<u8> {
    [boxed(b"ftyp", b"isom0000"), boxed(b"mdat", &[7; 500]), boxed(b"moov", &tracks.concat())].concat()
}

fn film() -> Vec<u8> {
    mp4(&[track(b"vide", b"avc1", 640)])
}

fn plays(bytes: &[u8]) -> bool {
    mp4::plays(&mut Cursor::new(bytes), bytes.len() as u64, ON)
}

/// The frames of `bytes` that the decoder is given.
fn counted(bytes: &[u8]) -> Option<usize> {
    count::sound(bytes.to_vec()).map(|(_, count)| count)
}

struct Folder(tempfile::TempDir);
impl Folder {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
    fn with(self, name: &str, bytes: &[u8]) -> Self {
        std::fs::write(self.at(name), bytes).unwrap();
        self
    }
    fn at(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }
    fn kept(&self, cap: u64) -> Kept {
        Kept::new(self.at("kept"), cap)
    }
    fn files(&self) -> Vec<PathBuf> {
        std::fs::read_dir(self.at("kept")).map_or(Vec::new(), |all| all.map(|one| one.unwrap().path()).collect())
    }
}

/// `bytes` converted at `side` in a folder of its own.
fn made(bytes: &[u8], side: u32) -> Option<Strip> {
    let folder = Folder::new().with("cover", bytes);
    folder.kept(u64::MAX).strip(&folder.at("cover"), side, ON)
}

fn pixel(strip: &mut Strip, at: usize, x: u32, y: u32) -> [u8; 4] {
    let mut frame = vec![9; (strip.side() * strip.side() * 4) as usize];
    strip.read(at, &mut frame).unwrap();
    let from = ((y * strip.side() + x) * 4) as usize;
    frame[from..from + 4].try_into().unwrap()
}

#[test]
fn an_animated_picture_is_kept_frame_by_frame_at_the_size_it_is_drawn() {
    for bytes in [webp_of(60, 60, 4, 40), gif_of(60, 60, 4, 40)] {
        let mut strip = made(&bytes, 20).expect("it moves");
        assert_eq!((strip.side(), strip.frames(), strip.delay(3)), (20, 4, Duration::from_millis(40)));
        for (at, color) in COLORS.into_iter().chain([COLORS[0]]).enumerate() {
            let drawn = pixel(&mut strip, at, 10, 10);
            // Averaging rounds, by one at most.
            assert!(drawn.iter().zip(color).all(|(is, was)| is.abs_diff(was) <= 1), "frame {at}: {drawn:?}");
        }
    }
}

#[test]
fn a_picture_that_does_not_move_gives_nothing() {
    let mut still = Vec::new();
    WebPEncoder::new_lossless(&mut still).encode(&plain(8, 8, COLORS[0]), 8, 8, ExtendedColorType::Rgba8).unwrap();
    for bytes in [webp(8, 1), gif(8, 1), still, film(), b"\xFF\xD8\xFF\xE0 a jpeg".to_vec(), Vec::new()] {
        assert!(made(&bytes, 8).is_none());
    }
}

#[test]
fn one_that_is_smaller_is_not_made_larger() {
    assert_eq!(made(&webp(10, 2), 440).unwrap().side(), 10);
}

#[test]
fn one_that_is_not_square_is_cropped_to_its_middle() {
    for (width, height) in [(30, 10), (10, 30)] {
        let mut out = Vec::new();
        let mut encoder = GifEncoder::new(&mut out);
        for _ in 0..2 {
            // Red but in the middle, where it is blue.
            let picture = RgbaImage::from_fn(width, height, |x, y| Rgba(COLORS[if (10..20).contains(&x.max(y)) { 2 } else { 0 }]));
            encoder.encode_frame(Drawn::from_parts(picture, 0, 0, Delay::from_numer_denom_ms(40, 1))).unwrap();
        }
        drop(encoder);
        let mut strip = made(&out, 10).unwrap();
        assert_eq!(strip.side(), 10);
        // The longer edge decides which part this is, so each corner says it.
        for (x, y) in if width > height { [(0, 0), (9, 9)] } else { [(9, 0), (0, 9)] } {
            assert_eq!(pixel(&mut strip, 0, x, y), COLORS[2], "{width} by {height} at {x}, {y}");
        }
    }
}

#[test]
fn what_lets_the_page_through_is_drawn_over_black() {
    let mut out = Vec::new();
    let mut encoder = GifEncoder::new(&mut out);
    for _ in 0..2 {
        encoder.encode_frame(Drawn::from_parts(plain(8, 8, [255, 255, 255, 0]), 0, 0, Delay::from_numer_denom_ms(40, 1))).unwrap();
    }
    drop(encoder);
    assert_eq!(pixel(&mut made(&out, 8).unwrap(), 1, 4, 4), [0, 0, 0, 255]);
}

#[test]
fn a_frame_with_no_time_of_its_own_stays_a_tenth_of_a_second() {
    for (millis, stays) in [(0, 100), (10, 100), (11, 11), (16, 16), (40, 40), (70_000, 60_000)] {
        assert_eq!(made(&webp_of(8, 8, 2, millis), 8).unwrap().delay(0), Duration::from_millis(stays), "{millis} ms");
    }
    assert_eq!(made(&gif_of(8, 8, 2, 0), 8).unwrap().delay(0), Duration::from_millis(100));
}

#[test]
fn a_picture_cut_anywhere_is_what_comes_before_the_cut() {
    for whole in [webp(16, 4), gif(16, 4)] {
        let mut last = 0;
        for cut in 0..whole.len() {
            let frames = made(&whole[..cut], 16).map_or(0, |strip| strip.frames());
            assert!(frames <= 4 && frames != 1 && frames >= last, "{frames} after {last} at {cut}");
            last = last.max(frames);
        }
        assert!(last >= 3, "only {last} of a file that lacks a byte");
    }
}

#[test]
fn damage_never_leaves_this_crate() {
    for whole in [webp(16, 3), gif(16, 3)] {
        for at in 0..whole.len() {
            for value in [0, 0x7F, 0xFF] {
                let mut bytes = whole.clone();
                bytes[at] = value;
                if let Some(mut strip) = made(&bytes, 16) {
                    assert!(strip.side() <= 16 && strip.frames() <= 3);
                    pixel(&mut strip, 0, 0, 0);
                }
            }
        }
    }
}

/// The pictures of a lossy WebP of 16 by 16 pixels.
const LOSSY: [u8; 38] = [112, 1, 0, 157, 1, 42, 16, 0, 16, 0, 12, 192, 206, 37, 160, 2, 116, 1, 64, 0, 0, 254, 222, 18, 88, 97, 48, 78, 191, 171, 191, 59, 126, 167, 182, 0, 0, 0];

#[test]
fn a_frame_that_breaks_the_decoder_is_where_the_picture_ends() {
    let mut whole = webp(8, 2);
    // A third frame says 8 by 8, and its pictures are larger than its alpha.
    let head = [vec![0; 6], vec![7, 0, 0, 7, 0, 0, 40, 0, 0, 0]].concat();
    whole.extend(chunk(b"ANMF", &[head, chunk(b"ALPH", &[0; 65]), chunk(b"VP8 ", &LOSSY)].concat()));
    let length = (whole.len() as u32 - 8).to_le_bytes();
    whole[4..8].copy_from_slice(&length);
    assert_eq!(made(&whole, 8).map(|strip| strip.frames()), Some(2));
}

#[test]
fn what_costs_too_much_is_refused_and_only_looked_at_once() {
    let folder = Folder::new().with("film.gif", &gif(1, MAX_FRAMES + 1)).with("long.gif", &gif(1, MAX_FRAMES)).with("wide.gif", &gif_of(MAX_EDGE + 1, 1, 2, 40)).with("edge.gif", &gif_of(MAX_EDGE, 1, 2, 40));
    let kept = folder.kept(u64::MAX);
    assert!(kept.strip(&folder.at("long.gif"), 1, ON).is_some());
    assert!(kept.strip(&folder.at("edge.gif"), 1, ON).is_some());
    for name in ["film.gif", "wide.gif"] {
        assert!(kept.strip(&folder.at(name), 1, ON).is_none(), "{name}");
        let asked = Cell::new(0);
        assert!(kept.strip(&folder.at(name), 1, &|| { asked.set(asked.get() + 1); true }).is_none());
        assert_eq!(asked.get(), 0, "{name} was read again");
    }
    // The refusals weigh nothing: no frame of them stays.
    let smallest = folder.files().iter().map(|path| path.metadata().unwrap().len()).min();
    assert_eq!(smallest, Some(12));
}

#[test]
fn a_long_cover_is_kept_smaller_until_it_fits() {
    for bytes in [gif(20, 3), webp(20, 3)] {
        for (room, side) in [(20 * 20 * 3 * 3, Some(20)), (20 * 20 * 3 * 3 - 1, Some(19)), (3 * 3, Some(1)), (3 * 3 - 1, None)] {
            let folder = Folder::new().with("cover", &bytes);
            assert_eq!(folder.kept(room).strip(&folder.at("cover"), 20, ON).map(|strip| (strip.side(), strip.frames())), side.map(|side| (side, 3)), "{room}");
        }
    }
}

#[test]
fn frames_are_counted_without_drawing_them() {
    for count in [1, 2, 7] {
        assert_eq!((counted(&gif(8, count)), counted(&webp(8, count))), (Some(count), Some(count)));
    }
    // One cut short has those that began before the cut, and never more.
    for whole in [gif(8, 5), webp(8, 5)] {
        for cut in 0..whole.len() {
            assert!(counted(&whole[..cut]).is_none_or(|count| count <= 5), "cut at {cut}");
        }
    }
    assert_eq!((counted(b""), counted(&film())), (None, None));
}

#[test]
fn too_many_pixels_are_refused_at_the_first_frame() {
    let side = 700;
    let most = (MAX_PIXELS / u64::from(side * side)) as usize;
    let steps = Cell::new(0);
    let go_on = || { steps.set(steps.get() + 1); true };
    assert!(convert::convert(webp(side, most + 1), 8, u64::MAX, &mut Vec::new(), &go_on).unwrap().is_none());
    assert_eq!(steps.get(), 1);
}

/// The start of a lossy picture that says it is `edge` pixels wide.
fn lossy(edge: u16) -> Vec<u8> {
    let mut picture = LOSSY.to_vec();
    picture[6..8].copy_from_slice(&edge.to_le_bytes());
    picture
}

/// A frame of `side` by `side` pixels made of `parts`.
fn framed(side: u32, parts: &[Vec<u8>]) -> Vec<u8> {
    let three = |number: u32| number.to_le_bytes()[..3].to_vec();
    [vec![0; 6], three(side - 1), three(side - 1), vec![40, 0, 0, 0], parts.concat()].concat()
}

/// Two good frames of 16 pixels and then `more`.
fn followed(more: &[u8]) -> Vec<u8> {
    [webp(16, 2), more.to_vec()].concat()
}

/// The decoder takes the memory a picture says it needs before it finds out
/// that the frame is another size, so it is never given such a frame.
#[test]
fn only_frames_of_the_exact_shape_reach_the_decoder() {
    let alpha = || chunk(b"ALPH", &[0; 257]);
    let lossless = |edge: u32| chunk(b"VP8L", &[vec![0x2F], ((edge - 1) | (edge - 1) << 14).to_le_bytes().to_vec(), vec![0; 5]].concat());
    let frame = |parts: &[Vec<u8>]| chunk(b"ANMF", &framed(16, parts));
    for (what, more, frames) in [
        ("a picture", frame(&[chunk(b"VP8 ", &LOSSY)]), 3),
        ("a picture with its alpha", frame(&[alpha(), chunk(b"VP8 ", &LOSSY)]), 3),
        ("something after the picture", frame(&[chunk(b"VP8 ", &LOSSY), chunk(b"JUNK", &[0; 4])]), 3),
        ("an enormous picture", frame(&[chunk(b"VP8 ", &lossy(16_383))]), 2),
        ("one a pixel wider", frame(&[chunk(b"VP8 ", &lossy(17))]), 2),
        ("an enormous one without loss", frame(&[lossless(16_384)]), 2),
        ("an enormous one under another name after the alpha", frame(&[alpha(), chunk(b"JUNK", &lossy(16_383))]), 2),
        ("an enormous picture after its alpha", frame(&[alpha(), chunk(b"VP8 ", &lossy(16_383))]), 2),
        ("something before the picture", frame(&[chunk(b"JUNK", &[0; 4]), chunk(b"VP8 ", &LOSSY)]), 2),
        ("a frame past the edge", chunk(b"ANMF", &framed(17, &[chunk(b"VP8 ", &lossy(17))])), 2),
        ("an odd length, which hides what is at its end", chunk(b"ANMF", &[framed(16, &[chunk(b"VP8 ", &LOSSY)]), vec![0]].concat()), 2),
        ("something between two frames", [chunk(b"JUNK", &[0; 4]), frame(&[chunk(b"VP8 ", &LOSSY)])].concat(), 2),
    ] {
        assert_eq!(counted(&followed(&more)), Some(frames), "{what}");
        assert_eq!(made(&followed(&more), 16).map(|strip| strip.frames()), Some(frames), "{what}, decoded");
    }
}

#[test]
fn what_a_picture_says_after_its_frames_does_not_keep_it_still() {
    let mut whole = followed(&[chunk(b"EXIF", &[7; 9]), chunk(b"XMP ", &[7; 4])].concat());
    whole[20] |= 0x0C;
    assert_eq!(made(&whole, 16).map(|strip| strip.frames()), Some(2));
    // The same one cut before what it announces.
    whole.truncate(whole.len() - 12);
    assert_eq!(made(&whole, 16).map(|strip| strip.frames()), Some(2));
}

#[test]
fn a_cover_drawn_larger_than_any_frame_kept_moves_too() {
    let folder = Folder::new().with("cover.gif", &gif(8, 2));
    assert_eq!(folder.kept(u64::MAX).strip(&folder.at("cover.gif"), MAX_SIDE + 1, ON).map(|strip| strip.side()), Some(8));
    assert!(folder.kept(u64::MAX).strip(&folder.at("cover.gif"), 0, ON).is_none());
}

/// Another one may let it go between keeping it and showing it: what was
/// made is shown anyway.
#[test]
fn a_cover_whose_file_cannot_be_kept_is_shown_all_the_same() {
    let folder = Folder::new().with("cover.gif", &gif(8, 2));
    let (kept, path) = (folder.kept(u64::MAX), folder.at("cover.gif"));
    assert!(kept.strip(&path, 8, ON).is_some());
    let place = folder.files().remove(0);
    std::fs::remove_file(&place).unwrap();
    // A folder in its place: nothing can be put there, nor read from there.
    std::fs::create_dir(&place).unwrap();
    std::fs::write(place.join("held"), b"").unwrap();
    let mut strip = kept.strip(&path, 8, ON).expect("it was made");
    assert_eq!((strip.frames(), pixel(&mut strip, 1, 4, 4)), (2, COLORS[1]));
}

#[test]
fn many_at_once_make_the_same_cover_and_all_show_it() {
    let folder = Folder::new().with("cover.gif", &gif(8, 5));
    let (kept, path) = (folder.kept(u64::MAX), folder.at("cover.gif"));
    std::thread::scope(|scope| {
        let all: Vec<_> = (0..8).map(|_| scope.spawn(|| kept.strip(&path, 8, ON).map(|strip| strip.frames()))).collect();
        assert!(all.into_iter().all(|one| one.join().unwrap() == Some(5)));
    });
    assert_eq!(folder.files().len(), 1);
}

#[test]
fn room_is_made_before_a_cover_is_kept() {
    let folder = Folder::new().with("a.gif", &gif(8, 2)).with("b.gif", &gif(8, 2));
    let one = 8 * 8 * 3 * 2 + 2 * 4 + 12;
    let kept = folder.kept(one * 2 - 1);
    assert!(kept.strip(&folder.at("a.gif"), 8, ON).is_some() && kept.strip(&folder.at("b.gif"), 8, ON).is_some());
    assert_eq!(kept.size(), one, "both do not fit");
    assert!(kept.strip(&folder.at("b.gif"), 8, &|| false).is_some(), "the last one is the one that stays");
}

#[test]
fn a_file_past_the_limit_is_not_read() {
    let folder = Folder::new().with("cover.gif", &gif(8, 2));
    File::options().write(true).open(folder.at("cover.gif")).unwrap().set_len(MAX_FILE + 1).unwrap();
    let asked = Cell::new(false);
    assert!(folder.kept(u64::MAX).strip(&folder.at("cover.gif"), 8, &|| { asked.set(true); true }).is_none());
    assert!(!asked.get() && folder.files().is_empty());
}

#[test]
fn a_cover_is_converted_once_and_again_when_it_changes() {
    let folder = Folder::new().with("cover.gif", &gif(8, 2));
    let (kept, path) = (folder.kept(u64::MAX), folder.at("cover.gif"));
    assert!(kept.strip(&path, 8, ON).is_some());
    // Once kept nothing is read from it, so nobody is asked.
    assert_eq!(kept.strip(&path, 8, &|| false).map(|strip| strip.frames()), Some(2));
    assert_eq!(kept.strip(&path, 4, ON).map(|strip| strip.side()), Some(4), "another size is another one");
    std::fs::write(&path, gif(8, 3)).unwrap();
    assert_eq!(kept.strip(&path, 8, ON).map(|strip| strip.frames()), Some(3));
    let before = File::options().write(true).open(&path).unwrap();
    before.set_modified(SystemTime::now() - Duration::from_secs(90)).unwrap();
    assert!(kept.strip(&path, 8, &|| false).is_none(), "the same length at another time is another file");
}

#[test]
fn leaving_halfway_keeps_nothing_and_does_not_count_as_looked_at() {
    let folder = Folder::new().with("cover.gif", &gif(8, 6));
    let kept = folder.kept(u64::MAX);
    for steps in 0..8u32 {
        let left = Cell::new(steps);
        let go_on = || left.replace(left.get().saturating_sub(1)) > 0;
        assert!(kept.strip(&folder.at("cover.gif"), 8, &go_on).is_none(), "after {steps}");
        assert!(folder.files().is_empty(), "after {steps}");
    }
    assert!(kept.strip(&folder.at("cover.gif"), 8, ON).is_some());
}

#[test]
fn a_kept_file_that_is_not_whole_is_made_again() {
    let folder = Folder::new().with("cover.gif", &gif(8, 2));
    let (kept, path) = (folder.kept(u64::MAX), folder.at("cover.gif"));
    assert!(kept.strip(&path, 8, ON).is_some());
    let files = folder.files();
    let [strip] = &files[..] else { panic!("one file") };
    let whole = std::fs::read(strip).unwrap();
    for broken in [&whole[..whole.len() - 1], &whole[1..], &[]] {
        std::fs::write(strip, broken).unwrap();
        assert_eq!(kept.strip(&path, 8, ON).map(|strip| strip.frames()), Some(2));
        assert_eq!(std::fs::read(strip).unwrap(), whole);
    }
}

#[test]
fn the_ones_shown_longest_ago_go_first() {
    let folder = Folder::new().with("a.gif", &gif(8, 2)).with("b.gif", &gif(8, 2)).with("c.gif", &gif(8, 2));
    let one = 8 * 8 * 3 * 2 + 2 * 4 + 12;
    let kept = folder.kept(one * 2);
    let show = |name: &str, go_on: GoOn| kept.strip(&folder.at(name), 8, go_on).is_some();
    assert!(show("a.gif", ON));
    let first = folder.files().remove(0);
    assert!(show("b.gif", ON));
    // The first one is the older of the two, until it is shown again.
    for path in folder.files() {
        let back = if path == first { 200 } else { 100 };
        let old = SystemTime::now() - Duration::from_secs(back);
        File::options().write(true).open(path).unwrap().set_modified(old).unwrap();
    }
    // Shown again without converting it, which makes it the newest.
    assert!(show("a.gif", &|| false));
    assert!(show("c.gif", ON));
    assert_eq!(kept.size(), one * 2);
    assert!(show("a.gif", &|| false) && show("c.gif", &|| false));
    assert!(!show("b.gif", &|| false));
    kept.clear();
    assert_eq!((kept.size(), folder.files().len()), (0, 0));
}

#[test]
fn only_what_a_crash_left_is_swept_and_nothing_of_others() {
    let folder = Folder::new().with("cover.gif", &gif(8, 2));
    std::fs::create_dir(folder.at("kept")).unwrap();
    for (name, back) in [("kept/.making-old", 7_200), ("kept/.making-now", 5), ("kept/notes.txt", 7_200)] {
        std::fs::write(folder.at(name), b"x").unwrap();
        File::options().write(true).open(folder.at(name)).unwrap().set_modified(SystemTime::now() - Duration::from_secs(back)).unwrap();
    }
    let kept = folder.kept(1_000_000);
    assert!(kept.strip(&folder.at("cover.gif"), 8, ON).is_some());
    assert!(!folder.at("kept/.making-old").exists() && folder.at("kept/.making-now").exists());
    kept.clear();
    assert!(folder.at("kept/notes.txt").exists());
}

#[test]
fn a_frame_asked_for_wrongly_is_an_error() {
    let mut strip = made(&gif(8, 2), 8).unwrap();
    assert!(strip.read(2, &mut [0; 8 * 8 * 4]).is_err());
    assert!(strip.read(0, &mut [0; 8 * 8 * 4 - 1]).is_err());
    assert!(strip.read(1, &mut [0; 8 * 8 * 4]).is_ok());
}

#[test]
fn a_folder_offers_its_pictures_by_name_and_then_format() {
    let folder = Folder::new().with("motion.webp", b"").with("Folder.GIF", b"").with("cover.gif", b"").with("cover.webp", b"").with("cover.jpg", b"").with("cover.mp4", b"").with("disc.webp", b"");
    let names: Vec<_> = pictures(folder.0.path(), ON).into_iter().map(|path| path.file_name().unwrap().to_owned()).collect();
    assert_eq!(names, ["cover.webp", "cover.gif", "Folder.GIF", "motion.webp"]);
    assert!(pictures(&folder.at("missing"), ON).is_empty() && pictures(folder.0.path(), &|| false).is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn a_name_written_many_ways_is_one_candidate() {
    let folder = ["cover.gif", "Cover.gif", "COVER.GIF", "cover.GIF"].iter().fold(Folder::new(), |folder, name| folder.with(name, b""));
    assert_eq!(pictures(folder.0.path(), ON).len(), 1);
}

#[test]
fn a_video_is_found_whatever_else_is_there() {
    let folder = Folder::new().with("cover.gif", &gif(8, 2)).with("cover.mp4", b"not a video at all").with("front.mp4", &film()).with("concert.mp4", &film());
    assert_eq!(video(folder.0.path(), ON), Some(folder.at("front.mp4")));
    assert_eq!(video(folder.0.path(), &|| false), None);
    assert_eq!(video(&folder.at("missing"), ON), None);
}

#[cfg(unix)]
#[test]
fn a_pipe_with_the_name_of_a_cover_does_not_hold_the_reader() {
    let folder = Folder::new();
    for name in ["cover.gif", "cover.mp4"] {
        assert!(std::process::Command::new("mkfifo").arg(folder.at(name)).status().unwrap().success());
    }
    let (say, heard) = std::sync::mpsc::channel();
    let (path, kept) = (folder.0.path().to_owned(), folder.kept(u64::MAX));
    std::thread::spawn(move || say.send((video(&path, ON), is_silent_video(&path.join("cover.mp4")), kept.strip(&path.join("cover.gif"), 8, ON).is_some())));
    assert_eq!(heard.recv_timeout(Duration::from_secs(10)), Ok((None, false, false)));
}

#[test]
fn only_a_video_without_sound_named_as_a_cover_is_no_music() {
    let song = mp4(&[track(b"soun", b"mp4a", 0)]);
    let clip = mp4(&[track(b"vide", b"avc1", 640), track(b"soun", b"mp4a", 0)]);
    let other = mp4(&[track(b"vide", b"av01", 640)]);
    // What comes after a box that does not fit is not known.
    let damaged = mp4(&[track(b"vide", b"avc1", 640), u32::MAX.to_be_bytes().to_vec(), b"free".to_vec(), track(b"soun", b"mp4a", 0)]);
    let folder = Folder::new().with("cover.mp4", &film()).with("Folder.MP4", &other).with("album.mp4", &song).with("front.mp4", &clip).with("concert.mp4", &film()).with("motion.mp4", &damaged);
    let silent = |name: &str| is_silent_video(&folder.at(name));
    assert!(silent("cover.mp4") && silent("Folder.MP4"));
    for name in ["album.mp4", "front.mp4", "concert.mp4", "motion.mp4", "missing.mp4"] {
        assert!(!silent(name), "{name}");
    }
}

#[test]
fn a_video_is_told_by_its_picture_track() {
    assert!(plays(&mp4(&[track(b"soun", b"mp4a", 0), track(b"vide", b"avc1", 1080)])));
    assert!(plays(&mp4(&[track(b"vide", b"avc3", 640)])));
    assert!(!plays(&mp4(&[track(b"soun", b"mp4a", 0)])));
    assert!(!plays(&mp4(&[track(b"vide", b"av01", 640)])));
    assert!(!plays(&gif(8, 2)));
}

#[test]
fn a_video_cut_before_its_index_ends_is_not_one() {
    let whole = film();
    for cut in 0..whole.len() {
        assert!(!plays(&whole[..cut]), "cut at {cut}");
    }
}

#[test]
fn a_video_in_fragments_is_one_too() {
    let index = [track(b"vide", b"avc1", 640), boxed(b"mvex", &[])].concat();
    assert!(plays(&[boxed(b"ftyp", b"iso50000"), boxed(b"moov", &index)].concat()));
}

#[test]
fn a_profile_hardware_leaves_to_software_is_refused() {
    for (profile, taken) in [(66, true), (77, true), (100, true), (110, false), (122, false), (244, false)] {
        assert_eq!(plays(&mp4(&[described(b"vide", b"avc1", 640, 640, profile)])), taken, "profile {profile}");
    }
}

#[test]
fn a_video_is_measured_by_its_pictures_and_not_by_what_it_says() {
    let sized = |side, shown| plays(&mp4(&[described(b"vide", b"avc1", side, shown, 100)]));
    assert!(sized(MAX_VIDEO_EDGE as u16, 640) && sized(640, 8_192));
    assert!(!sized(MAX_VIDEO_EDGE as u16 + 1, 640) && !sized(0, 640));
}

#[test]
fn boxes_with_a_wide_size_or_up_to_the_end_are_followed() {
    let inner = track(b"vide", b"avc1", 640);
    let wide = [&1u32.to_be_bytes(), b"trak".as_slice(), &(inner.len() as u64 + 8).to_be_bytes(), &inner[8..]].concat();
    assert!(plays(&mp4(&[wide])));
    let mut last = mp4(&[inner]);
    let index = 16 + 508;
    last[index..index + 4].copy_from_slice(&0u32.to_be_bytes());
    assert!(plays(&last));
}

#[test]
fn sizes_that_lie_do_not_send_the_reader_around() {
    for size in 2..8u32 {
        let mut film = film();
        film[0..4].copy_from_slice(&size.to_be_bytes());
        assert!(!plays(&film), "a box of {size} bytes");
    }
    let wide = |size: u64| [&1u32.to_be_bytes(), b"free".as_slice(), &size.to_be_bytes()].concat();
    for size in [0, 15, u64::MAX, u64::MAX - 8] {
        assert!(!plays(&[boxed(b"ftyp", b"isom0000"), wide(size), film()].concat()), "a wide box of {size} bytes");
    }
    assert!(!plays(&[boxed(b"ftyp", b"isom0000"), u32::MAX.to_be_bytes().to_vec(), b"moov".to_vec()].concat()));
}

#[test]
fn only_so_many_boxes_are_passed_looking_for_the_index() {
    let index = boxed(b"moov", &track(b"vide", b"avc1", 640));
    let after = |passed: usize| plays(&[boxed(b"free", &[]).repeat(passed), index.clone()].concat());
    assert!(after(63) && !after(64));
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
fn an_index_over_its_limit_is_not_read() {
    let index = [track(b"vide", b"avc1", 64), boxed(b"free", &vec![0; 5 * 1024 * 1024])].concat();
    let whole = [boxed(b"ftyp", b"isom0000"), boxed(b"moov", &index)].concat();
    let mut from = Counted(Cursor::new(&whole), 0);
    assert!(!mp4::plays(&mut from, whole.len() as u64, ON));
    assert!(from.1 <= 64, "read {} bytes", from.1);
}

/// The threads of every reel are counted together, so these take turns.
static TURN: Mutex<()> = Mutex::new(());
const SOON: Duration = Duration::from_secs(10);
/// Long enough for a frame that should not come to have come.
const STILL: Duration = Duration::from_millis(250);

fn reel(folder: &Folder, name: &str) -> (Reel, Receiver<Option<Frame>>) {
    let (say, heard) = channel();
    let path = folder.at(name);
    let reel = Reel::start(Arc::new(folder.kept(u64::MAX)), 8, move |_| vec![path], move |frame| drop(say.send(frame)));
    (reel.expect("a thread is free"), heard)
}

fn color(heard: &Receiver<Option<Frame>>) -> [u8; 4] {
    let frame = heard.recv_timeout(SOON).expect("a frame comes").expect("it moves");
    assert_eq!((frame.side, frame.pixels.len()), (8, 8 * 8 * 4));
    frame.pixels[..4].try_into().unwrap()
}

#[test]
fn a_reel_goes_around_at_its_pace_and_waits_for_each_frame_to_be_taken() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = Folder::new().with("cover.gif", &gif_of(8, 8, 3, 50));
    let (reel, heard) = reel(&folder, "cover.gif");
    assert_eq!(color(&heard), COLORS[0]);
    let first = Instant::now();
    assert_eq!(heard.recv_timeout(STILL), Err(RecvTimeoutError::Timeout), "the first was not taken");
    for expected in [1, 2, 0, 1, 2, 0] {
        reel.taken();
        assert_eq!(color(&heard), COLORS[expected]);
    }
    // The second was late, and the five after it kept their time from there.
    assert!(first.elapsed() >= STILL + Duration::from_millis(5 * 50 - 5), "{:?}", first.elapsed());
}

#[test]
fn a_paused_reel_holds_and_goes_on_from_there() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = Folder::new().with("cover.gif", &gif(8, 3));
    let (reel, heard) = reel(&folder, "cover.gif");
    assert_eq!(color(&heard), COLORS[0]);
    reel.pause(true);
    reel.taken();
    assert_eq!(heard.recv_timeout(STILL), Err(RecvTimeoutError::Timeout));
    reel.pause(false);
    assert_eq!(color(&heard), COLORS[1]);
}

#[test]
fn a_reel_that_is_dropped_ends_and_says_nothing_more() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = Folder::new().with("cover.gif", &gif(8, 3));
    for paused in [false, true] {
        let (reel, heard) = reel(&folder, "cover.gif");
        color(&heard);
        reel.pause(paused);
        drop(reel);
        assert_eq!(heard.recv_timeout(SOON), Err(RecvTimeoutError::Disconnected));
    }
}

#[test]
fn a_reel_with_nothing_that_moves_says_so_once() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = Folder::new().with("cover.gif", &gif(8, 1));
    let (_reel, heard) = reel(&folder, "cover.gif");
    assert_eq!(heard.recv_timeout(SOON), Ok(None));
    assert_eq!(heard.recv_timeout(SOON), Err(RecvTimeoutError::Disconnected));
}

#[test]
fn a_reel_takes_the_first_that_moves() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = Folder::new().with("cover.webp", &webp(8, 1)).with("front.gif", &gif(8, 2));
    let (say, heard) = channel();
    let path = folder.0.path().to_owned();
    let _reel = Reel::start(Arc::new(folder.kept(u64::MAX)), 8, move |go_on| pictures(&path, go_on), move |frame| drop(say.send(frame))).unwrap();
    assert_eq!(color(&heard), COLORS[0]);
}

#[test]
fn threads_stuck_on_a_disk_do_not_pile_up() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = Folder::new();
    // One of the tests before may still be ending its own.
    let stuck = |free: Receiver<()>| {
        let until = Instant::now() + SOON;
        let free = Arc::new(Mutex::new(free));
        loop {
            let free = free.clone();
            let find = move |_: GoOn| { let _ = free.lock().unwrap().recv(); Vec::new() };
            match Reel::start(Arc::new(folder.kept(1)), 8, find, |_| {}) {
                Some(reel) => break reel,
                None => assert!(Instant::now() < until, "a thread never ended"),
            }
        }
    };
    let (holds, reels): (Vec<_>, Vec<_>) = (0..4).map(|_| { let (hold, free) = channel(); (hold, stuck(free)) }).unzip();
    drop(reels);
    assert!(Reel::start(Arc::new(folder.kept(1)), 8, |_| Vec::new(), |_| {}).is_none(), "a fifth one");
    drop(holds);
    drop(stuck(channel().1));
}

#[test]
fn a_cover_is_looked_for_above_the_discs_first_and_last_in_the_one_shown() {
    let folder = Folder::new().with("9.GIF", &gif(8, 2));
    let kept = || Arc::new(folder.kept(u64::MAX));
    let shown = folder.at("9.GIF").display().to_string();
    let set = ["Record/CD1", "Record", "Record/CD2"].map(PathBuf::from).to_vec();
    assert_eq!(MovingCover::new(kept(), set, "cover.jpg").unwrap().folders(), ["Record", "Record/CD1", "Record/CD2"].map(PathBuf::from));
    for still in ["", "covers/9.jpg"] {
        assert!(MovingCover::new(kept(), Vec::new(), still).is_none(), "nowhere to look");
    }
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let (say, heard) = channel();
    let cover = MovingCover::new(kept(), vec![folder.at("missing")], &shown).unwrap();
    let _reel = cover.start(8, move |frame| drop(say.send(frame))).expect("a thread is free");
    assert_eq!(color(&heard), COLORS[0]);
}
