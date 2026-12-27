//! Which tracks are copies of one recording: the only place that says it.
//!
//! Two tracks are copies when they share a mark and last nearly the same. A
//! mark is a code, an ISRC or a MusicBrainz recording, or the artist and the
//! title together, folded as the lists order them. Copies of a copy are
//! copies, so every track is in exactly one recording whatever the order they
//! are read in, and one nothing is known of is a recording of its own.
//!
//! Every row of this computer and of a source that is on counts, whether or
//! not it can play, so that the answer does not change when a disk is
//! unmounted, and a track of a server is known to be the file on this
//! computer. Whoever asks leaves out what is no use to them. A track of a
//! source that is off is a copy of nothing: what that source says of it, a
//! wrong code as well, joins no two others.
//!
//! [`Library::recordings`] reads the whole library once; one track is
//! answered by [`Library::recording_of`], which gives the same.

use super::sonic::{counts, playable};
use super::Library;
use rusqlite::{params, OptionalExtension, Row};
use std::cmp::Reverse;
use std::collections::HashSet;
use std::ops::RangeInclusive;

/// How far apart two copies may be when only their names say they are one.
const SAME_NAMES_MS: i32 = 3_000;
/// And when they share a code. Codes are written wrong often enough, one for
/// a whole record or the studio's on a live take, that the length has to
/// agree as well.
const SAME_CODE_MS: i32 = 10_000;

/// A recording, by the lowest id among its tracks. It lasts as long as what
/// it was read with: a track that comes or goes may change it, so it is never
/// written down, nor compared with one read another time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RecordingId(i64);

/// A track as one of the copies of a recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Copy {
    pub track: i64,
    /// Whether it is a file on this computer that can play now.
    pub playable_here: bool,
    /// 0 when it is not known.
    pub duration_ms: i32,
    /// Bits a second of one channel, 0 when it has no fixed depth: the more,
    /// the better the copy.
    pub quality: i64,
    /// Its artist, as a number that is the same for the same folded name.
    pub artist: u64,
    /// Its artist and its title together, whatever it lasts. None without
    /// both.
    pub song: Option<u64>,
}

/// One recording.
#[derive(Clone, Debug)]
pub struct Recording {
    pub id: RecordingId,
    /// The best one first.
    pub copies: Vec<Copy>,
    marks: Vec<Marks>,
}

/// Every recording of the library.
#[derive(Debug, Default)]
pub struct Recordings {
    /// Each track and its place in `groups`, by track.
    tracks: Vec<(i64, u32)>,
    /// Each recording and where its copies begin, by its id.
    groups: Vec<(RecordingId, u32)>,
    copies: Vec<Copy>,
    /// By key and then by length, with the place of their recording.
    marks: Vec<Mark>,
}

/// What a track can be told to be a copy by. A key ends in its kind, which
/// says how far apart two that share it may be; 0 is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Marks {
    duration_ms: i32,
    keys: [u128; 3],
}

const CODE: u128 = 1;
const NAMES: u128 = 2;
/// Names of tracks whose length is not known, which are copies only of each
/// other.
const NAMES_ALONE: u128 = 3;

#[derive(Clone, Copy, Debug)]
struct Mark {
    /// The key in two halves: a `u128` would take a third more room.
    key: (u64, u64),
    duration_ms: i32,
    at: u32,
}

impl Mark {
    fn place(&self) -> ((u64, u64), i32, u32) {
        (self.key, self.duration_ms, self.at)
    }
}

fn halves(key: u128) -> (u64, u64) {
    ((key >> 64) as u64, key as u64)
}

fn apart(key: u128) -> i32 {
    if key & 3 == CODE { SAME_CODE_MS } else { SAME_NAMES_MS }
}

