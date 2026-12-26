//! A logo comes on a transparent ground, and is drawn on any theme.
use crate::Refused;
use image::{imageops, DynamicImage, ImageError, ImageReader, Limits, Rgb, RgbImage, RgbaImage};
use std::io::Cursor;

/// The size kept: what a high-density screen draws of the largest place.
const WIDE: u32 = 480;
const HIGH: u32 = 320;
/// The empty edge on each side.
const EDGE: u32 = 32;
/// How many times that size a logo seen whole is kept at.
const LARGEST: u32 = 3;
const LIGHT: [u8; 3] = [255, 255, 255];
const DARK: [u8; 3] = [24, 24, 27];

/// The logo as a JPEG, whole and centred on a light ground, or on a dark one
/// when it is drawn in white; `None` when it is not a picture that can be read.
pub fn grounded(bytes: &[u8]) -> Option<Vec<u8>> { kept_at(bytes, 1).ok() }

/// The same for one the listener chose, which they may view whole: as many
/// times larger as its own pixels fill. They are told why it cannot be.
pub fn grounded_large(bytes: &[u8]) -> Result<Vec<u8>, Refused> { kept_at(bytes, LARGEST) }

fn kept_at(bytes: &[u8], largest: u32) -> Result<Vec<u8>, Refused> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| Refused::Unreadable)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let logo = reader.decode().map_err(|error| if matches!(error, ImageError::Limits(_)) { Refused::TooLarge } else { Refused::Unreadable })?;
    let field = drawn(logo, largest).ok_or(Refused::Unreadable)?;
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90).encode_image(&field).map_err(|_| Refused::Unreadable)?;
    Ok(jpeg)
}

fn drawn(logo: DynamicImage, largest: u32) -> Option<RgbImage> {
    // Small first: what follows reads every pixel.
    let most = WIDE * 2 * largest;
    let logo = if logo.width() > most || logo.height() > most { logo.thumbnail(most, most) } else { logo };
    let logo = logo.into_rgba8();
    let ground = ground_of(&logo);
    let logo = trimmed(&logo)?;
    let fit = (f64::from(WIDE - 2 * EDGE) / f64::from(logo.width())).min(f64::from(HIGH - 2 * EDGE) / f64::from(logo.height()));
    let times = ((1.0 / fit).ceil() as u32).clamp(1, largest);
    let (wide, high, ratio) = (WIDE * times, HIGH * times, fit * f64::from(times));
    let side = |length: u32| (f64::from(length) * ratio).round().max(1.0) as u32;
    // Over the ground before it is resized: a clear pixel's own color must
    // not bleed into the edges.
    let flat = RgbImage::from_fn(logo.width(), logo.height(), |x, y| {
        let pixel = logo.get_pixel(x, y);
        let over = u32::from(pixel[3]);
        Rgb(std::array::from_fn(|c| ((u32::from(pixel[c]) * over + u32::from(ground[c]) * (255 - over)) / 255) as u8))
    });
    let fitted = imageops::resize(&flat, side(logo.width()), side(logo.height()), imageops::FilterType::Lanczos3);
    let mut field = RgbImage::from_pixel(wide, high, Rgb(ground));
    imageops::overlay(&mut field, &fitted, i64::from((wide - fitted.width()) / 2), i64::from((high - fitted.height()) / 2));
    Some(field)
}

/// Without its clear edges; `None` when there is nothing drawn.
fn trimmed(logo: &RgbaImage) -> Option<RgbaImage> {
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, _) in logo.enumerate_pixels().filter(|(_, _, pixel)| pixel[3] > 16) {
        (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x), bottom.max(y));
    }
    (left <= right).then(|| imageops::crop_imm(logo, left, top, right - left + 1, bottom - top + 1).to_image())
}

