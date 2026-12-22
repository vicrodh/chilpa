//! The pictures an MP4's `covr` atoms hold, counted from its bytes.
//!
//! At its default lofty leaves out of `covr` what it cannot read: the whole
//! atom for one picture of a data type it does not know (lofty 0.25.4
//! `mp4/ilst/read.rs:399-409`), a data atom of an unknown type set
//! (`:292-298`), and every atom after one shorter than 16 bytes
//! (`:260-270`). A save writes the `ilst` back without them
//! (`mp4/ilst/write.rs:188-231`). The count here does not go through lofty,
//! so it holds whatever else in the file lofty reads or fails to read.

use lofty::file::TaggedFileExt;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Whether a write would drop pictures: the `covr` atoms hold more of them
/// than the tag every write starts from, read as `write.rs` `one` reads it.
/// Clearing the cover asks for that, and the caller lets it through.
pub(super) fn drops_pictures(path: &Path) -> bool {
    let held = std::fs::File::open(path)
        .ok()
        .and_then(|mut file| {
            let len = file.metadata().ok()?.len();
            Some(entries(&mut file, len))
        })
        .unwrap_or(0);
    if held == 0 {
        return false;
    }
    // A file lofty cannot read fails when it is written, with its own reason.
    let Ok(file) = lofty::read_from_path(path) else { return false };
    let tag = file.tag(file.primary_tag_type()).or_else(|| file.first_tag());
    held > tag.map_or(0, |tag| tag.pictures().len() as u64)
}

/// One atom: its name, where it starts, where its content starts and where
/// it ends.
struct Atom {
    name: [u8; 4],
    start: u64,
    body: u64,
    end: u64,
}

/// The atom at `at`, inside a parent that ends at `end`. `None` when its
/// header does not fit, or its size is less than its header or runs past
/// `end`: nothing after it can be found. A size of 0 runs to `end`, and 1
/// is followed by a 64-bit size.
fn atom_at<R: Read + Seek>(reader: &mut R, at: u64, end: u64) -> Option<Atom> {
    let room = end.checked_sub(at)?;
    if room < 8 {
        return None;
    }
    reader.seek(SeekFrom::Start(at)).ok()?;
    let mut header = [0u8; 8];
    reader.read_exact(&mut header).ok()?;
    let [s0, s1, s2, s3, n0, n1, n2, n3] = header;
    let (len, header_len) = match u32::from_be_bytes([s0, s1, s2, s3]) {
        0 => (room, 8),
        1 => {
            let mut wide = [0u8; 8];
            reader.read_exact(&mut wide).ok()?;
            (u64::from_be_bytes(wide), 16)
        },
        size => (u64::from(size), 8),
    };
    (header_len <= len && len <= room).then_some(Atom { name: [n0, n1, n2, n3], start: at, body: at + header_len, end: at + len })
}

/// The first child named `name` in the content from `from` to `end`. Each
/// step moves on by a whole atom, at least 8 bytes, so the walk ends.
fn first_child<R: Read + Seek>(reader: &mut R, from: u64, end: u64, name: &[u8; 4]) -> Option<Atom> {
    let mut at = from;
    while let Some(atom) = atom_at(reader, at, end) {
        if atom.name == *name {
            return Some(atom);
        }
        at = atom.end;
    }
    None
}

/// Where a `meta`'s children start: after its version and flags, unless it
/// was written without them and a child's name comes at once (lofty
/// `mp4/read/mod.rs:192-221`).
fn meta_children<R: Read + Seek>(reader: &mut R, meta: &Atom) -> u64 {
    let mut head = [0u8; 8];
    let plain = reader.seek(SeekFrom::Start(meta.body)).is_ok()
        && reader.read_exact(&mut head).is_ok()
        && matches!(&head[4..], b"hdlr" | b"ilst" | b"mhdr" | b"ctry" | b"lang");
    if plain { meta.body } else { meta.body + 4 }
}

