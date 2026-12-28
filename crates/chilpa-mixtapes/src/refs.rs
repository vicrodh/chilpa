//! What an item is in the library today, and how something of the library is
//! kept as an item.

use crate::local;
use crate::model::{ItemRef, Kind, Member, NewItem, Origin};
use crate::store::lasts;
use chilpa_library::{Library, StoredPlaylist};
use chilpa_models::{inside::container_of, RemoteEntry, SourceId};
use rusqlite::{OptionalExtension, Transaction};
use std::path::Path;

/// The `provider` of a source that is a plugin.
pub(crate) const PLUGIN: &str = "plugin";

/// Why an item cannot be played now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// Its source is turned off.
    Off,
    /// The library, or its source, no longer has it.
    Gone,
    /// It is there and nothing in it can be played.
    Empty,
    /// The blacklist hides all of it, which nobody is told.
    Hidden,
    /// What its source said.
    Failed(String),
    TimedOut,
}

/// What an item is today.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// The queue entries of its tracks, in order. Never empty.
    Tracks(Vec<String>),
    /// Something the library cannot answer for: a plugin's, or a smart
    /// playlist, whose rules another crate reads.
    Ask(ItemRef),
    Missing(Why),
}

impl Found {
    /// What an answer leaves of an item.
    pub(crate) fn of(answer: Result<Vec<String>, Why>) -> Self {
        match answer {
            Ok(paths) if paths.is_empty() => Self::Missing(Why::Empty),
            Ok(paths) => Self::Tracks(paths),
            Err(why) => Self::Missing(why),
        }
    }
}

/// The tracks an item means today. A record or a track of this computer is
/// the tracks that were added, in the order they had then, and never another;
/// a server's record is read as its page plays it; a playlist's are in the
/// order it is stored, which is not the sort its page may keep.
///
/// A file of this computer is what the library last read of it. One replaced
/// on disk that no scan has read yet plays, as it does on its own page.
///
/// It takes the item and not only its reference because the title tells a
/// server's record from the part of it that was edited here.
pub fn find(lib: &Library, item: &NewItem) -> rusqlite::Result<Found> {
    if is_off(lib, &item.target)? { Ok(Found::Missing(Why::Off)) } else { find_on(lib, item) }
}

/// The same of one whose server is known to be on.
pub(crate) fn find_on(lib: &Library, item: &NewItem) -> rusqlite::Result<Found> {
    let target = &item.target;
    if target.origin == Origin::Plugin || target.kind == Kind::Smart { return Ok(Found::Ask(target.clone())); }
    if target.origin == Origin::Local { return local::find(lib, target); }
    let paths = match target.kind {
        Kind::Track => track_now(lib, target)?.map(|id| Ok(lib.playable_track_paths(&[id])?.into_values().collect())),
        Kind::Album => album_now(lib, item)?.map(|id| Ok(lib.playable_album_paths(&[id])?.remove(&id).unwrap_or_default())),
        Kind::Playlist => playlist_now(lib, target)?.map(|id| playlist_paths(lib, id)),
        Kind::Smart => None,
    };
    Ok(match paths.transpose()? {
        None => Found::Missing(Why::Gone),
        Some(paths) if paths.is_empty() => Found::Missing(Why::Empty),
        Some(paths) => Found::Tracks(paths),
    })
}

/// The source of a server's item, if the library has it.
fn server_of(lib: &Library, target: &ItemRef) -> rusqlite::Result<Option<i64>> {
    if target.origin == Origin::Server { lib.find_source(&target.provider, &target.instance) } else { Ok(None) }
}

/// Whether the server of an item is turned off.
pub(crate) fn is_off(lib: &Library, target: &ItemRef) -> rusqlite::Result<bool> {
    Ok(match server_of(lib, target)? {
        Some(source) => lib.disabled_sources()?.contains(&source),
        None => false,
    })
}

fn first_id(lib: &Library, sql: &str, params: impl rusqlite::Params) -> rusqlite::Result<Option<i64>> {
    lib.connection().query_row(sql, params, |row| row.get(0)).optional()
}

/// The library's row for an item today, if it has one.
pub(crate) fn row_now(lib: &Library, item: &NewItem) -> rusqlite::Result<Option<i64>> {
    let target = &item.target;
    match target.kind {
        Kind::Track if target.origin == Origin::Local => local::track(lib, target),
        Kind::Track => track_now(lib, target),
        Kind::Album => album_now(lib, item),
        Kind::Playlist => playlist_now(lib, target),
        Kind::Smart => first_id(lib, "SELECT id FROM smart_playlists WHERE id = ?1", [target.reference.parse::<i64>().unwrap_or_default()]),
    }
}

