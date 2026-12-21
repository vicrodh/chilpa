//! A track of a disc image goes to a player as a DSF of its own: the one-bit
//! samples the disc carries, laid out as DSF, with an ID3v2 tag at the end.
//! Nothing is written on this computer: the copy reads the image as it goes.
use chilpa_core::dsf_stream::DsfStream;
use chilpa_sync::{Input, Render, Rendition};
use serde::{Deserialize, Serialize};
use std::io::{self, Cursor, Read};
use std::path::PathBuf;

pub(crate) struct Disc;

/// What makes the same bytes again: the track and the Library's names for it.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe { source: PathBuf, title: String, album_artist: String, album: String, number: u32 }

/// The disc's own names, with the Library's title, album artist and number
/// over them. The album keeps the disc's name: the Library's may carry the
/// disc number for the folder.
fn tag(stream: &DsfStream, recipe: &Recipe) -> io::Result<Vec<u8>> {
    let mut tags = stream.tags().cloned().unwrap_or_default();
    if !recipe.title.is_empty() { tags.title = Some(recipe.title.clone()); }
    if !recipe.album_artist.is_empty() { tags.album_artist = Some(recipe.album_artist.clone()); }
    if tags.artists.is_empty() && !recipe.album_artist.is_empty() { tags.artists = vec![recipe.album_artist.clone()]; }
    if tags.album.as_deref().is_none_or(str::is_empty) { tags.album = Some(recipe.album.clone()); }
    if let Ok(number) = u16::try_from(recipe.number) { tags.track_number = Some(number); }
    chilpa_tags::id3v2_bytes(&tags).map_err(io::Error::other)
}

fn open(recipe: &Recipe) -> io::Result<(DsfStream, Vec<u8>)> {
    let stream = DsfStream::open(&recipe.source).map_err(io::Error::other)?;
    let tag = tag(&stream, recipe)?;
    Ok((stream, tag))
}

impl Render for Disc {
    fn describe(&self, input: &Input) -> Option<io::Result<Rendition>> {
        let (image, _) = chilpa_core::sacd_tracks::parse(&input.source)?;
        let recipe = Recipe { source: input.source.clone(), title: input.title.clone(), album_artist: input.artist.clone(),
            album: input.album.clone(), number: input.track_number };
        Some(open(&recipe).and_then(|(stream, tag)| Ok(Rendition {
            file: image,
            length: stream.length() + tag.len() as u64,
            extension: "dsf".into(),
            recipe: serde_json::to_string(&recipe).map_err(io::Error::other)?,
        })))
    }

