//! What an item is in the library today, and how something of the library is
//! kept as an item.

use crate::model::{ItemRef, Kind, NewItem, Origin};
use crate::store::lasts;
use chilpa_library::Library;
use chilpa_models::{RemoteEntry, SourceId};
use rusqlite::OptionalExtension;

/// The `provider` of a source that is a plugin.
const PLUGIN: &str = "plugin";

/// Why an item cannot be played now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// Its source is turned off.
    Off,
    /// The library, or its source, no longer has it.
    Gone,
    /// It is there and nothing in it can be played.
    Empty,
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

/// The tracks an item means today, in the order its own page plays them.
///
/// It takes the item and not only its reference because a record that was
/// split is told from its other part by the title the item kept.
pub fn find(lib: &Library, item: &NewItem) -> rusqlite::Result<Found> {
    let target = &item.target;
    if target.origin == Origin::Plugin || target.kind == Kind::Smart { return Ok(Found::Ask(target.clone())); }
    if is_off(lib, target)? { return Ok(Found::Missing(Why::Off)); }
    let paths = match target.kind {
        Kind::Track => track_now(lib, item)?.map(|id| Ok(lib.playable_track_paths(&[id])?.into_values().collect())),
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

fn is_off(lib: &Library, target: &ItemRef) -> rusqlite::Result<bool> {
    Ok(match server_of(lib, target)? {
        Some(source) => lib.disabled_sources()?.contains(&source),
        None => false,
    })
}

fn first_id(lib: &Library, sql: &str, params: impl rusqlite::Params) -> rusqlite::Result<Option<i64>> {
    lib.connection().query_row(sql, params, |row| row.get(0)).optional()
}

fn track_now(lib: &Library, item: &NewItem) -> rusqlite::Result<Option<i64>> {
    let target = &item.target;
    match target.origin {
        // A file that moved keeps its row, and another can take its path. So
        // the path speaks only for an item without a row, and only for a
        // track with its name.
        Origin::Local => match target.track_id {
            Some(id) => first_id(lib, "SELECT id FROM tracks WHERE id = ?1", [id]),
            None => first_id(lib, "SELECT t.id FROM tracks t JOIN sources s ON s.id = t.source_id
                WHERE s.kind = 'local' AND t.external_id = ?1 AND t.title = ?2", [&target.reference, &item.title]),
        },
        Origin::Server => {
            let entry = RemoteEntry::new(SourceId::new(target.provider.clone(), target.instance.clone()), target.reference.clone());
            Ok(lib.track_by_entry(&entry.to_entry())?.map(|(id, _)| id))
        }
        Origin::Plugin | Origin::Chilpa => Ok(None),
    }
}

/// The library's row for that record today, to open it. `None` for a
/// plugin's, whose records are not in the library.
///
/// A record can be in two rows: what was one, split or edited in part. Both
/// are parts of what was added, and the one with the title it was added with
/// is it. Records are never looked for by title: strangers share them.
pub fn album_now(lib: &Library, item: &NewItem) -> rusqlite::Result<Option<i64>> {
    let target = &item.target;
    let db = lib.connection();
    let read = |row: &rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?));
    let mut rows: Vec<(i64, String)> = match (target.kind, target.origin) {
        // Its own row first, then the one its anchor is in.
        (Kind::Album, Origin::Local) => db.prepare_cached(
            "SELECT id, title FROM albums WHERE id = ?1 OR id = (SELECT album_id FROM tracks WHERE id = ?2) ORDER BY id IS NOT ?1")?
            .query_map((target.album_id, target.track_id), read)?.collect::<rusqlite::Result<_>>()?,
        (Kind::Album, Origin::Server) => match server_of(lib, target)? {
            Some(source) => db.prepare_cached("SELECT id, title FROM albums WHERE version_key = ?1 ORDER BY id")?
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

/// Whether a record still has tracks: some that play, or some whose drive or
/// server is away. One that is only away is still that record, and its item
/// dims instead of following the anchor into another.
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

/// What a playlist's page plays: its tracks that can be played, and those of
/// a plugin that is on, which only the plugin can answer for.
fn playlist_paths(lib: &Library, playlist: i64) -> rusqlite::Result<Vec<String>> {
    let entries = lib.playlist_entries(playlist)?;
    let ids: Vec<i64> = entries.iter().filter_map(|entry| entry.track_id).collect();
    let here = lib.playable_track_paths(&ids)?;
    let off = lib.disabled_sources()?;
    Ok(entries.into_iter().filter_map(|entry| {
        if let Some(path) = entry.track_id.and_then(|id| here.get(&id)) { return Some(path.clone()); }
        let streamed = RemoteEntry::parse(&entry.external_id).is_some_and(|remote| remote.source.provider == PLUGIN);
        (streamed && entry.source_id.is_none_or(|source| !off.contains(&source))).then_some(entry.external_id)
    }).collect())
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
    fn target(&self, kind: Kind, reference: String, rows: (Option<i64>, Option<i64>)) -> Option<ItemRef> {
        let (origin, provider, instance) = match self.kind.as_str() {
            "local" => (Origin::Local, "", ""),
            "server" => (Origin::Server, self.provider.as_str(), self.instance.as_str()),
            _ if self.provider == PLUGIN => (Origin::Plugin, PLUGIN, self.instance.as_str()),
            _ => (Origin::Plugin, PLUGIN, self.provider.as_str()),
        };
        // Only a local item is its row: the others are found by reference.
        let (track_id, album_id) = if origin == Origin::Local { rows } else { (None, None) };
        let target = ItemRef { kind, origin, provider: provider.into(), instance: instance.into(), reference, track_id, album_id };
        lasts(&target).then_some(target)
    }
}

/// The owner of a track, with the track's id and year.
fn track_owner(lib: &Library, which: &str, id: i64) -> rusqlite::Result<Option<(Owner, i64, Option<i32>)>> {
    lib.connection().query_row(
        &format!("SELECT s.id, s.provider, s.instance, s.kind, s.label, t.id, coalesce(t.release_year, a.year)
            FROM tracks t JOIN sources s ON s.id = t.source_id LEFT JOIN albums a ON a.id = t.album_id WHERE {which}"),
        [id],
        |r| Ok((Owner { id: r.get(0)?, provider: r.get(1)?, instance: r.get(2)?, kind: r.get(3)?, label: r.get(4)? }, r.get(5)?, r.get(6)?)),
    ).optional()
}

/// How a track of the library is kept. `None` if nothing finds it another day.
pub fn of_track(lib: &Library, id: i64) -> rusqlite::Result<Option<NewItem>> {
    let Some((owner, _, year)) = track_owner(lib, "t.id = ?1", id)? else { return Ok(None) };
    let Some(track) = lib.tracks_by_ids(&[id])?.pop() else { return Ok(None) };
    let reference = match RemoteEntry::parse(&track.external_id) {
        Some(remote) if owner.kind != "local" => remote.external_id,
        // The queue would not name it, so nothing could play it.
        None if owner.kind == "server" => return Ok(None),
        _ => track.external_id,
    };
    Ok(owner.target(Kind::Track, reference, (Some(id), None)).map(|target| NewItem {
        target,
        title: track.title,
        artist: track.artist,
        cover: track.artwork_path.unwrap_or_default(),
        year,
        tracks: None,
        source_name: owner.label,
    }))
}

/// How a record of the library is kept. Its anchor is its first track, in
/// the order its page plays them.
pub fn of_album(lib: &Library, id: i64) -> rusqlite::Result<Option<NewItem>> {
    const FIRST: &str = "t.album_id = ?1 AND t.present = 1
        ORDER BY coalesce(t.release_disc, t.disc_number), t.track_number, t.title_key, t.id LIMIT 1";
    let Some((owner, anchor, _)) = track_owner(lib, FIRST, id)? else { return Ok(None) };
    let Some((album, _)) = lib.albums_by_ids(&[id])?.pop() else { return Ok(None) };
    let reference = if owner.kind == "local" { String::new() } else {
        let key: String = lib.connection().query_row("SELECT version_key FROM albums WHERE id = ?1", [id], |row| row.get(0))?;
        match key.strip_prefix(&format!("{}:", owner.id)) {
            // Its title and artist, where a plugin gave its record no id:
            // nothing to ask the plugin for.
            Some(key) if owner.kind != "server" && key.contains('\u{1f}') => return Ok(None),
            Some(key) => key.to_string(),
            None => return Ok(None),
        }
    };
    Ok(owner.target(Kind::Album, reference, (Some(anchor), Some(id))).map(|target| NewItem {
        target,
        title: album.title,
        artist: album.album_artist,
        cover: album.artwork_path.unwrap_or_default(),
        year: album.year,
        tracks: Some(album.track_count as u32),
        source_name: owner.label,
    }))
}

/// How a playlist is kept: one of Chilpa's by the key that survives a new
/// name, any other by its source's id for it.
pub fn of_playlist(lib: &Library, id: i64) -> rusqlite::Result<Option<NewItem>> {
    let Some(list) = lib.playlists()?.into_iter().find(|list| list.id == id) else { return Ok(None) };
    let Some(kind) = lib.source_kind(list.source_id)? else { return Ok(None) };
    let target = if kind == "local" {
        lib.playlist_sync_key(id)?.map(|reference| ItemRef {
            kind: Kind::Playlist, origin: Origin::Chilpa, provider: String::new(), instance: String::new(), reference, track_id: None, album_id: None })
    } else {
        let owner = Owner { id: list.source_id, provider: list.provider, instance: list.instance, kind, label: String::new() };
        owner.target(Kind::Playlist, list.external_id, (None, None))
    };
    let Some(target) = target else { return Ok(None) };
    let cover = match list.artwork_path.filter(|path| !path.is_empty()) {
        Some(path) => path,
        None => lib.playlist_covers(id, 1)?.pop().unwrap_or_default(),
    };
    Ok(Some(NewItem {
        target,
        title: list.name,
        artist: String::new(),
        cover,
        year: None,
        tracks: Some(list.track_count as u32),
        source_name: list.source_label,
    }))
}

#[cfg(test)]
mod tests;