/// The record a track of the library is in.
pub(crate) fn record_of_track(lib: &Library, track: i64) -> rusqlite::Result<Option<i64>> {
    first_id(lib, "SELECT album_id FROM tracks WHERE id = ?1 AND album_id IS NOT NULL", [track])
}

pub(crate) fn year_of_track(lib: &Library, track: i64) -> rusqlite::Result<Option<i32>> {
    lib.connection().prepare_cached("SELECT coalesce(t.release_year, a.year) FROM tracks t LEFT JOIN albums a ON a.id = t.album_id WHERE t.id = ?1")?
        .query_row([track], |row| row.get(0))
}

pub(crate) fn smart_name(lib: &Library, id: i64) -> rusqlite::Result<Option<String>> {
    lib.connection().query_row("SELECT name FROM smart_playlists WHERE id = ?1", [id], |row| row.get(0)).optional()
}

/// The name of an item's server and its icon.
pub(crate) fn server_named(lib: &Library, target: &ItemRef) -> rusqlite::Result<Option<(String, String)>> {
    lib.connection().query_row("SELECT label, icon FROM sources WHERE provider = ?1 AND instance = ?2",
        [&target.provider, &target.instance], |row| Ok((row.get(0)?, row.get(1)?))).optional()
}

/// How a queue names a track of a server's or of a plugin's.
pub(crate) fn entry_of(target: &ItemRef) -> String {
    RemoteEntry::new(SourceId::new(target.provider.clone(), target.instance.clone()), target.reference.clone()).to_entry()
}

/// The library's row for a track of a server's, or of a plugin's that is in it.
fn track_now(lib: &Library, target: &ItemRef) -> rusqlite::Result<Option<i64>> {
    let entry = entry_of(target);
    match target.origin {
        Origin::Server => Ok(lib.track_by_entry(&entry)?.map(|(id, _)| id)),
        Origin::Plugin => first_id(lib, "SELECT t.id FROM sources s JOIN tracks t ON t.source_id = s.id AND t.external_id = ?2
            WHERE (s.provider = 'plugin' AND s.instance = ?1) OR (s.provider = ?1 AND s.instance = 'default') LIMIT 1", [&target.instance, &entry]),
        Origin::Local | Origin::Chilpa => Ok(None),
    }
}

/// The rows of a server's record. Asked once for each one a collection has.
const RECORD_OF_SERVER: &str = "SELECT id, title FROM albums WHERE version_key = ?1 ORDER BY id";

/// The library's row for that record today, to open it. `None` for a
/// plugin's, whose records are not in the library.
///
/// For a record of this computer, the row that holds most of its tracks. It
/// says nothing of what plays: that is `find`.
///
/// One of a server can be in two rows, edited in part: both are parts of what
/// was added, and the one with the title it was added with is it.
pub fn album_now(lib: &Library, item: &NewItem) -> rusqlite::Result<Option<i64>> {
    let target = &item.target;
    if (target.kind, target.origin) == (Kind::Album, Origin::Local) { return local::page(lib, target); }
    let read = |row: &rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?));
    let mut rows: Vec<(i64, String)> = match (target.kind, target.origin) {
        (Kind::Album, Origin::Server) => match server_of(lib, target)? {
            Some(source) => lib.connection().prepare_cached(RECORD_OF_SERVER)?
                .query_map([format!("{source}:{}", target.reference)], read)?.collect::<rusqlite::Result<_>>()?,
            None => Vec::new(),
        },
        _ => Vec::new(),
    };
    if rows.len() > 1 {
        let mut holding = Vec::new();
        for row in &rows {
            if holds_tracks(lib, row.0)? { holding.push(row.clone()); }
        }
        if !holding.is_empty() { rows = holding; }
    }
    Ok(rows.iter().find(|(_, title)| *title == item.title).or(rows.first()).map(|(id, _)| *id))
}

/// Whether a record still has tracks: some that play, or some whose server is
/// away. One that is only away is still that record.
fn holds_tracks(lib: &Library, album: i64) -> rusqlite::Result<bool> {
    Ok(lib.playable_album_paths(&[album])?.contains_key(&album) || !lib.unreachable_sources_of(album)?.is_empty())
}

