//! An ID3v2 tag as bytes, for a file made here rather than edited: a track of
//! a disc image becomes a DSF on a player, and a DSF keeps its names in an
//! ID3v2 tag at its end.

use crate::Tags;

/// The tag with what `tags` names: title, artists, album, album artist, date,
/// genres, composers and the track and disc numbers. It is ID3v2.4 with UTF-8
/// text and no padding, its frames always in this order, so the same tags give
/// the same bytes.
pub fn id3v2_bytes(tags: &Tags) -> Result<Vec<u8>, String> {
    let one = |value: &Option<String>| value.iter().cloned().collect::<Vec<_>>();
    let number = |n: Option<u16>| n.filter(|n| *n > 0).map(|n| n.to_string());
    let disc = match (number(tags.disc_number), number(tags.disc_total)) {
        (Some(disc), Some(total)) => Some(format!("{disc}/{total}")),
        (disc, _) => disc,
    };
    let frames: [(&[u8; 4], Vec<String>); 9] = [
        (b"TIT2", one(&tags.title)),
        (b"TPE1", tags.artists.clone()),
        (b"TALB", one(&tags.album)),
        (b"TPE2", one(&tags.album_artist)),
        (b"TDRC", one(&tags.date)),
        (b"TCON", tags.genres.clone()),
        (b"TCOM", tags.composers.clone()),
        (b"TRCK", number(tags.track_number).or_else(|| tags.position.clone()).into_iter().collect()),
        (b"TPOS", disc.into_iter().collect()),
    ];
    let mut body = Vec::new();
    for (id, values) in frames {
        let values: Vec<&str> = values.iter().map(String::as_str).filter(|value| !value.is_empty()).collect();
        if values.is_empty() { continue; }
        // UTF-8, and in v2.4 several values of one frame are split by a NUL.
        let text = values.join("\0");
        body.extend_from_slice(id);
        body.extend_from_slice(&syncsafe(1 + text.len())?);
        body.extend_from_slice(&[0, 0, 3]);
        body.extend_from_slice(text.as_bytes());
    }
    let mut tag = b"ID3\x04\x00\x00".to_vec();
    tag.extend_from_slice(&syncsafe(body.len())?);
    tag.extend_from_slice(&body);
    Ok(tag)
}

/// A size in four bytes of seven bits each, as ID3v2.4 writes them.
fn syncsafe(size: usize) -> Result<[u8; 4], String> {
    if size >= 1 << 28 { return Err("an ID3v2 tag holds at most 256 MiB".into()); }
    Ok([(size >> 21) as u8 & 0x7f, (size >> 14) as u8 & 0x7f, (size >> 7) as u8 & 0x7f, size as u8 & 0x7f])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A DSF of one silent block per channel that ends with `tag`.
    fn dsf_with(tag: &[u8]) -> Vec<u8> {
        let data = vec![0x69u8; 2 * 4096];
        let header = 28 + 52 + 12;
        let size = (header + data.len() + tag.len()) as u64;
        let mut file = Vec::new();
        file.extend_from_slice(b"DSD ");
        file.extend_from_slice(&28u64.to_le_bytes());
        file.extend_from_slice(&size.to_le_bytes());
        file.extend_from_slice(&((header + data.len()) as u64).to_le_bytes());
        file.extend_from_slice(b"fmt ");
        file.extend_from_slice(&52u64.to_le_bytes());
        for value in [1u32, 0, 2, 2, 2_822_400, 1] { file.extend_from_slice(&value.to_le_bytes()); }
        file.extend_from_slice(&(4096u64 * 8).to_le_bytes());
        file.extend_from_slice(&4096u32.to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes());
        file.extend_from_slice(b"data");
        file.extend_from_slice(&((12 + data.len()) as u64).to_le_bytes());
        file.extend_from_slice(&data);
        file.extend_from_slice(tag);
        file
    }

    #[test]
    fn a_made_tag_is_read_back_from_the_end_of_a_dsf() {
        let tags = Tags {
            title: Some("Kaneda".into()),
            artists: vec!["芸能山城組".into()],
            album: Some("Symphonic Suite AKIRA".into()),
            album_artist: Some("芸能山城組".into()),
            date: Some("1988".into()),
            track_number: Some(1),
            disc_number: Some(2),
            ..Tags::default()
        };
        let tag = id3v2_bytes(&tags).unwrap();
        assert_eq!(id3v2_bytes(&tags).unwrap(), tag, "the same tags give the same bytes");
        let path = std::env::temp_dir().join(format!("chilpa-tags-made-{}.dsf", std::process::id()));
        std::fs::write(&path, dsf_with(&tag)).unwrap();
        let read = crate::read(&path);
        let _ = std::fs::remove_file(&path);
        let read = read.unwrap().tags;
        assert_eq!(read.title.as_deref(), Some("Kaneda"));
        assert_eq!(read.artists, ["芸能山城組"]);
        assert_eq!(read.album.as_deref(), Some("Symphonic Suite AKIRA"));
        assert_eq!(read.album_artist.as_deref(), Some("芸能山城組"));
        assert_eq!((read.track_number, read.disc_number), (Some(1), Some(2)));
    }

    #[test]
    fn a_side_and_place_go_into_the_made_tag_and_come_back() {
        let tags = Tags { title: Some("Dopamine".into()), position: Some("A1".into()), ..Tags::default() };
        let path = std::env::temp_dir().join(format!("chilpa-tags-made-sided-{}.dsf", std::process::id()));
        std::fs::write(&path, dsf_with(&id3v2_bytes(&tags).unwrap())).unwrap();
        let read = crate::read(&path);
        let _ = std::fs::remove_file(&path);
        let read = read.unwrap().tags;
        assert_eq!((read.track_number, read.position.as_deref()), (None, Some("A1")));
    }
}
