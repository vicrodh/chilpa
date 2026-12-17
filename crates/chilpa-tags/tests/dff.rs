//! DSDIFF, which the tag library underneath does not read either.
//!
//! Its length and format are in its own chunks, and its tag, when it has
//! one, is an ID3v2 tag in a chunk called `ID3 `, which the format does not
//! define but is where every program that tags a DSDIFF puts it.

use chilpa_tags::read;
use lofty::config::WriteOptions;
use lofty::tag::{Accessor, Tag, TagExt, TagType};
use std::path::PathBuf;

const RATE: u32 = 2_822_400;
mod support;

fn chunk(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    out.extend_from_slice(payload);
    if payload.len() % 2 == 1 {
        out.push(0);
    }
    out
}

/// A two channel DSDIFF holding `seconds` of DSD silence, with `tag` in an
/// `ID3 ` chunk after the samples, or with no tag.
fn dff(name: &str, seconds: u32, tag: Option<&Tag>) -> PathBuf {
    let mut extra = Vec::new();
    if let Some(tag) = tag {
        let mut id3 = Vec::new();
        tag.dump_to(&mut id3, WriteOptions::default()).unwrap();
        extra.extend(chunk(b"ID3 ", &id3));
    }
    dff_with(name, seconds, extra)
}

/// The same file with `extra` chunks after the samples.
fn dff_with(name: &str, seconds: u32, extra: Vec<u8>) -> PathBuf {
    let mut prop = b"SND ".to_vec();
    prop.extend(chunk(b"FS  ", &RATE.to_be_bytes()));
    let mut channel_ids = 2u16.to_be_bytes().to_vec();
    channel_ids.extend_from_slice(b"SLFTSRGT");
    prop.extend(chunk(b"CHNL", &channel_ids));
    prop.extend(chunk(b"CMPR", b"DSD \x0enot compressed"));
    let bytes = (RATE / 8 * seconds * 2) as usize;
    let mut form = b"DSD ".to_vec();
    form.extend(chunk(b"FVER", &0x0105_0000u32.to_be_bytes()));
    form.extend(chunk(b"PROP", &prop));
    form.extend(chunk(b"DSD ", &vec![0x69; bytes]));
    form.extend(extra);
    let path = std::env::temp_dir().join(format!("chilpa-tags-{name}.dff"));
    std::fs::write(&path, chunk(b"FRM8", &form)).unwrap();
    path
}

