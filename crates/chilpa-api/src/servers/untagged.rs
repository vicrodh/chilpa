//! A media server's track that comes without a record.
//!
//! A server that reads no tags of a file lists it under the file's name,
//! with no artist and no record, and the library has nothing to file it
//! under. A server may read none of a DSDIFF file: it carries its tag as an
//! ID3v2 chunk after the samples, which the format does not define, and a
//! server that reads only the format's own chunks does not look there. So
//! the tag of a DSD file is read here, from the file on the server, a part
//! at a time: its chunks up to the samples, then only what comes after
//! them. What the tag does not say comes from the folders that hold the
//! file, as the scan of local files reads them (`chilpa_library::from_path`).

use std::time::{Duration, Instant};

/// The first part of a DSD file asked for: its chunks up to the samples.
const HEAD: u64 = 4096;
/// The most taken from after the samples for a tag, its cover included.
const TAIL: u64 = 16 << 20;
/// How long one part is waited for.
const PART_TIME: Duration = Duration::from_secs(10);
/// What one sync reads tags for. Past either, a track waits for the next
/// sync (`unread`).
const PER_SYNC: usize = 2_000;
const SYNC_TIME: Duration = Duration::from_secs(10 * 60);

/// One part of a file as the server gave it.
pub(crate) struct Part {
    pub(crate) status: u16,
    pub(crate) bytes: Vec<u8>,
}

/// Asks a server for the bytes `first` to `last` of a file, both included.
pub(crate) type Fetch<'a> = dyn Fn(&str, u64, u64) -> Result<Part, String> + 'a;

/// The bytes asked for, and no more: a server that ignores the range is
/// cut off one byte past them.
pub(crate) fn fetch(url: &str, first: u64, last: u64) -> Result<Part, String> {
    let headers = [("Range".to_string(), format!("bytes={first}-{last}"))];
    let wanted = usize::try_from(last - first + 1).map_err(|e| e.to_string())?;
    let call = chilpa_core::Call { method: "GET", url, headers: &headers, body: None, timeout: PART_TIME, max_bytes: wanted };
    let reply = chilpa_core::call_server(&call).map_err(|e| e.to_string())?;
    Ok(Part { status: reply.status, bytes: reply.body })
}

/// What the file on the server said.
pub(crate) enum Read {
    Tag(chilpa_tags::LooseTag),
    /// It has no tag, or none this reads.
    Nothing,
    /// It could not be read now: the next sync asks again.
    Missed,
}

/// The bytes `first` to `last` of the file, exactly. A part past the file's
/// end says it has nothing there.
fn part(fetch: &Fetch, url: &str, first: u64, last: u64) -> Result<Vec<u8>, Read> {
    match fetch(url, first, last) {
        Ok(Part { status: 206, bytes }) if bytes.len() as u64 == last - first + 1 => Ok(bytes),
        Ok(Part { status: 416, .. }) => Err(Read::Nothing),
        Ok(Part { status, bytes }) => {
            eprintln!("chilpa-servers: a tag read of {first}-{last} got {status} with {} bytes", bytes.len());
            Err(Read::Missed)
        }
        Err(why) => {
            eprintln!("chilpa-servers: a tag read of {first}-{last} failed: {why}");
            Err(Read::Missed)
        }
    }
}

/// The ID3v2 tag of a DSF or a DSDIFF file on a server, at `url`.
pub(crate) fn tag_of(fetch: &Fetch, url: &str) -> Read {
    let head = match part(fetch, url, 0, HEAD - 1) {
        Ok(head) => head,
        Err(read) => return read,
    };
    let tag = match &head[..4] {
        b"DSD " => dsf_tag(fetch, url, &head),
        b"FRM8" if &head[12..16] == b"DSD " => dff_tag(fetch, url, &head),
        _ => Err(Read::Nothing),
    };
    match tag {
        Ok(bytes) => chilpa_tags::read_id3(bytes).map_or(Read::Nothing, Read::Tag),
        Err(read) => read,
    }
}

fn u64_le(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().expect("eight bytes"))
}

