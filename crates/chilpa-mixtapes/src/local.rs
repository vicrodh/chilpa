//! What a record or a track of this computer is today.
//!
//! No row of the library is enough to say it. The assembly gives the row of
//! a record to another one when files move, and the scan keeps the row of a
//! track for whatever file is at its path. So an item keeps the tracks it
//! had with their lengths: retagging a file leaves its length as it was, and
//! another recording has another. A track is *proven* when its row still has
//! the length kept.

use crate::model::{ItemRef, Member, NewItem};
use crate::refs::{Found, Why};
use chilpa_library::{release_folded, Library};
use rusqlite::{params, OptionalExtension};
use std::cmp::Reverse;
use std::collections::BTreeMap;

/// How a row keeps the members of an item: `[[id, length], ...]`, or empty.
pub(crate) fn written(members: &[Member]) -> String {
    if members.is_empty() { return String::new(); }
    let pairs: Vec<String> = members.iter().map(|member| format!("[{},{}]", member.id, member.duration_ms)).collect();
    format!("[{}]", pairs.join(","))
}

pub(crate) fn read(text: &str) -> serde_json::Result<Vec<Member>> {
    if text.is_empty() { return Ok(Vec::new()); }
    let pairs: Vec<(i64, i64)> = serde_json::from_str(text)?;
    Ok(pairs.into_iter().map(|(id, duration_ms)| Member { id, duration_ms }).collect())
}

/// The tracks a record holds, those that are missing included, in the order
/// its page plays them.
pub(crate) fn members_of(lib: &Library, album: i64) -> rusqlite::Result<Vec<Member>> {
    let mut stmt = lib.connection().prepare_cached("SELECT id, duration_ms FROM tracks WHERE album_id = ?1
        ORDER BY coalesce(release_disc, disc_number), track_number, title_key, id")?;
    let rows = stmt.query_map([album], |row| Ok(Member { id: row.get(0)?, duration_ms: row.get(1)? }))?;
    rows.collect()
}

/// Whether a title and an artist are the ones the item was kept with, as the
/// assembly compares them.
fn named_as(item: &NewItem, title: &str, artist: &str) -> bool {
    release_folded(title) == release_folded(&item.title) && release_folded(artist) == release_folded(&item.artist)
}

/// A member of an item whose row is still there.
struct Own {
    album: Option<i64>,
    path: String,
    proven: bool,
    /// It can be played now.
    plays: bool,
}

/// What is left of a record that was kept.
pub(crate) struct Record {
    /// In the order they were kept.
    own: Vec<Own>,
    /// The row that is that record: one that a member is in, with the title
    /// and the album artist it was kept with. Never one found by its title
    /// alone, which strangers share.
    pub row: Option<i64>,
}

impl Record {
    pub fn read(lib: &Library, item: &NewItem) -> rusqlite::Result<Self> {
        let own = own_tracks(lib, &item.target)?;
        // How many proven members each row has.
        let mut rows = BTreeMap::<i64, usize>::new();
        for track in &own {
            if let Some(album) = track.album { *rows.entry(album).or_default() += usize::from(track.proven); }
        }
        let mut named = Vec::new();
        let mut stmt = lib.connection().prepare_cached("SELECT title, album_artist FROM albums WHERE id = ?1")?;
        for (row, proven) in rows {
            let (title, artist): (String, String) = stmt.query_row([row], |album| Ok((album.get(0)?, album.get(1)?)))?;
            if named_as(item, &title, &artist) { named.push((row, proven)); }
        }
        if named.len() > 1 {
            let playing = lib.playable_album_paths(&named.iter().map(|(row, _)| *row).collect::<Vec<_>>())?;
            named.sort_by_key(|(row, proven)| (!playing.contains_key(row), Reverse(*proven), *row));
        }
        Ok(Self { own, row: named.first().map(|(row, _)| *row) })
    }

    /// The row whose page shows it: the record's, or the one that holds most
    /// of what it was.
    pub fn page(&self) -> Option<i64> {
        let mut rows = BTreeMap::<i64, usize>::new();
        for album in self.own.iter().filter(|track| track.proven).filter_map(|track| track.album) { *rows.entry(album).or_default() += 1; }
        self.row.or_else(|| rows.into_iter().min_by_key(|(row, proven)| (Reverse(*proven), *row)).map(|(row, _)| row))
    }

    /// The record as its page plays it. Without it, or when nothing in it can
    /// be played, the tracks it was kept with, wherever they are now, and
    /// none of those beside them.
    pub fn find(self, lib: &Library) -> rusqlite::Result<Found> {
        if let Some(row) = self.row {
            if let Some(paths) = lib.playable_album_paths(&[row])?.remove(&row) { return Ok(Found::Tracks(paths)); }
        }
        let known = self.row.is_some() || self.own.iter().any(|track| track.proven);
        let paths: Vec<String> = self.own.into_iter().filter(|track| track.proven && track.plays).map(|track| track.path).collect();
        Ok(match paths.is_empty() {
            false => Found::Tracks(paths),
            true => Found::Missing(if known { Why::Empty } else { Why::Gone }),
        })
    }
}

fn own_tracks(lib: &Library, target: &ItemRef) -> rusqlite::Result<Vec<Own>> {
    // An unknown length is 0, and proves nothing.
    let mut stmt = lib.connection().prepare_cached(
        "SELECT t.album_id, t.external_id, t.duration_ms > 0 AND t.duration_ms = json_extract(m.value, '$[1]'),
                t.present = 1 AND t.reachable = 1 AND s.enabled = 1
         FROM json_each(?1) m CROSS JOIN tracks t ON t.id = json_extract(m.value, '$[0]') JOIN sources s ON s.id = t.source_id
         ORDER BY m.key")?;
    let members = if target.members.is_empty() { "[]".to_string() } else { written(&target.members) };
    let rows = stmt.query_map([members], |row| Ok(Own { album: row.get(0)?, path: row.get(1)?, proven: row.get(2)?, plays: row.get(3)? }))?;
    rows.collect()
}

/// The row of a track that was kept, if it is still that track: by its
/// length, or by its title and artist when the file was replaced by another
/// copy of it. Without a row, whatever is at its path with both names.
pub(crate) fn track_now(lib: &Library, item: &NewItem) -> rusqlite::Result<Option<i64>> {
    let target = &item.target;
    let db = lib.connection();
    let read = |row: &rusqlite::Row<'_>| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?, row.get::<_, i64>(3)?));
    let found = match target.track_id {
        Some(id) => db.prepare_cached("SELECT id, title, artist, duration_ms FROM tracks WHERE id = ?1")?.query_row([id], read).optional()?,
        None => db.prepare_cached("SELECT t.id, t.title, t.artist, 0 FROM tracks t JOIN sources s ON s.id = t.source_id
            WHERE s.kind = 'local' AND t.external_id = ?1")?.query_row(params![target.reference], read).optional()?,
    };
    Ok(found.filter(|(id, title, artist, duration_ms)| {
        *duration_ms > 0 && target.members.contains(&Member { id: *id, duration_ms: *duration_ms }) || named_as(item, title, artist)
    }).map(|(id, ..)| id))
}