#[test]
fn a_dsdiff_file_has_its_tags_its_length_and_its_format_read() {
    let mut tag = Tag::new(TagType::Id3v2);
    tag.set_title("Proud Mary".into());
    tag.set_album("Bayou Country".into());
    let path = dff("tagged", 3, Some(&tag));
    let info = read(&path).expect("a DSDIFF file can be read");
    assert_eq!(info.tags.title.as_deref(), Some("Proud Mary"));
    assert_eq!(info.tags.album.as_deref(), Some("Bayou Country"));
    assert_eq!(info.duration.as_secs(), 3, "it lasted {:?}", info.duration);
    assert_eq!(info.sample_rate_hz, Some(RATE));
    assert_eq!(info.channels, Some(2));
    assert_eq!(info.bit_depth, Some(1));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_dsdiff_id3_carries_disc_subtitle_and_work() {
    let path = dff_with("disc-work", 1, chunk(b"ID3 ", &support::id3_disc_work()));
    let info = read(&path).unwrap();
    assert_eq!(info.tags.disc_subtitle.as_deref(), Some("Scene One"));
    assert_eq!(info.tags.work.as_deref(), Some("Das Rheingold"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_dsdiff_file_without_tags_still_has_its_length() {
    let path = dff("untagged", 2, None);
    let info = read(&path).expect("a DSDIFF file without tags can be read");
    assert_eq!(info.tags.title, None);
    assert_eq!(info.duration.as_secs(), 2);
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_dsdiff_file_without_id3_says_its_artist_and_title_the_formats_way() {
    // A count, then the text: what `DIAR` and `DITI` hold.
    let text = |s: &str| {
        let mut out = (s.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(s.as_bytes());
        out
    };
    let mut extra = chunk(b"DIAR", &text("Paul McCartney & Wings"));
    extra.extend(chunk(b"DITI", &text("Band On The Run")));
    let path = dff_with("comments", 1, extra);
    let info = read(&path).expect("the file can be read");
    assert_eq!(info.tags.artists, ["Paul McCartney & Wings"]);
    assert_eq!(info.tags.title.as_deref(), Some("Band On The Run"));
    assert_eq!(info.tags.album, None, "the format names no album");
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_tag_fetched_alone_reads_as_it_does_inside_its_file() {
    use lofty::picture::{MimeType, Picture, PictureType};
    let mut tag = Tag::new(TagType::Id3v2);
    tag.set_title("Kaneda".into());
    tag.set_artist("Geinoh Yamashirogumi".into());
    tag.set_album("Symphonic Suite AKIRA".into());
    tag.set_track(1);
    let cover = vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
    tag.push_picture(Picture::unchecked(cover.clone()).pic_type(PictureType::CoverFront).mime_type(MimeType::Jpeg).build());
    let path = dff("loose", 1, Some(&tag));
    let mut id3 = Vec::new();
    tag.dump_to(&mut id3, WriteOptions::default()).unwrap();

    let loose = chilpa_tags::read_id3(id3).expect("the tag on its own is read");
    assert_eq!(loose.tags, read(&path).unwrap().tags, "the same tags as inside the file");
    assert_eq!(loose.tags.album.as_deref(), Some("Symphonic Suite AKIRA"));
    assert_eq!(loose.tags.track_number, Some(1));
    assert_eq!(loose.cover, Some((cover, "jpg")));
    assert!(chilpa_tags::read_id3(b"not a tag".to_vec()).is_none());
    let _ = std::fs::remove_file(path);
}

/// A DSDIFF with `CMPR` "DST " whose `DST ` chunk holds an `FRTE` of
/// `frames` at `frame_rate`, then two small frames: far less than the raw
/// DSD the duration stands for.
fn dst_dff(name: &str, frames: u32, frame_rate: u16, extra: Vec<u8>) -> PathBuf {
    let mut prop = b"SND ".to_vec();
    prop.extend(chunk(b"FS  ", &RATE.to_be_bytes()));
    let mut channel_ids = 2u16.to_be_bytes().to_vec();
    channel_ids.extend_from_slice(b"SLFTSRGT");
    prop.extend(chunk(b"CHNL", &channel_ids));
    prop.extend(chunk(b"CMPR", b"DST \x0ecompressed....."));
    let mut count = frames.to_be_bytes().to_vec();
    count.extend_from_slice(&frame_rate.to_be_bytes());
    let mut dst = chunk(b"FRTE", &count);
    dst.extend(chunk(b"DSTF", &[1, 2, 3, 4]));
    dst.extend(chunk(b"DSTF", &[5, 6, 7, 8]));
    let mut form = b"DSD ".to_vec();
    form.extend(chunk(b"FVER", &0x0105_0000u32.to_be_bytes()));
    form.extend(chunk(b"PROP", &prop));
    form.extend(chunk(b"DST ", &dst));
    form.extend(extra);
    let path = std::env::temp_dir().join(format!("chilpa-tags-{name}.dff"));
    std::fs::write(&path, chunk(b"FRM8", &form)).unwrap();
    path
}

#[test]
fn a_dst_dsdiff_lasts_as_many_frames_as_its_frame_count_says() {
    let path = dst_dff("dst-length", 7_500, 75, Vec::new());
    let info = read(&path).expect("a DST DSDIFF can be read");
    assert_eq!(info.duration, std::time::Duration::from_secs(100), "7,500 frames at 75 a second");
    assert_eq!(info.sample_rate_hz, Some(RATE));
    assert_eq!(info.channels, Some(2));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_dst_dsdiff_keeps_its_tags() {
    let mut tag = Tag::new(TagType::Id3v2);
    tag.set_title("Compressed".into());
    let mut id3 = Vec::new();
    tag.dump_to(&mut id3, WriteOptions::default()).unwrap();
    let path = dst_dff("dst-tags", 150, 75, chunk(b"ID3 ", &id3));
    let info = read(&path).expect("the file can be read");
    assert_eq!(info.tags.title.as_deref(), Some("Compressed"));
    assert_eq!(info.duration.as_secs(), 2);
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_dst_dsdiff_with_a_useless_frame_count_has_no_length_and_still_reads() {
    for (name, frames, rate) in [("dst-zero-rate", 150, 0u16), ("dst-no-frames", 0, 75)] {
        let path = dst_dff(name, frames, rate, Vec::new());
        let info = read(&path).expect("the file can be read");
        assert_eq!(info.duration, std::time::Duration::ZERO, "{name}");
        let _ = std::fs::remove_file(path);
    }
}

#[test]
fn a_vinyl_rip_says_its_side_and_place_and_no_number() {
    // A vinyl rip in DST, as most are: its TRCK is the sleeve's "A1".
    for (written, label) in [("A1", "A1"), ("b2", "B2"), ("D3/13", "D3")] {
        let id3 = support::id3_texts(&[(b"TIT2", "Dopamine"), (b"TRCK", written)]);
        let path = dst_dff(&format!("sided-{label}"), 75, 75, chunk(b"ID3 ", &id3));
        let tags = read(&path).expect("the file can be read").tags;
        assert_eq!(tags.title.as_deref(), Some("Dopamine"));
        assert_eq!((tags.track_number, tags.position.as_deref()), (None, Some(label)), "{written}");
        let _ = std::fs::remove_file(path);
    }
    // Lofty reads no tag from one short frame alone (25 bytes), so a title goes with it.
    let id3 = support::id3_texts(&[(b"TIT2", "Grace"), (b"TRCK", "3/12")]);
    let path = dst_dff("numbered", 75, 75, chunk(b"ID3 ", &id3));
    let tags = read(&path).expect("the file can be read").tags;
    assert_eq!((tags.track_number, tags.position), (Some(3), None), "a number stays a number");
    let _ = std::fs::remove_file(path);
}