/// FNV-1a, which gives the same number in every run.
fn number(parts: &[&str]) -> u128 {
    let mut hash = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d_u128;
    for part in parts {
        // No byte of a text is 0xff, so it tells where one ends.
        for byte in part.bytes().chain([0xff]) {
            hash = (hash ^ u128::from(byte)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
        }
    }
    hash
}

/// The ISRC written plainly, when it is one: two letters of a country, three
/// characters of who registered it and seven digits. "PMEDIA" on every file
/// of a store is not.
pub(crate) fn isrc_of(text: &str) -> Option<String> {
    let plain: String = text.chars().filter(|c| !matches!(c, '-' | ' ')).map(|c| c.to_ascii_uppercase()).collect();
    let bytes = plain.as_bytes();
    (bytes.len() == 12 && bytes[..2].iter().all(u8::is_ascii_alphabetic) && bytes[2..5].iter().all(u8::is_ascii_alphanumeric) && bytes[5..].iter().all(u8::is_ascii_digit))
        .then_some(plain)
}

/// The MusicBrainz recording in lower case, when it is one.
fn mbid_of(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    (text.len() == 36 && (text == lower || text == text.to_ascii_uppercase())).then_some(lower)
}

/// The artist and the title of a song as one number, the same however they
/// are written. None without both.
pub fn song(artist: &str, title: &str) -> Option<u64> {
    song_of(&chilpa_collate::folded_text(artist.trim()), &chilpa_collate::folded_text(title.trim()))
}

fn song_of(artist: &str, title: &str) -> Option<u64> {
    (!artist.is_empty() && !title.is_empty()).then(|| number(&[artist, title]) as u64)
}

/// What is known of a track, as it is told from another.
struct Known {
    copy: Copy,
    marks: Marks,
    isrc: Option<String>,
    mbid: Option<String>,
    /// The folded title, empty when it says nothing.
    title: String,
}

/// What `Known::read` takes, from `tracks t`.
const COLUMNS: &str = concat!("t.id, t.title, t.title_key, COALESCE(t.artist, ''), COALESCE(t.duration_ms, 0), t.isrc, t.recording_mbid,
    COALESCE(t.bit_depth, 0) * COALESCE(t.sample_rate_hz, 0), ", playable!("t"), ", ", counts!("t"));

impl Known {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        let title = match row.get_ref(2)?.as_str_or_null()? {
            Some(key) => chilpa_collate::folded_part(key).to_owned(),
            // A write has just left it without one.
            None => chilpa_collate::folded_text(row.get_ref(1)?.as_str()?.trim()),
        };
        let artist = chilpa_collate::folded_text(row.get_ref(3)?.as_str()?.trim());
        let isrc = row.get_ref(5)?.as_str_or_null()?.and_then(isrc_of);
        let mbid = row.get_ref(6)?.as_str_or_null()?.and_then(mbid_of);
        let copy = Copy {
            track: row.get(0)?, quality: row.get(7)?, playable_here: row.get(8)?, duration_ms: length(row.get(4)?),
            artist: number(&[&artist]) as u64, song: song_of(&artist, &title),
        };
        let marks = if row.get(9)? { Marks::of(isrc.as_deref(), mbid.as_deref(), &artist, &title, row.get(4)?) } else { Marks::NONE };
        Ok(Self { copy, marks, isrc, mbid, title })
    }
}

fn length(ms: i64) -> i32 {
    ms.clamp(0, i64::from(i32::MAX)) as i32
}

impl Marks {
    /// Of a track that is told to be a copy of nothing.
    const NONE: Self = Self { duration_ms: 0, keys: [0; 3] };

    /// `artist` and `title` come folded, the codes as `isrc_of` and `mbid_of`
    /// give them.
    fn of(isrc: Option<&str>, mbid: Option<&str>, artist: &str, title: &str, duration_ms: i64) -> Self {
        let duration_ms = length(duration_ms);
        let known = duration_ms > 0;
        let key = |kind: u128, parts: &[&str]| (number(parts) & !3) | kind;
        // Two of no length are not of the same length: a code on both says
        // nothing.
        let code = |name: &str, code: Option<&str>| code.filter(|_| known).map_or(0, |code| key(CODE, &[name, code]));
        let names = if artist.is_empty() || title.is_empty() { 0 } else { key(if known { NAMES } else { NAMES_ALONE }, &[artist, title]) };
        Self { duration_ms, keys: [code("isrc", isrc), code("mbid", mbid), names] }
    }

    /// The same of what was written down of a track, in its own letters.
    pub(super) fn written(isrc: Option<&str>, mbid: Option<&str>, artist: &str, title: &str, duration_ms: i64) -> Self {
        Self::of(isrc.and_then(isrc_of).as_deref(), mbid.and_then(mbid_of).as_deref(),
            &chilpa_collate::folded_text(artist.trim()), &chilpa_collate::folded_text(title.trim()), duration_ms)
    }

    fn keys(&self) -> impl Iterator<Item = u128> + '_ {
        self.keys.iter().copied().filter(|key| *key != 0)
    }

    /// Whether they say by themselves that two tracks are copies.
    fn shares(&self, other: &Marks) -> bool {
        self.keys().any(|key| other.keys.contains(&key) && (self.duration_ms - other.duration_ms).abs() <= apart(key))
    }
}

impl Recording {
    /// Whether any of its copies is told to be one by these marks.
    pub fn is_marked(&self, marks: &Marks) -> bool {
        self.marks.iter().any(|own| own.shares(marks))
    }

    pub fn holds(&self, track: i64) -> bool {
        self.copies.iter().any(|copy| copy.track == track)
    }