fn u64_be(bytes: &[u8], at: usize) -> u64 {
    u64::from_be_bytes(bytes[at..at + 8].try_into().expect("eight bytes"))
}

/// A DSF file says its length and where its tag starts in its first chunk;
/// the tag runs to the end.
fn dsf_tag(fetch: &Fetch, url: &str, head: &[u8]) -> Result<Vec<u8>, Read> {
    let (length, starts) = (u64_le(head, 12), u64_le(head, 20));
    // A pointer of zero is the format's way of saying there is no tag.
    if starts == 0 || starts >= length || length - starts > TAIL {
        return Err(Read::Nothing);
    }
    part(fetch, url, starts, length - 1)
}

/// The chunk at `at` in `bytes`: its id and the length of what it holds.
fn chunk(bytes: &[u8], at: usize) -> Option<([u8; 4], u64)> {
    let header = bytes.get(at..at.checked_add(12)?)?;
    Some((header[..4].try_into().expect("four bytes"), u64_be(header, 4)))
}

/// What a chunk takes, its header and its padding to an even length
/// included.
fn taken(len: u64) -> Option<u64> {
    len.checked_add(12 + (len & 1))
}

/// A DSDIFF file holds its chunks in `FRM8`, the samples among them; its
/// tag is the `ID3 ` chunk, before the samples or after them.
fn dff_tag(fetch: &Fetch, url: &str, head: &[u8]) -> Result<Vec<u8>, Read> {
    let length = 12u64.saturating_add(u64_be(head, 4));
    let mut at = 16usize;
    let after = loop {
        let Some((id, len)) = chunk(head, at) else { return Err(Read::Nothing) };
        let next = taken(len).and_then(|t| (at as u64).checked_add(t)).ok_or(Read::Nothing)?;
        match &id {
            b"ID3 " => return head.get(at + 12..).and_then(|rest| rest.get(..len as usize)).map(<[u8]>::to_vec).ok_or(Read::Nothing),
            b"DSD " | b"DST " => break next,
            _ => at = usize::try_from(next).map_err(|_| Read::Nothing)?,
        }
    };
    if after >= length || length - after > TAIL {
        return Err(Read::Nothing);
    }
    let tail = part(fetch, url, after, length - 1)?;
    let mut at = 0usize;
    while let Some((id, len)) = chunk(&tail, at) {
        if &id == b"ID3 " {
            return tail.get(at + 12..).and_then(|rest| rest.get(..len as usize)).map(<[u8]>::to_vec).ok_or(Read::Nothing);
        }
        at = taken(len).and_then(|t| usize::try_from(t).ok()).and_then(|t| at.checked_add(t)).ok_or(Read::Nothing)?;
    }
    Err(Read::Nothing)
}

/// What one sync spends on tags.
pub(crate) struct Budget {
    reads: usize,
    began: Option<Instant>,
}

impl Budget {
    pub(crate) fn new() -> Self {
        Self { reads: 0, began: None }
    }

    /// Whether one more file may be read in this sync.
    fn take(&mut self) -> bool {
        let began = *self.began.get_or_insert_with(Instant::now);
        if self.reads >= PER_SYNC || began.elapsed() >= SYNC_TIME {
            return false;
        }
        self.reads += 1;
        true
    }
}

/// Whether a track's original is a DSD file, which a server may list
/// without reading its tag.
fn is_dsd(codec: Option<&str>) -> bool {
    matches!(codec, Some("dsf" | "dff" | "dsd"))
}

/// Completes a media server's track that names no record: from its file's
/// tag when it is a DSD file, then from the folders that hold it. The cover
/// the tag carries, for the record. A tag that could not be read now marks
/// the revision, so the next sync reads it again.
pub(crate) fn complete(
    t: &mut chilpa_servers::Track,
    url: &str,
    fetch: &Fetch,
    budget: &mut Budget,
) -> Option<(Vec<u8>, &'static str)> {
    if !t.album.is_empty() {
        return None;
    }
    let mut cover = None;
    if is_dsd(t.codec.as_deref()) {
        let read = if budget.take() { tag_of(fetch, url) } else { Read::Missed };
        match read {
            Read::Tag(tag) => {
                from_tag(t, &tag.tags);
                cover = tag.cover;
            }
            Read::Nothing => {}
            Read::Missed => t.revision = unread(t.revision.take()),
        }
    }
    if t.album.is_empty() && !t.folder.is_empty() {
        from_folders(t);
    }
    cover
}

