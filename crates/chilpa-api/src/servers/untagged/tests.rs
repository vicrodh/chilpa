use super::*;
use std::cell::RefCell;

/// A file on a media server that answers ranges as the lab's does: a part
/// that runs past the end is refused (416), and what was asked is kept.
struct Served {
    file: Vec<u8>,
    asked: RefCell<Vec<(u64, u64)>>,
    ranges: bool,
}

impl Served {
    fn new(file: Vec<u8>) -> Self {
        Self { file, asked: RefCell::new(Vec::new()), ranges: true }
    }

    fn fetch(&self, _url: &str, first: u64, last: u64) -> Result<Part, String> {
        self.asked.borrow_mut().push((first, last));
        if !self.ranges {
            return Err("the server sent more than was asked for".into());
        }
        if last >= self.file.len() as u64 {
            return Ok(Part { status: 416, bytes: Vec::new() });
        }
        Ok(Part { status: 206, bytes: self.file[first as usize..=last as usize].to_vec() })
    }

    fn bytes_read(&self) -> u64 {
        self.asked.borrow().iter().map(|(first, last)| last - first + 1).sum()
    }
}

fn synchsafe(n: usize) -> [u8; 4] {
    [(n >> 21) as u8 & 0x7f, (n >> 14) as u8 & 0x7f, (n >> 7) as u8 & 0x7f, n as u8 & 0x7f]
}

fn frame(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend(synchsafe(body.len()));
    out.extend([0, 0]);
    out.extend(body);
    out
}

fn text(id: &[u8; 4], value: &str) -> Vec<u8> {
    let mut body = vec![3];
    body.extend(value.as_bytes());
    frame(id, &body)
}

pub(crate) const COVER: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 9, 8, 7];

/// An ID3v2.4 tag as a tagger writes one for a record of the lab.
pub(crate) fn id3() -> Vec<u8> {
    let mut picture = vec![0];
    picture.extend(b"image/jpeg\0");
    picture.extend([3, 0]);
    picture.extend(COVER);
    let frames = [
        text(b"TIT2", "Kaneda"),
        text(b"TPE1", "Geinoh Yamashirogumi"),
        text(b"TPE2", "Geinoh Yamashirogumi"),
        text(b"TALB", "Symphonic Suite AKIRA 2016"),
        text(b"TRCK", "1/10"),
        text(b"TDRC", "2016-01-01"),
        frame(b"APIC", &picture),
    ]
    .concat();
    let mut tag = b"ID3\x04\x00\x00".to_vec();
    tag.extend(synchsafe(frames.len()));
    tag.extend(frames);
    tag
}

fn chunk(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend((payload.len() as u64).to_be_bytes());
    out.extend(payload);
    if payload.len() % 2 == 1 {
        out.push(0);
    }
    out
}

/// A DSDIFF file with `samples` bytes of DSD and its tag after them, where
/// taggers put it.
pub(crate) fn dff(samples: usize, tag: Option<Vec<u8>>) -> Vec<u8> {
    let mut prop = b"SND ".to_vec();
    prop.extend(chunk(b"FS  ", &2_822_400u32.to_be_bytes()));
    prop.extend(chunk(b"CHNL", b"\x00\x02SLFTSRGT"));
    let mut form = b"DSD ".to_vec();
    form.extend(chunk(b"FVER", &0x0105_0000u32.to_be_bytes()));
    form.extend(chunk(b"PROP", &prop));
    form.extend(chunk(b"DSD ", &vec![0x69; samples]));
    if let Some(tag) = tag {
        form.extend(chunk(b"ID3 ", &tag));
    }
    chunk(b"FRM8", &form)
}

/// A DSF file with `samples` bytes of DSD and its tag at the end.
fn dsf(samples: usize, tag: Option<Vec<u8>>) -> Vec<u8> {
    let tag = tag.unwrap_or_default();
    let starts = 28 + 52 + 12 + samples;
    let length = starts + tag.len();
    let mut file = b"DSD ".to_vec();
    file.extend(28u64.to_le_bytes());
    file.extend((length as u64).to_le_bytes());
    file.extend((if tag.is_empty() { 0 } else { starts as u64 }).to_le_bytes());
    file.extend(b"fmt ");
    file.extend([0u8; 48]);
    file.extend(b"data");
    file.extend(((12 + samples) as u64).to_le_bytes());
    file.extend(vec![0x69; samples]);
    file.extend(tag);
    file
}

pub(crate) const SAMPLES: usize = 1 << 20;

#[test]
fn a_dsdiff_tag_after_the_samples_is_read_without_reading_them() {
    let served = Served::new(dff(SAMPLES, Some(id3())));
    let Read::Tag(tag) = tag_of(&|u, f, l| served.fetch(u, f, l), "http://lab/1.dsd") else { panic!("the tag is read") };
    assert_eq!(tag.tags.album.as_deref(), Some("Symphonic Suite AKIRA 2016"));
    assert_eq!(tag.tags.artists, ["Geinoh Yamashirogumi"]);
    assert_eq!(tag.tags.track_number, Some(1));
    assert_eq!(tag.cover, Some((COVER.to_vec(), "jpg")));
    let (asked, read) = (served.asked.borrow().len(), served.bytes_read());
    assert_eq!(asked, 2, "its head and what follows the samples");
    assert!(read < HEAD + 4096, "{read} bytes read of a file of {}", served.file.len());
    let last = served.asked.borrow().last().copied().unwrap();
    assert_eq!(last.1, served.file.len() as u64 - 1, "no part runs past the end");
}