/// The entries of the `covr` atoms in the `ilst`s lofty reads: the first
/// `ilst` of the first `meta` of each `udta` in the first `moov` (lofty
/// `mp4/moov.rs:20-153`). 0 when the file is not an MP4, by the mark lofty
/// knows one by (`file/file_type.rs:410`).
fn entries<R: Read + Seek>(reader: &mut R, len: u64) -> u64 {
    let mut head = [0u8; 8];
    if reader.seek(SeekFrom::Start(0)).is_err() || reader.read_exact(&mut head).is_err() || &head[4..] != b"ftyp" {
        return 0;
    }
    let Some(moov) = first_child(reader, 0, len, b"moov") else { return 0 };
    let mut entries = 0;
    let mut at = moov.body;
    while let Some(udta) = atom_at(reader, at, moov.end) {
        at = udta.end;
        if udta.name != *b"udta" {
            continue;
        }
        let Some(meta) = first_child(reader, udta.body, udta.end, b"meta") else { continue };
        let from = meta_children(reader, &meta);
        let Some(ilst) = first_child(reader, from, meta.end, b"ilst") else { continue };
        let mut at = ilst.body;
        while let Some(item) = atom_at(reader, at, ilst.end) {
            at = item.end;
            if item.name == *b"covr" {
                entries += covr_entries(reader, &item);
            }
        }
    }
    entries
}

/// The data atoms of one `covr` that hold a picture, or that lofty stops
/// at. An empty one, 16 bytes, holds none, and lofty skips it (`:309-311`);
/// a shorter one counts. What cannot be read as an atom counts once and
/// ends the walk: lofty cannot read on from there either.
fn covr_entries<R: Read + Seek>(reader: &mut R, covr: &Atom) -> u64 {
    let mut entries = 0;
    let mut at = covr.body;
    while at < covr.end {
        let Some(child) = atom_at(reader, at, covr.end) else { return entries + 1 };
        if child.name == *b"data" && child.end - child.start != 16 {
            entries += 1;
        }
        at = child.end;
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::entries;
    use std::io::Cursor;

    fn atom(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = u32::try_from(body.len() + 8).unwrap().to_be_bytes().to_vec();
        out.extend_from_slice(name);
        out.extend_from_slice(body);
        out
    }

    /// A PNG data atom holding `content`.
    fn data(content: &[u8]) -> Vec<u8> {
        let mut body = vec![0, 0, 0, 14, 0, 0, 0, 0];
        body.extend_from_slice(content);
        atom(b"data", &body)
    }

    /// An MP4 whose `moov.udta.meta.ilst.covr` holds `covr`, with a `meta`
    /// written with its version and flags or without them.
    fn mp4(covr: &[u8], full_meta: bool) -> Vec<u8> {
        let mut meta = if full_meta { vec![0; 4] } else { Vec::new() };
        meta.extend(atom(b"hdlr", &[0; 25]));
        meta.extend(atom(b"ilst", &atom(b"covr", covr)));
        let mut file = atom(b"ftyp", b"M4A \0\0\0\0");
        file.extend(atom(b"mdat", &[0; 32]));
        file.extend(atom(b"moov", &atom(b"udta", &atom(b"meta", &meta))));
        file
    }

    fn count(bytes: &[u8]) -> u64 {
        entries(&mut Cursor::new(bytes), bytes.len() as u64)
    }

    #[test]
    fn data_atoms_with_content_or_too_short_count_and_empty_ones_do_not() {
        let mut covr = data(b"one");
        covr.extend(data(b""));
        covr.extend(atom(b"data", &[0, 0, 0, 14]));
        covr.extend(atom(b"free", &[0; 4]));
        covr.extend(data(b"two"));
        for full_meta in [true, false] {
            assert_eq!(count(&mp4(&covr, full_meta)), 3, "full meta: {full_meta}");
        }
        assert_eq!(count(b"fLaC\0\0\0\x22"), 0, "not an MP4");
    }

    #[test]
    fn a_size_that_cannot_be_walked_counts_once_and_ends_the_walk() {
        // Under its header, past the end of `covr`, and a 64-bit size past it.
        for size in [3u32, 200, 1] {
            let mut covr = data(b"one");
            covr.extend(size.to_be_bytes());
            covr.extend(b"data");
            covr.extend(data(b"two"));
            assert_eq!(count(&mp4(&covr, true)), 2, "size {size}");
        }
        // A size of 0 runs to the end of `covr`, as one atom.
        let mut covr = data(b"one");
        covr.extend([0, 0, 0, 0]);
        covr.extend(b"data");
        covr.extend(data(b"two"));
        assert_eq!(count(&mp4(&covr, true)), 2);
        // A `moov` that claims more than the file ends the walk with nothing.
        let mut file = mp4(&data(b"one"), true);
        let moov = file.windows(4).position(|window| window == b"moov").unwrap() - 4;
        file[moov..moov + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(count(&file), 0);
    }
}
