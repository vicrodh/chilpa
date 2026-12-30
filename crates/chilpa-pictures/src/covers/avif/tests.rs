use super::*;

/// Red, green, blue and white quarters, 16 x 16, 4:2:0 in limited range;
/// 17 x 11, 4:4:4 in full range; and an 8 x 8 gray of 96, monochrome
/// (`fixtures/generate.py`).
const QUADRANTS_420: &[u8] = include_bytes!("fixtures/quadrants-420-limited.avif");
const QUADRANTS_444: &[u8] = include_bytes!("fixtures/quadrants-444-full.avif");
const GRAY_400: &[u8] = include_bytes!("fixtures/gray-400.avif");

const QUARTERS: [[u8; 3]; 4] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]];

/// A leading `ftyp` box of that major brand and those compatible ones.
fn ftyp(major: &[u8; 4], compatible: &[&[u8; 4]]) -> Vec<u8> {
    let size = 16 + 4 * compatible.len() as u32;
    let mut bytes = size.to_be_bytes().to_vec();
    bytes.extend_from_slice(b"ftyp");
    bytes.extend_from_slice(major);
    bytes.extend_from_slice(&[0, 0, 0, 0]);
    for brand in compatible {
        bytes.extend_from_slice(*brand);
    }
    bytes
}

/// Whether two colors are within `slack` of each other on every channel.
fn near(seen: &image::Rgb<u8>, wanted: [u8; 3], slack: u8) -> bool {
    seen.0.iter().zip(wanted).all(|(seen, wanted)| seen.abs_diff(wanted) <= slack)
}

/// The quarters' colors, read at the middle of each.
fn quarters(picture: &image::RgbImage) -> Vec<image::Rgb<u8>> {
    let (width, height) = picture.dimensions();
    let (left, right, top, bottom) = (width / 4, width / 2 + width / 4, height / 4, height / 2 + height / 4);
    [(left, top), (right, top), (left, bottom), (right, bottom)].into_iter().map(|(x, y)| *picture.get_pixel(x, y)).collect()
}

#[test]
fn an_avif_picture_is_known_by_the_brands_of_its_ftyp_box() {
    assert!(is_avif(QUADRANTS_420));
    assert!(is_avif(&ftyp(b"avif", &[b"mif1", b"miaf"])));
    assert!(is_avif(&ftyp(b"mif1", &[b"miaf", b"avif"])), "a compatible brand is enough");
    assert!(is_avif(&ftyp(b"avis", &[b"msf1"])), "an animated one too");
    assert!(!is_avif(&ftyp(b"heic", &[b"mif1", b"heic"])), "HEIF of another codec is not AVIF");
    assert!(!is_avif(&ftyp(b"isom", &[b"mp41"])));
    assert!(!is_avif(&[0xFF, 0xD8, 0xFF, 0xE0]));
    assert!(!is_avif(b""));
    let mut cut = ftyp(b"avif", &[b"mif1"]);
    cut.truncate(12);
    assert!(!is_avif(&cut), "a box that runs past the end is not read");
    let mut late = b"\0\0\0\x08free".to_vec();
    late.extend(ftyp(b"avif", &[]));
    assert!(!is_avif(&late), "the ftyp box comes first");
}

#[test]
fn the_colr_box_says_the_matrix_and_the_range() {
    assert_eq!(nclx(QUADRANTS_420), Some((6, false)), "BT.601, limited");
    assert_eq!(nclx(QUADRANTS_444), Some((6, true)), "BT.601, full");
    assert_eq!(nclx(&ftyp(b"avif", &[b"mif1"])), None, "no meta box, no colors");
}

#[test]
fn samples_map_to_their_range() {
    let limited = Scale::new(10, false);
    assert_eq!((limited.luma(64), limited.luma(940), limited.chroma(512)), (0.0, 1.0, 0.0));
    let full = Scale::new(8, true);
    assert_eq!((full.luma(0), full.luma(255), full.chroma(128)), (0.0, 1.0, 0.0));
    assert_eq!(weights(MATRIX_UNSPECIFIED), weights(6), "unspecified is read as BT.601");
}

#[test]
fn an_avif_picture_decodes_to_its_colors() {
    let picture = decode(QUADRANTS_420).expect("4:2:0, limited range");
    assert_eq!(picture.dimensions(), (16, 16));
    for (seen, wanted) in quarters(&picture).iter().zip(QUARTERS) {
        assert!(near(seen, wanted, 12), "{seen:?} for {wanted:?}");
    }

    let picture = decode(QUADRANTS_444).expect("4:4:4, full range, odd sides");
    assert_eq!(picture.dimensions(), (17, 11));
    for (seen, wanted) in quarters(&picture).iter().zip(QUARTERS) {
        assert!(near(seen, wanted, 12), "{seen:?} for {wanted:?}");
    }

    let picture = decode(GRAY_400).expect("monochrome");
    assert_eq!(picture.dimensions(), (8, 8));
    assert!(picture.pixels().all(|seen| near(seen, [96, 96, 96], 3)), "{:?}", picture.get_pixel(0, 0));
}

#[test]
fn an_avif_picture_becomes_a_jpeg_of_the_same_size() {
    let jpeg = to_jpeg(QUADRANTS_420).expect("a JPEG");
    assert_eq!(image::guess_format(&jpeg).ok(), Some(image::ImageFormat::Jpeg));
    let read = image::load_from_memory(&jpeg).unwrap().into_rgb8();
    assert_eq!(read.dimensions(), (16, 16));
    assert!(near(&quarters(&read)[0], QUARTERS[0], 40), "red stays red: {:?}", quarters(&read)[0]);
}

#[test]
fn what_is_not_a_whole_avif_picture_gives_no_jpeg() {
    assert_eq!(to_jpeg(&ftyp(b"avif", &[b"mif1", b"miaf"])), None, "a header alone");
    assert_eq!(to_jpeg(&QUADRANTS_420[..QUADRANTS_420.len() / 2]), None, "cut in half");
    assert_eq!(to_jpeg(b"<!doctype html>"), None);
}