    fn open(&self, recipe: &str) -> io::Result<Box<dyn Read + Send>> {
        let recipe: Recipe = serde_json::from_str(recipe).map_err(io::Error::other)?;
        let (stream, tag) = open(&recipe)?;
        let length = stream.length();
        let mut body = stream.read(0, length)?;
        // The `DSD ` chunk names the file's size and where its tag starts.
        let mut head = [0u8; 28];
        body.read_exact(&mut head)?;
        head[12..20].copy_from_slice(&(length + tag.len() as u64).to_le_bytes());
        head[20..28].copy_from_slice(&length.to_le_bytes());
        Ok(Box::new(Cursor::new(head).chain(body).chain(Cursor::new(tag))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two-track SACD image `chilpa-core` tests its DSF stream with.
    fn sacd_image(name: &str) -> std::path::PathBuf {
        const SECTOR: usize = 2048;
        const AREA: u32 = 540;
        const AUDIO_START: u32 = 550;
        const AUDIO_END: u32 = 569;
        fn sector(img: &mut [u8], lsn: u32) -> &mut [u8] { let at = lsn as usize * SECTOR; &mut img[at..at + SECTOR] }
        let be32 = |v: u32| v.to_be_bytes();
        let mut img = vec![0u8; 600 * SECTOR];
        {
            let m = sector(&mut img, 510);
            m[..8].copy_from_slice(b"SACDMTOC");
            m[8] = 1; m[9] = 20;
            m[0x40..0x44].copy_from_slice(&be32(AREA));
            m[0x54..0x56].copy_from_slice(&5u16.to_be_bytes());
            m[0x80] = 1; m[0x8a] = 2;
        }
        {
            let t = sector(&mut img, 511);
            t[..8].copy_from_slice(b"SACDText");
            t[0x10..0x12].copy_from_slice(&0x40u16.to_be_bytes());
            t[0x12..0x14].copy_from_slice(&0x80u16.to_be_bytes());
            t[0x40..0x40 + 18].copy_from_slice(b"Agents Of Fortune\0");
            t[0x80..0x80 + 17].copy_from_slice(b"Blue \xD6yster Cult\0");
        }
        {
            let a = sector(&mut img, AREA);
            a[..8].copy_from_slice(b"TWOCHTOC");
            a[0x14] = 4; a[0x15] = 2; a[0x20] = 2; a[0x41] = 2; a[0x45] = 2;
            a[0x48..0x4c].copy_from_slice(&be32(AUDIO_START));
            a[0x4c..0x50].copy_from_slice(&be32(AUDIO_END));
            a[0x5a] = 2;
            a[0x80..0x82].copy_from_slice(&3u16.to_be_bytes());
        }
        const SECOND: usize = 8 + 255 * 4;
        {
            let t1 = sector(&mut img, AREA + 1);
            t1[..8].copy_from_slice(b"SACDTRL1");
            t1[8..12].copy_from_slice(&be32(AUDIO_START));
            t1[12..16].copy_from_slice(&be32(AUDIO_START + 10));
            t1[SECOND..SECOND + 4].copy_from_slice(&be32(10));
            t1[SECOND + 4..SECOND + 8].copy_from_slice(&be32(10));
        }
        {
            let t2 = sector(&mut img, AREA + 2);
            t2[..8].copy_from_slice(b"SACDTRL2");
            t2[12..16].copy_from_slice(&[0, 1, 0, 0]);
            t2[SECOND..SECOND + 4].copy_from_slice(&[0, 0, 2, 0]);
            t2[SECOND + 4..SECOND + 8].copy_from_slice(&[0, 0, 2, 0]);
        }
        {
            let b = sector(&mut img, AREA + 3);
            b[..8].copy_from_slice(b"SACDTTxt");
            b[8..10].copy_from_slice(&(SECTOR as u16 + 0x20).to_be_bytes());
            b[10..12].copy_from_slice(&(SECTOR as u16 + 0x80).to_be_bytes());
        }
        {
            let b = sector(&mut img, AREA + 4);
            b[0x20] = 1; b[0x24] = 1;
            b[0x26..0x26 + 30].copy_from_slice(b"This Ain't The Summer Of Love\0");
            b[0x80] = 1; b[0x84] = 1;
            b[0x86..0x86 + 17].copy_from_slice(b"True Confessions\0");
        }
        for (i, lsn) in (AUDIO_START..=AUDIO_END).enumerate() {
            let s = sector(&mut img, lsn);
            s[0] = (1 << 5) | (1 << 2);
            let header = 1 + 2 + 3;
            let w: u16 = 0x8000 | (2 << 11) | (SECTOR - header) as u16;
            s[1..3].copy_from_slice(&w.to_be_bytes());
            s[4] = (i / 75) as u8;
            s[5] = (i % 75) as u8;
            for (k, b) in s[header..].iter_mut().enumerate() { *b = ((i * 2042 + k) % 251) as u8 ^ 0xa5; }
        }
        let path = std::env::temp_dir().join(format!("chilpa-device-disc-{name}.iso"));
        std::fs::write(&path, img).unwrap();
        path
    }

    #[test]
    fn a_disc_track_becomes_a_dsf_whose_tag_carries_the_library_names() {
        let image = sacd_image("tagged");
        let input = Input { id: "key".into(), source: format!("sacd:{}#1", image.display()).into(), artist: "Blue Öyster Cult".into(),
            album: "Agents Of Fortune - Disc 1".into(), title: "This Ain't The Summer Of Love".into(), track_number: 1, position: None };
        let rendition = Disc.describe(&input).unwrap().unwrap();
        assert_eq!((rendition.file.as_path(), rendition.extension.as_str()), (image.as_path(), "dsf"));
        let mut bytes = Vec::new();
        Disc.open(&rendition.recipe).unwrap().read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes.len() as u64, rendition.length, "the copy is as long as the review measured");
        let stream = DsfStream::open(&input.source).unwrap();
        let mut plain = Vec::new();
        stream.read(0, stream.length()).unwrap().read_to_end(&mut plain).unwrap();
        let u64_at = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
        assert_eq!((u64_at(12), u64_at(20)), (bytes.len() as u64, stream.length()), "the size and where the tag starts");
        assert_eq!((&bytes[..12], &bytes[28..plain.len()]), (&plain[..12], &plain[28..]), "the samples are the disc's");
        let dsf = image.with_extension("dsf");
        std::fs::write(&dsf, &bytes).unwrap();
        let read = chilpa_tags::read(&dsf);
        let _ = std::fs::remove_file(&dsf);
        let tags = read.unwrap().tags;
        assert_eq!(tags.title.as_deref(), Some("This Ain't The Summer Of Love"));
        assert_eq!(tags.album.as_deref(), Some("Agents Of Fortune"), "the disc's own album name, without the folder's disc number");
        assert_eq!(tags.album_artist.as_deref(), Some("Blue Öyster Cult"));
        assert_eq!(tags.track_number, Some(1));
        let plain_file = Input { source: image.clone(), ..input };
        assert!(Disc.describe(&plain_file).is_none(), "a file of its own is copied as it is");
    }
}