#[test]
fn a_dsf_tag_is_read_where_the_file_says_it_starts() {
    let served = Served::new(dsf(SAMPLES, Some(id3())));
    let Read::Tag(tag) = tag_of(&|u, f, l| served.fetch(u, f, l), "http://lab/1.dsd") else { panic!("the tag is read") };
    assert_eq!(tag.tags.title.as_deref(), Some("Kaneda"));
    assert!(served.bytes_read() < HEAD + 4096);
}

#[test]
fn a_file_without_a_tag_says_nothing_and_one_not_given_now_is_missed() {
    for file in [dff(SAMPLES, None), dsf(SAMPLES, None), vec![0; 100], b"fLaC".repeat(2000)] {
        let served = Served::new(file);
        assert!(matches!(tag_of(&|u, f, l| served.fetch(u, f, l), "u"), Read::Nothing));
    }
    let mut served = Served::new(dff(SAMPLES, Some(id3())));
    served.ranges = false;
    assert!(matches!(tag_of(&|u, f, l| served.fetch(u, f, l), "u"), Read::Missed), "a server that sends the whole file");
    assert_eq!(served.asked.borrow().len(), 1);
}

fn listed(codec: &str, folder: &[&str]) -> chilpa_servers::Track {
    chilpa_servers::Track {
        id: "64$2$0".into(),
        title: "01 Kaneda".into(),
        album_id: if folder.is_empty() { String::new() } else { "64$2\u{1f}".into() },
        codec: Some(codec.into()),
        revision: Some("00ff00ff00ff00ff http://lab/MediaItems/48.dsd".into()),
        complete: true,
        folder: folder.iter().map(|f| f.to_string()).collect(),
        ..Default::default()
    }
}

#[test]
fn a_dsd_track_without_a_record_takes_its_file_s_tag_and_cover() {
    let served = Served::new(dff(SAMPLES, Some(id3())));
    let mut t = listed("dff", &["[Hi-Res] AKIRA folder (diff DSD256)"]);
    let cover = complete(&mut t, "http://lab/MediaItems/48.dsd", &|u, f, l| served.fetch(u, f, l), &mut Budget::new());
    assert_eq!(cover, Some((COVER.to_vec(), "jpg")));
    assert_eq!((t.title.as_str(), t.artist.as_str(), t.album.as_str()), ("Kaneda", "Geinoh Yamashirogumi", "Symphonic Suite AKIRA 2016"));
    assert_eq!((t.album_artist.as_str(), t.number, t.year), ("Geinoh Yamashirogumi", Some(1), Some(2016)));
    assert_eq!(t.album_id, "64$2\u{1f}Symphonic Suite AKIRA 2016", "grouped as the server's own records are");
    assert_eq!(t.revision.as_deref(), Some("00ff00ff00ff00ff-tag1 http://lab/MediaItems/48.dsd"), "read: the next sync keeps it");
    assert_eq!(revision_read(Some("00ff00ff00ff00ff http://lab/MediaItems/48.dsd")).as_deref(), t.revision.as_deref());
}

#[test]
fn without_a_tag_the_folder_names_the_record_and_the_file_name_the_track() {
    let served = Served::new(dff(SAMPLES, None));
    let mut t = listed("dff", &["[Hi-Res] Symphonic Suite AKIRA 2016 (diff DSD256 11.2MHz)"]);
    assert_eq!(complete(&mut t, "u", &|u, f, l| served.fetch(u, f, l), &mut Budget::new()), None);
    assert_eq!((t.album.as_str(), t.number, t.title.as_str()), ("[Hi-Res] Symphonic Suite AKIRA 2016", Some(1), "Kaneda"));
    assert_eq!(t.album_id, "64$2\u{1f}");

    // A file that is not DSD is not read: the server read its tags.
    let mut flac = listed("flac", &["Record"]);
    complete(&mut flac, "u", &|_, _, _| panic!("nothing is read"), &mut Budget::new());
    assert_eq!(flac.album, "Record");
    // A record the server named stays, and nothing is read.
    let mut named = chilpa_servers::Track { album: "Named".into(), ..listed("dff", &[]) };
    complete(&mut named, "u", &|_, _, _| panic!("nothing is read"), &mut Budget::new());
    assert_eq!(named.album, "Named");
}

#[test]
fn a_tag_not_read_now_is_read_at_the_next_sync() {
    let mut served = Served::new(dff(SAMPLES, Some(id3())));
    served.ranges = false;
    let mut t = listed("dff", &["Record"]);
    complete(&mut t, "u", &|u, f, l| served.fetch(u, f, l), &mut Budget::new());
    assert_eq!(t.album, "Record", "the folder meanwhile");
    assert_eq!(t.revision.as_deref(), Some("00ff00ff00ff00ff-unread http://lab/MediaItems/48.dsd"), "a revision the next sync does not find");
    let kept = t.revision.as_deref().and_then(|r| r.split_once(' ')).map(|(_, kept)| kept);
    assert_eq!(kept, Some("http://lab/MediaItems/48.dsd"), "the stream reads its res where it did");

    let mut spent = Budget { reads: PER_SYNC, began: None };
    let mut later = listed("dff", &[]);
    complete(&mut later, "u", &|_, _, _| panic!("past the budget nothing is read"), &mut spent);
    assert!(later.revision.as_deref().is_some_and(|r| r.contains("-unread ")));
}