/// An opaque logo goes on with the color of its corners; one with clear
/// parts goes on white, unless it is drawn in white and has nothing dark. Ink that reaches
/// the corners is not a ground.
fn ground_of(logo: &RgbaImage) -> [u8; 3] {
    let (right, bottom) = (logo.width() - 1, logo.height() - 1);
    let corners = [(0, 0), (right, 0), (0, bottom), (right, bottom)].map(|(x, y)| logo.get_pixel(x, y).0);
    let near = |a: [u8; 4], b: [u8; 4]| (0..3).all(|c| a[c].abs_diff(b[c]) < 24);
    let opaque = logo.pixels().all(|pixel| pixel[3] > 250);
    if opaque && corners.iter().all(|corner| near(*corner, corners[0])) { return [corners[0][0], corners[0][1], corners[0][2]]; }
    let (mut drawn, mut pale, mut dark) = (0u64, 0u64, 0u64);
    for pixel in logo.pixels().filter(|pixel| pixel[3] > 128) {
        drawn += 1;
        pale += u64::from(pixel.0[..3].iter().all(|channel| *channel > 200));
        dark += u64::from(pixel.0[..3].iter().all(|channel| *channel < 80));
    }
    if pale * 10 > drawn * 3 && dark * 20 < drawn { DARK } else { LIGHT }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba};

    /// A 100 x 20 bar of `ink` in the middle of a clear 200 x 200 picture.
    fn kept(ink: [u8; 4], around: [u8; 4]) -> RgbImage {
        let logo = RgbaImage::from_fn(200, 200, |x, y| Rgba(if (50..150).contains(&x) && (90..110).contains(&y) { ink } else { around }));
        let mut png = Cursor::new(Vec::new());
        logo.write_to(&mut png, ImageFormat::Png).unwrap();
        image::load_from_memory(&grounded(png.get_ref()).unwrap()).unwrap().into_rgb8()
    }
    fn close(pixel: &Rgb<u8>, color: [u8; 3]) -> bool { (0..3).all(|c| pixel[c].abs_diff(color[c]) < 16) }

    #[test]
    fn a_clear_ground_never_turns_black_and_white_ink_stays_in_sight() {
        for (ink, ground) in [([200, 0, 0, 255], LIGHT), ([0, 0, 0, 255], LIGHT), ([255, 255, 255, 255], DARK)] {
            let field = kept(ink, [0, 0, 0, 0]);
            assert_eq!(field.dimensions(), (WIDE, HIGH));
            assert!(close(field.get_pixel(2, 2), ground), "{ink:?}");
            assert!(close(field.get_pixel(WIDE / 2, HIGH / 2), [ink[0], ink[1], ink[2]]), "{ink:?}");
            assert!(close(field.get_pixel(EDGE + 6, HIGH / 2), [ink[0], ink[1], ink[2]]), "it fills the width");
        }
    }

    #[test]
    fn letters_that_reach_the_corners_stay_in_sight() {
        let letter = RgbaImage::from_fn(90, 90, |x, y| Rgba(if !(30..60).contains(&x) || (40..50).contains(&y) { [0, 0, 0, 255] } else { [0; 4] }));
        assert!(close(drawn(DynamicImage::ImageRgba8(letter), 1).unwrap().get_pixel(2, 2), LIGHT));
    }

    #[test]
    fn white_letters_beside_a_color_stay_in_sight_and_a_dark_box_keeps_its_holes() {
        let ground = |ink: &dyn Fn(u32) -> [u8; 4]| *drawn(DynamicImage::ImageRgba8(RgbaImage::from_fn(90, 60, |x, _| Rgba(ink(x)))), 1).unwrap().get_pixel(2, 2);
        assert!(close(&ground(&|x| if x < 40 { [200, 0, 0, 255] } else if x < 50 { [0; 4] } else { [255; 4] }), DARK));
        assert!(close(&ground(&|x| if (40..50).contains(&x) { [0; 4] } else { [0, 0, 0, 255] }), LIGHT));
        assert!(close(&ground(&|x| if x < 40 { [0, 0, 0, 255] } else if x < 50 { [0; 4] } else { [255; 4] }), LIGHT));
    }

    #[test]
    fn an_opaque_logo_goes_on_in_its_own_color_and_an_empty_one_is_none() {
        assert!(close(kept([255, 255, 255, 255], [0, 60, 160, 255]).get_pixel(2, 2), [0, 60, 160]));
        assert!(drawn(DynamicImage::ImageRgba8(RgbaImage::new(40, 40)), 1).is_none());
        assert!(grounded(b"<svg/>").is_none());
    }
}