    /// Its copies on this computer that can play, the best one first.
    pub fn here(&self) -> impl Iterator<Item = &Copy> {
        self.copies.iter().filter(|copy| copy.playable_here)
    }
}

impl Recordings {
    /// Always one: a track that is not there is a recording of its own.
    pub fn of(&self, track: i64) -> RecordingId {
        self.group_of(track).map_or(RecordingId(track), |at| self.groups[at].0)
    }

    /// The place in `groups` of the recording of a track.
    fn group_of(&self, track: i64) -> Option<usize> {
        // No two tracks have the same id, so it is no further than this, and
        // right there in a library that has lost none.
        let most = usize::try_from(track.checked_sub(self.tracks.first()?.0)?).ok()?;
        let at = match self.tracks.get(most) {
            Some((id, _)) if *id == track => most,
            _ => self.tracks[..self.tracks.len().min(most)].binary_search_by_key(&track, |(id, _)| *id).ok()?,
        };
        Some(self.tracks[at].1 as usize)
    }

    /// The best one first.
    pub fn copies(&self, id: RecordingId) -> &[Copy] {
        // It is called by the lowest of its tracks.
        self.group_of(id.0).filter(|at| self.groups[*at].0 == id).map_or(&[], |at| self.copies_at(at))
    }

    fn copies_at(&self, at: usize) -> &[Copy] {
        let end = self.groups.get(at + 1).map_or(self.copies.len(), |(_, start)| *start as usize);
        &self.copies[self.groups[at].1 as usize..end]
    }

    /// What is known of a track, when it is there.
    pub fn copy(&self, track: i64) -> Option<&Copy> {
        self.copies_at(self.group_of(track)?).iter().find(|copy| copy.track == track)
    }

    pub fn ids(&self) -> impl Iterator<Item = RecordingId> + '_ {
        self.groups.iter().map(|(id, _)| *id)
    }

    /// The recordings these marks tell a copy of. Several, when one that
    /// joined them has left the library.
    pub fn marked(&self, marks: &Marks) -> HashSet<RecordingId> {
        let mut found = HashSet::new();
        for key in marks.keys() {
            let (from, to) = (marks.duration_ms - apart(key), marks.duration_ms.saturating_add(apart(key)));
            let start = self.marks.partition_point(|mark| (mark.key, mark.duration_ms) < (halves(key), from));
            found.extend(self.marks[start..].iter().take_while(|mark| mark.key == halves(key) && mark.duration_ms <= to).map(|mark| self.groups[mark.at as usize].0));
        }
        found
    }

    fn told(copies: Vec<Copy>, mut marks: Vec<Mark>) -> Self {
        // The lowest place of the ones each is joined with, in the end.
        let mut parent: Vec<u32> = (0..copies.len() as u32).collect();
        fn root(parent: &mut [u32], mut at: u32) -> u32 {
            while parent[at as usize] != at {
                parent[at as usize] = parent[parent[at as usize] as usize];
                at = parent[at as usize];
            }
            at
        }
        // Each part comes in order, and the stable sort finds that out.
        marks.sort_by_key(Mark::place);
        // Of the ones that share a key, each with the next in length: any two
        // that are near enough have only ones as near between them.
        for pair in marks.windows(2) {
            if pair[0].key == pair[1].key && pair[1].duration_ms - pair[0].duration_ms <= apart(u128::from(pair[0].key.1)) {
                let (a, b) = (root(&mut parent, pair[0].at), root(&mut parent, pair[1].at));
                parent[a.max(b) as usize] = a.min(b);
            }
        }
        let mut groups: Vec<(RecordingId, u32)> = Vec::new();
        let mut tracks = Vec::with_capacity(copies.len());
        let mut place = vec![0u32; copies.len()];
        for (at, copy) in copies.iter().enumerate() {
            let first = root(&mut parent, at as u32) as usize;
            if first == at {
                place[at] = groups.len() as u32;
                groups.push((RecordingId(copy.track), 0));
            }
            place[at] = place[first];
            tracks.push((copy.track, place[at]));
        }
        for mark in &mut marks {
            mark.at = place[mark.at as usize];
        }
        // Where each recording begins, from how many copies it has: most have
        // one, so only the ones with more are sorted.
        for at in &place {
            groups[*at as usize].1 += 1;
        }
        let mut begin = 0;
        for (_, count) in &mut groups {
            begin += std::mem::replace(count, begin);
        }
        let mut next: Vec<u32> = groups.iter().map(|(_, begin)| *begin).collect();
        let mut sorted = copies.clone();
        for (copy, at) in copies.iter().zip(&place) {
            let to = &mut next[*at as usize];
            sorted[*to as usize] = *copy;
            *to += 1;
        }
        for ((_, begin), end) in groups.iter().zip(next) {
            sorted[*begin as usize..end as usize].sort_unstable_by_key(|copy| (Reverse(copy.quality), copy.track));
        }
        Self { tracks, groups, copies: sorted, marks }
    }
}