/// The library's row for that playlist today, to open it.
pub fn playlist_now(lib: &Library, target: &ItemRef) -> rusqlite::Result<Option<i64>> {
    if target.kind != Kind::Playlist { return Ok(None); }
    match target.origin {
        Origin::Chilpa => first_id(lib, "SELECT playlist_id FROM playlist_sync_keys WHERE key = ?1", [&target.reference]),
        Origin::Server => first_id(lib, "SELECT p.id FROM playlists p JOIN sources s ON s.id = p.source_id
            WHERE s.provider = ?1 AND s.instance = ?2 AND p.external_id = ?3", [&target.provider, &target.instance, &target.reference]),
        // A plugin has a source of its own, or one with it as the provider.
        Origin::Plugin => first_id(lib, "SELECT p.id FROM playlists p JOIN sources s ON s.id = p.source_id
            WHERE p.external_id = ?2 AND ((s.provider = 'plugin' AND s.instance = ?1) OR (s.provider = ?1 AND s.instance = 'default'))
            ORDER BY s.provider <> 'plugin' LIMIT 1", [&target.instance, &target.reference]),
        Origin::Local => Ok(None),
    }
}

/// What a playlist's page plays: its tracks that can be played, those of a
/// plugin that is on, which only the plugin can answer for, and files the
/// library does not have that are on disk.
fn playlist_paths(lib: &Library, playlist: i64) -> rusqlite::Result<Vec<String>> {
    let entries = lib.playlist_entries(playlist)?;
    let ids: Vec<i64> = entries.iter().filter_map(|entry| entry.track_id).collect();
    let here = lib.playable_track_paths(&ids)?;
    let off = lib.disabled_sources()?;
    Ok(entries.into_iter().filter_map(|entry| {
        if let Some(path) = entry.track_id.and_then(|id| here.get(&id)) { return Some(path.clone()); }
        if entry.track_id.is_none() && on_disk(&entry.external_id) { return Some(entry.external_id); }
        let streamed = RemoteEntry::parse(&entry.external_id).is_some_and(|remote| remote.source.provider == PLUGIN);
        (streamed && entry.source_id.is_none_or(|source| !off.contains(&source))).then_some(entry.external_id)
    }).collect())
}

/// Whether an entry names a file that is there, or a track inside one.
fn on_disk(entry: &str) -> bool {
    !RemoteEntry::is_remote(entry) && Path::new(container_of(entry).unwrap_or(entry)).exists()
}

/// The source something of the library comes from.
struct Owner {
    id: i64,
    provider: String,
    instance: String,
    kind: String,
    label: String,
}

impl Owner {
    /// `None` when the reference would not find it another day.
    fn target(&self, kind: Kind, reference: String, members: Vec<Member>) -> Option<ItemRef> {
        let (origin, provider, instance) = match self.kind.as_str() {
            "local" => (Origin::Local, "", ""),
            "server" => (Origin::Server, self.provider.as_str(), self.instance.as_str()),
            _ if self.provider == PLUGIN => (Origin::Plugin, PLUGIN, self.instance.as_str()),
            _ => (Origin::Plugin, PLUGIN, self.provider.as_str()),
        };
        let target = ItemRef { kind, origin, provider: provider.into(), instance: instance.into(), reference, members };
        lasts(&target).then_some(target)
    }
}

/// Holds what is read while it lives to one moment of the library, whatever
/// is written meanwhile. SQLite has no transaction inside another, so inside
/// the caller's it is theirs that does.
pub(crate) fn snapshot(lib: &Library) -> rusqlite::Result<Option<Transaction<'_>>> {
    if lib.connection().is_autocommit() { lib.connection().unchecked_transaction().map(Some) } else { Ok(None) }
}

/// The owner of a track, with the track's year.
fn track_owner(lib: &Library, which: &str, id: i64) -> rusqlite::Result<Option<(Owner, Option<i32>)>> {
    lib.connection().query_row(
        &format!("SELECT s.id, s.provider, s.instance, s.kind, s.label, coalesce(t.release_year, a.year)
            FROM tracks t JOIN sources s ON s.id = t.source_id LEFT JOIN albums a ON a.id = t.album_id WHERE {which}"),
        [id],
        |r| Ok((Owner { id: r.get(0)?, provider: r.get(1)?, instance: r.get(2)?, kind: r.get(3)?, label: r.get(4)? }, r.get(5)?)),
    ).optional()
}

/// How a track of the library is kept. `None` if nothing finds it another day,
/// or if it is a file that is missing.
pub fn of_track(lib: &Library, id: i64) -> rusqlite::Result<Option<NewItem>> {
    let _snapshot = snapshot(lib)?;
    let Some((owner, year)) = track_owner(lib, "t.id = ?1", id)? else { return Ok(None) };
    let Some(track) = lib.tracks_by_ids(&[id])?.pop() else { return Ok(None) };
    let reference = match RemoteEntry::parse(&track.external_id) {
        Some(remote) if owner.kind != "local" => remote.external_id,
        // The queue would not name it, so nothing could play it.
        None if owner.kind == "server" => return Ok(None),
        _ => track.external_id,
    };
    let members = if owner.kind == "local" { local::member_of_track(lib, id)? } else { Vec::new() };
    Ok(owner.target(Kind::Track, reference, members).map(|target| NewItem {
        target,
        title: track.title,
        artist: track.artist,
        cover: track.artwork_path.unwrap_or_default(),
        year,
        tracks: None,
        source_name: owner.label,
    }))
}

/// How a record of the library is kept: one of this computer, as the tracks
/// it has now. `None` for one with nothing in it.
pub fn of_album(lib: &Library, id: i64) -> rusqlite::Result<Option<NewItem>> {
    let _snapshot = snapshot(lib)?;
    let Some((owner, _)) = track_owner(lib, "t.album_id = ?1 AND t.present = 1 LIMIT 1", id)? else { return Ok(None) };
    let Some((album, _)) = lib.albums_by_ids(&[id])?.pop() else { return Ok(None) };
    let (reference, members) = if owner.kind == "local" { (String::new(), local::members_of_record(lib, id)?) } else {
        let key: String = lib.connection().query_row("SELECT version_key FROM albums WHERE id = ?1", [id], |row| row.get(0))?;
        match key.strip_prefix(&format!("{}:", owner.id)) {
            // Its title and artist, where a plugin gave its record no id:
            // nothing to ask the plugin for.
            Some(key) if owner.kind != "server" && key.contains('\u{1f}') => return Ok(None),
            Some(key) => (key.to_string(), Vec::new()),
            None => return Ok(None),
        }
    };
    let count = if owner.kind == "local" { members.len() } else { album.track_count };
    Ok(owner.target(Kind::Album, reference, members).map(|target| NewItem {
        target,
        title: album.title,
        artist: album.album_artist,
        cover: album.artwork_path.unwrap_or_default(),
        year: album.year,
        tracks: Some(count as u32),
        source_name: owner.label,
    }))
}

/// How something of the library is kept. `None` if nothing finds it another
/// day.
pub fn of(lib: &Library, kind: Kind, id: i64) -> rusqlite::Result<Option<NewItem>> {
    match kind {
        Kind::Track => of_track(lib, id),
        Kind::Album => of_album(lib, id),
        Kind::Playlist => of_playlist(lib, id),
        Kind::Smart => of_smart(lib, id),
    }
}

/// How a smart playlist is kept: by its id. How many tracks it has is for its
/// rules to say each time.
fn of_smart(lib: &Library, id: i64) -> rusqlite::Result<Option<NewItem>> {
    Ok(smart_name(lib, id)?.map(|title| NewItem {
        target: ItemRef { kind: Kind::Smart, origin: Origin::Chilpa, provider: String::new(), instance: String::new(), reference: id.to_string(), members: Vec::new() },
        title, artist: String::new(), cover: String::new(), year: None, tracks: None, source_name: String::new(),
    }))
}

/// The cover the listener chose for a playlist, its own, or the first of its
/// records'.
pub(crate) fn playlist_cover(lib: &Library, list: &StoredPlaylist) -> rusqlite::Result<String> {
    match list.shown_artwork() {
        Some(path) => Ok(path.to_string()),
        None => Ok(lib.playlist_covers(list.id, 1)?.pop().unwrap_or_default()),
    }
}

/// How a playlist is kept: one of Chilpa's by the key that survives a new
/// name, any other by its source's id for it.
pub fn of_playlist(lib: &Library, id: i64) -> rusqlite::Result<Option<NewItem>> {
    let Some(list) = lib.playlists()?.into_iter().find(|list| list.id == id) else { return Ok(None) };
    let Some(kind) = lib.source_kind(list.source_id)? else { return Ok(None) };
    let target = if kind == "local" {
        lib.playlist_sync_key(id)?.map(|reference| ItemRef {
            kind: Kind::Playlist, origin: Origin::Chilpa, provider: String::new(), instance: String::new(), reference, members: Vec::new() })
    } else {
        let owner = Owner { id: list.source_id, provider: list.provider.clone(), instance: list.instance.clone(), kind, label: String::new() };
        owner.target(Kind::Playlist, list.external_id.clone(), Vec::new())
    };
    let Some(target) = target else { return Ok(None) };
    Ok(Some(NewItem {
        target,
        cover: playlist_cover(lib, &list)?,
        title: list.name,
        artist: String::new(),
        year: None,
        tracks: Some(list.track_count as u32),
        source_name: list.source_label,
    }))
}

#[cfg(test)]
mod changed_tests;
#[cfg(test)]
mod scanned_tests;
#[cfg(test)]
mod tests;