/// Keeps a cover a file's tag carried in `dir`, the server's covers, once
/// for every track of a record that carries the same: where it is.
pub(crate) fn keep_cover(dir: &std::path::Path, cover: &(Vec<u8>, &'static str)) -> Option<String> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    cover.0.hash(&mut hasher);
    let path = dir.join(format!("tag-{:016x}.{}", hasher.finish(), cover.1));
    if !path.exists() {
        std::fs::create_dir_all(dir).ok()?;
        std::fs::write(&path, &cover.0).ok()?;
    }
    Some(path.display().to_string())
}

/// A revision that does not match the one the track has on the server, so
/// the next sync takes the track again: its stamp marked, its `res` kept
/// where the stream reads it (`chilpa_servers::dlna::stream`).
fn unread(revision: Option<String>) -> Option<String> {
    revision.map(|r| match r.split_once(' ') {
        Some((stamp, kept)) => format!("{stamp}-unread {kept}"),
        None => r,
    })
}

/// What the file's tag says, over what the server did not say.
fn from_tag(t: &mut chilpa_servers::Track, tags: &chilpa_tags::Tags) {
    let said = |value: &Option<String>| value.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    if let Some(album) = said(&tags.album) {
        // Grouped as the server's own records are: the folder, then the title.
        if t.album_id.ends_with('\u{1f}') {
            t.album_id.push_str(&album);
        }
        t.album = album;
    }
    if let Some(title) = said(&tags.title) {
        t.title = title;
    }
    if !tags.artists.is_empty() {
        t.artist = tags.artist_line();
        t.artists = if tags.artists.len() > 1 { tags.artists.clone() } else { Vec::new() };
    }
    if let Some(artist) = said(&tags.album_artist) {
        t.album_artist = artist;
    }
    t.number = tags.track_number.or(t.number);
    t.disc = tags.disc_number.or(t.disc);
    t.discs = tags.disc_total.or(t.discs);
    t.year = tags.year().or(t.year);
    if t.genres.is_empty() {
        t.genres = tags.genres.clone();
    }
    t.isrc = t.isrc.take().or_else(|| tags.isrc.clone());
    t.recording_mbid = t.recording_mbid.take().or_else(|| tags.musicbrainz_recording_id.clone());
    // The server's loudness is ReplayGain's: dB to -18 LUFS.
    let to_reference = |gain: chilpa_tags::Gain| chilpa_tags::REPLAYGAIN_REFERENCE - gain.lufs();
    if t.gain.track.is_none() {
        if let Some(gain) = tags.track_gain() {
            (t.gain.track, t.gain.track_peak) = (Some(to_reference(gain)), gain.peak);
        }
    }
    if t.gain.album.is_none() {
        if let Some(gain) = tags.album_gain() {
            (t.gain.album, t.gain.album_peak) = (Some(to_reference(gain)), gain.peak);
        }
    }
}

/// What the folders say, as the scan reads a file's place. A server that
/// read no tags at all named the track by its file, and its number and
/// title come from that name.
fn from_folders(t: &mut chilpa_servers::Track) {
    let read = chilpa_library::from_path::from_folders(&t.folder, &t.title);
    let Some(album) = read.album else { return };
    t.album = album;
    if t.album_artist.is_empty() {
        t.album_artist = read.album_artist.unwrap_or_default();
    }
    t.year = t.year.or(read.year);
    t.disc = t.disc.or(read.disc);
    if t.artist.is_empty() && t.number.is_none() {
        t.number = read.track;
        if let Some(title) = read.title {
            t.title = title;
        }
        if let Some(artist) = read.artist {
            t.artist = artist;
        }
    }
}

#[cfg(test)]
mod tests;