impl Library {
    /// Every recording, in one read of the tracks. The largest libraries take
    /// some tenths of a second and some MiB: for one track there is
    /// `recording_of`.
    pub fn recordings(&self) -> rusqlite::Result<Recordings> {
        let (copies, marks) = self.known_among(i64::MIN..=i64::MAX)?;
        Ok(Recordings::told(copies, marks))
    }

    /// The same for whoever has somebody waiting: a large library is read by
    /// several threads.
    pub fn recordings_at_once(&self) -> rusqlite::Result<Recordings> {
        let (mut copies, mut marks) = (Vec::new(), Vec::new());
        for (more, mut of_them) in self.in_parts("tracks", Library::known_among)? {
            let before = copies.len() as u32;
            of_them.iter_mut().for_each(|mark| mark.at += before);
            copies.extend(more);
            marks.extend(of_them);
        }
        Ok(Recordings::told(copies, marks))
    }

    /// The tracks with these ids, and their marks in order, each with its
    /// place among them.
    fn known_among(&self, ids: RangeInclusive<i64>) -> rusqlite::Result<(Vec<Copy>, Vec<Mark>)> {
        let mut stmt = self.db.prepare(&format!("SELECT {COLUMNS} FROM tracks t WHERE t.id BETWEEN ?1 AND ?2 ORDER BY t.id"))?;
        let (mut copies, mut marks) = (Vec::new(), Vec::new());
        let mut rows = stmt.query([ids.start(), ids.end()])?;
        while let Some(row) = rows.next()? {
            let known = Known::read(row)?;
            let at = copies.len() as u32;
            marks.extend(known.marks.keys().map(|key| Mark { key: halves(key), duration_ms: known.marks.duration_ms, at }));
            copies.push(known.copy);
        }
        marks.sort_unstable_by_key(Mark::place);
        Ok((copies, marks))
    }

    /// The recording of one track, the same as `recordings` says, without
    /// reading the others. `None` when there is no such track.
    pub fn recording_of(&self, track: i64) -> rusqlite::Result<Option<Recording>> {
        let first = self.db.prepare_cached(&format!("SELECT {COLUMNS} FROM tracks t WHERE t.id = ?1"))?.query_row([track], Known::read).optional()?;
        let Some(first) = first else { return Ok(None) };
        let mut found = vec![first];
        let mut there = HashSet::from([track]);
        let mut looked = 0;
        // What is found is looked from in turn, until nothing new comes.
        while looked < found.len() {
            for next in self.alike(&found[looked])? {
                if there.insert(next.copy.track) {
                    found.push(next);
                }
            }
            looked += 1;
        }
        let id = RecordingId(there.into_iter().min().unwrap_or(track));
        found.sort_unstable_by_key(|known| (Reverse(known.copy.quality), known.copy.track));
        Ok(Some(Recording { id, copies: found.iter().map(|known| known.copy).collect(), marks: found.iter().map(|known| known.marks).collect() }))
    }

    /// The tracks that share a mark with this one.
    fn alike(&self, known: &Known) -> rusqlite::Result<Vec<Known>> {
        if known.marks.keys().next().is_none() {
            return Ok(Vec::new());
        }
        // The last arm is for a title a scan has just written: its key comes
        // when the scan settles.
        let mut stmt = self.db.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM tracks t WHERE t.id IN (
                 SELECT id FROM tracks WHERE isrc IS NOT NULL AND upper(replace(replace(isrc, '-', ''), ' ', '')) = ?1
                 UNION SELECT id FROM tracks WHERE recording_mbid IS NOT NULL AND recording_mbid IN (?2, ?3)
                 UNION SELECT id FROM tracks WHERE title_key >= ?4 AND title_key < ?5
                 UNION SELECT id FROM tracks WHERE title_key IS NULL AND ?4 IS NOT NULL)
             AND abs(COALESCE(t.duration_ms, 0) - ?6) <= {SAME_CODE_MS}"))?;
        let length = known.marks.duration_ms;
        let isrc = known.isrc.as_deref().filter(|_| length > 0);
        let mbid = known.mbid.as_deref().filter(|_| length > 0);
        let named = known.copy.song.map(|_| chilpa_collate::folded_range(&known.title)).unzip();
        let mut rows = stmt.query(params![isrc, mbid, mbid.map(str::to_ascii_uppercase), named.0, named.1, length])?;
        let mut found = Vec::new();
        while let Some(row) = rows.next()? {
            let other = Known::read(row)?;
            if other.marks.shares(&known.marks) {
                found.push(other);
            }
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests;
