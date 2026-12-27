//! What a record or a track of this computer is today: the very tracks that
//! were added, and no other.
//!
//! Nothing with a name says what was added. Strangers share a title and an
//! artist, the scan gives a file without tags the names of its folders, and
//! the assembly gives the row of a record to another one when files move. A
//! row of `tracks` is that of a path, kept for whatever file is there. So an
//! item keeps the row of each track with a proof of the file it was: its
//! length, which a retag leaves as it was, or its size when the length is
//! not known.

use crate::model::{ItemRef, Member};
use crate::refs::{Found, Why};
use chilpa_library::Library;
use rusqlite::types::ValueRef;
use std::cmp::Reverse;
use std::collections::BTreeMap;

/// How a row keeps the tracks of an item: `[[id, length, size], ...]`, or
/// empty.
pub(crate) fn written(members: &[Member]) -> String {
    if members.is_empty() { return String::new(); }
    let kept: Vec<String> = members.iter().map(|member| format!("[{},{},{}]", member.id, member.duration_ms, member.size)).collect();
    format!("[{}]", kept.join(","))
}

/// The tracks a row keeps. One that cannot be read has none, so its item is
/// gone and the rest of its mixtape is not.
pub(crate) fn read(value: ValueRef<'_>) -> Vec<Member> {
    value.as_str().ok().and_then(|text| parsed(text).ok()).unwrap_or_default()
}

fn parsed(text: &str) -> serde_json::Result<Vec<Member>> {
    if text.is_empty() { return Ok(Vec::new()); }
    let kept: Vec<(i64, i64, i64)> = serde_json::from_str(text)?;
    Ok(kept.into_iter().map(|(id, duration_ms, size)| Member { id, duration_ms, size }).collect())
}

/// How the window is given the tracks of an item, to hand them back: as the
/// text a row keeps. A size can take 64 bits, and a number there holds 53.
pub(crate) mod as_text {
    use super::{parsed, written, Member};
    use serde::{de::Error, Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(members: &[Member], to: S) -> Result<S::Ok, S::Error> { to.serialize_str(&written(members)) }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<Member>, D::Error> {
        parsed(&String::deserialize(from)?).map_err(D::Error::custom)
    }
}

/// The tracks of a record that the library has now, in the order its page
/// plays them. One that is missing is not what is being added, and would play
/// the day it came back; one on a drive that is not mounted is.
pub(crate) fn members_of_record(lib: &Library, album: i64) -> rusqlite::Result<Vec<Member>> {
    members(lib, "t.album_id = ?1", album)
}

/// A track, unless it is missing.
pub(crate) fn member_of_track(lib: &Library, track: i64) -> rusqlite::Result<Vec<Member>> {
    members(lib, "t.id = ?1", track)
}

/// Those with a proof: without one nothing could tell the file from the next
/// one at its path.
fn members(lib: &Library, which: &str, id: i64) -> rusqlite::Result<Vec<Member>> {
    let mut stmt = lib.connection().prepare_cached(&format!(
        "SELECT t.id, t.duration_ms, CASE WHEN t.duration_ms > 0 THEN 0 ELSE coalesce(f.size, 0) END
         FROM tracks t LEFT JOIN scanned_files f ON f.path = t.external_id WHERE {which} AND t.present = 1
         ORDER BY coalesce(t.release_disc, t.disc_number), t.track_number, t.title_key, t.id"))?;
    let rows = stmt.query_map([id], |row| Ok(Member { id: row.get(0)?, duration_ms: row.get(1)?, size: row.get(2)? }))?;
    rows.filter(|member| member.as_ref().map_or(true, Member::is_proof)).collect()
}

/// A kept track whose row still has the file it had.
struct Own {
    album: Option<i64>,
    path: String,
    /// It can be played now.
    plays: bool,
}

/// The kept tracks that are still themselves, in the order they were kept.
///
/// One statement, so the path and its proof are of the same moment while a
/// scan writes. `scanned_files.path` is unique, so no track comes twice.
fn own_tracks(lib: &Library, target: &ItemRef) -> rusqlite::Result<Vec<Own>> {
    if target.members.is_empty() { return Ok(Vec::new()); }
    // A size can be below zero: that of a track inside another file is mixed
    // with a stamp of what the file is read with.
    let mut stmt = lib.connection().prepare_cached(
        "SELECT t.album_id, t.external_id, t.present = 1 AND t.reachable = 1 AND s.enabled = 1
         FROM json_each(?1) m
         CROSS JOIN tracks t ON t.id = json_extract(m.value, '$[0]')
         JOIN sources s ON s.id = t.source_id
         LEFT JOIN scanned_files f ON f.path = t.external_id
         WHERE t.duration_ms = json_extract(m.value, '$[1]')
           AND (t.duration_ms > 0 OR (f.size <> 0 AND f.size = json_extract(m.value, '$[2]')))
         ORDER BY m.key")?;
    let rows = stmt.query_map([written(&target.members)], |row| Ok(Own { album: row.get(0)?, path: row.get(1)?, plays: row.get(2)? }))?;
    rows.collect()
}

pub(crate) fn find(lib: &Library, target: &ItemRef) -> rusqlite::Result<Found> {
    let own = own_tracks(lib, target)?;
    if own.is_empty() { return Ok(Found::Missing(Why::Gone)); }
    let paths: Vec<String> = own.into_iter().filter(|track| track.plays).map(|track| track.path).collect();
    Ok(if paths.is_empty() { Found::Missing(Why::Empty) } else { Found::Tracks(paths) })
}

/// The row of a track, if it is still itself.
pub(crate) fn track(lib: &Library, target: &ItemRef) -> rusqlite::Result<Option<i64>> {
    Ok(if own_tracks(lib, target)?.is_empty() { None } else { target.members.first().map(|member| member.id) })
}

/// The row whose page shows most of what can be played, then most of the
/// rest, then the first.
pub(crate) fn page(lib: &Library, target: &ItemRef) -> rusqlite::Result<Option<i64>> {
    let mut rows = BTreeMap::<i64, (usize, usize)>::new();
    for track in own_tracks(lib, target)? {
        let Some(album) = track.album else { continue };
        let (playing, all) = rows.entry(album).or_default();
        *playing += usize::from(track.plays);
        *all += 1;
    }
    Ok(rows.into_iter().min_by_key(|(row, held)| (Reverse(*held), *row)).map(|(row, _)| row))
}
