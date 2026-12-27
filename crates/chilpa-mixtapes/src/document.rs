//! The JSON the window reads: the list of collections, the page of one and
//! where an item opens.
//!
//! A page shows what the library and the sources' memory have now, and what
//! was kept with an item where they have nothing. Nobody is asked for it, so
//! an item of a source can look playable and not be.

use crate::model::{Item, ItemRef, Kind, Mixtape, NewItem, Origin};
use crate::refs::{self, Found, Why};
use crate::store::{self, StoreError};
use crate::words;
use chilpa_library::quality::Quality;
use chilpa_library::release_kind::release_kind;
use chilpa_library::{BrowseTrack, Library, StoredAlbum, StoredPlaylist};
use serde_json::{json, Value};
use std::collections::HashMap;

mod covers;
pub use covers::covers;

/// How many covers a collection without one of its own is drawn with.
const MOSAIC: usize = 4;

/// What an item looks like today.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Now {
    pub title: String,
    pub artist: String,
    /// `None` when nobody knows, and the one kept is shown.
    pub cover: Option<String>,
    pub year: Option<i32>,
    pub tracks: Option<u32>,
    pub duration_ms: i64,
    /// What its source says a record is, "ep" or "live"; or empty.
    pub release: String,
    pub quality: Quality,
    /// Its source said that it cannot be played.
    pub refused: bool,
}

/// Something a plugin showed: what it is, whatever menu it was chosen in, and
/// what the plugin calls it.
#[derive(Clone, Debug)]
pub struct Shown {
    pub kind: Kind,
    pub plugin: String,
    pub reference: String,
    pub now: Now,
}

/// What only the plugins' catalog knows. It answers from memory.
pub trait Sources {
    /// Whether the plugin is off, or not there.
    fn is_off(&self, plugin: &str) -> bool;
    /// Its name, or empty, and the address of its icon.
    fn named(&self, plugin: &str) -> (String, String);
    /// One of its items, if it was seen before.
    fn now(&self, target: &ItemRef) -> Option<Now>;
    /// The id, below zero, that a page of a record or a playlist opens by, or
    /// that of the record a track is in. 0 when there is none.
    fn card(&self, target: &ItemRef) -> i64;
    /// What has that id. `None` for what cannot be played from a reference.
    fn shown(&self, kind: Kind, id: i64) -> Option<Shown>;
}

/// Every collection in the listener's order.
pub fn list(lib: &Library) -> Value {
    let read = || -> rusqlite::Result<Vec<Value>> {
        store::list(lib)?.iter().map(|mixtape| {
            let mut out = summary(mixtape);
            out["covers"] = json!(store::covers(lib, mixtape.id, MOSAIC)?);
            out["counted"] = json!(words::counted(mixtape.items, None));
            Ok(out)
        }).collect()
    };
    match read() {
        Ok(collections) => json!({ "collections": collections, "error": "" }),
        Err(error) => no_list(&words::unlisted(&error)),
    }
}

/// A list with nothing in it, and why. Without an error, there are none.
pub fn no_list(error: &str) -> Value { json!({ "collections": [], "error": error }) }

fn summary(mixtape: &Mixtape) -> Value {
    json!({ "id": mixtape.id, "name": mixtape.name, "description": mixtape.description, "cover": mixtape.cover,
        "visible": mixtape.visible_sidebar, "count": mixtape.items, "play_count": mixtape.play_count,
        "last_played_at": mixtape.last_played_at, "created_at": mixtape.created_at, "updated_at": mixtape.updated_at })
}

/// A collection and its items as they are now.
pub fn page(lib: &Library, id: i64, sources: &dyn Sources) -> Value {
    match read(lib, id, sources) {
        Ok(Some(page)) => page,
        Ok(None) => no_page(&words::store_error(&StoreError::Gone)),
        Err(error) => no_page(&words::unread(&error)),
    }
}

/// A page with nothing in it, and why.
pub fn no_page(error: &str) -> Value { json!({ "id": 0, "items": [], "error": error }) }

fn read(lib: &Library, id: i64, sources: &dyn Sources) -> rusqlite::Result<Option<Value>> {
    let _snapshot = refs::snapshot(lib)?;
    let Some(mixtape) = store::get(lib, id)? else { return Ok(None) };
    let items = store::items(lib, id)?;
    let states = items.iter().map(|item| State::of(lib, &item.item, sources)).collect::<rusqlite::Result<Vec<_>>>()?;
    let mut shelf = Shelf::default();
    shelf.add(lib, &items, &states)?;
    let mut origins = HashMap::new();
    let mut rows = Vec::with_capacity(items.len());
    let (mut covers, mut tracks) = (Vec::new(), Some(0));
    for (item, state) in items.iter().zip(&states) {
        let target = &item.item.target;
        let now = shelf.seen(lib, target, state, sources)?;
        let key = source_key(target);
        if !origins.contains_key(&key) { origins.insert(key.clone(), origin(lib, &item.item, sources)?); }
        let row = row(item, now, &state.missing, &key, &origins[&key]);
        let cover = row["cover"].as_str().unwrap_or_default().to_string();
        if covers.len() < MOSAIC && !cover.is_empty() && !covers.contains(&cover) { covers.push(cover); }
        let held = if target.kind == Kind::Track { Some(1) } else { row["tracks"].as_u64() };
        tracks = tracks.zip(held).map(|(all, held)| all + held);
        rows.push(row);
    }
    let mut out = summary(&mixtape);
    out["counted"] = json!(words::counted(rows.len(), tracks.filter(|_| !rows.is_empty())));
    out["covers"] = json!(covers);
    out["items"] = json!(rows);
    out["error"] = json!("");
    Ok(Some(out))
}

/// What the library says of an item: why it cannot be played, and its row.
struct State {
    missing: Option<Why>,
    row: Option<i64>,
}

impl State {
    /// Whether its source is off, and its row while it is not. Nothing else
    /// that is missing is looked for, which takes longer.
    fn seen(lib: &Library, item: &NewItem, sources: &dyn Sources) -> rusqlite::Result<Self> {
        if is_off(lib, &item.target, sources)? { return Ok(Self { missing: Some(Why::Off), row: None }); }
        Ok(Self { missing: None, row: refs::row_now(lib, item)? })
    }

    fn of(lib: &Library, item: &NewItem, sources: &dyn Sources) -> rusqlite::Result<Self> {
        let mut state = Self::seen(lib, item, sources)?;
        if state.missing.is_none() {
            state.missing = match refs::find_on(lib, item)? {
                Found::Tracks(_) => None,
                Found::Missing(why) => Some(why),
                Found::Ask(target) => (target.kind == Kind::Smart && state.row.is_none()).then_some(Why::Gone),
            };
        }
        Ok(state)
    }
}

/// The rows of the library that a page shows, read in a few statements
/// however many they are.
#[derive(Default)]
struct Shelf {
    tracks: HashMap<i64, BrowseTrack>,
    albums: HashMap<i64, StoredAlbum>,
    /// How many tracks each record has, and how long they last.
    sizes: HashMap<i64, (usize, i64)>,
    playlists: HashMap<i64, StoredPlaylist>,
}

impl Shelf {
    fn add(&mut self, lib: &Library, items: &[Item], states: &[State]) -> rusqlite::Result<()> {
        let rows = |kind: Kind| -> Vec<i64> {
            items.iter().zip(states).filter(|(item, _)| item.item.target.kind == kind).filter_map(|(_, state)| state.row).collect()
        };
        for ids in rows(Kind::Track).chunks(500) { self.tracks.extend(lib.tracks_by_ids(ids)?.into_iter().map(|track| (track.id, track))); }
        let albums = rows(Kind::Album);
        for ids in albums.chunks(500) { self.albums.extend(lib.albums_by_ids(ids)?.into_iter().map(|(album, _)| (album.id, album))); }
        self.sizes.extend(lib.album_sizes_of(&albums)?);
        // All of them come together, and once.
        if self.playlists.is_empty() && !rows(Kind::Playlist).is_empty() {
            self.playlists = lib.playlists()?.into_iter().map(|list| (list.id, list)).collect();
        }
        Ok(())
    }

    /// What an item shows today: what its plugin showed of it, or its row of
    /// the library. `None` for one that is shown as it was kept.
    fn seen(&self, lib: &Library, target: &ItemRef, state: &State, sources: &dyn Sources) -> rusqlite::Result<Option<Now>> {
        // What a source had before it was turned off is what was kept.
        if state.missing == Some(Why::Off) { return Ok(None); }
        let now = if target.origin == Origin::Plugin { sources.now(target) } else { None };
        match (now, state.row) {
            (None, Some(row)) => self.now(lib, target, row),
            (now, _) => Ok(now),
        }
    }

    fn now(&self, lib: &Library, target: &ItemRef, row: i64) -> rusqlite::Result<Option<Now>> {
        Ok(match target.kind {
            Kind::Track => match self.tracks.get(&row) {
                Some(track) => Some(Now {
                    title: track.title.clone(), artist: track.artist.clone(), cover: Some(track.artwork_path.clone().unwrap_or_default()),
                    year: refs::year_of_track(lib, row)?,
                    quality: Quality::of_track(&track.external_id, track.codec.as_deref(), track.bit_depth, track.sample_rate_hz),
                    ..Now::default()
                }),
                None => None,
            },
            Kind::Album => match self.albums.get(&row) {
                Some(album) => {
                    let (_, duration_ms) = self.sizes.get(&row).copied().unwrap_or_default();
                    Some(Now {
                        title: album.title.clone(), artist: album.album_artist.clone(), cover: Some(album.artwork_path.clone().unwrap_or_default()),
                        year: album.year,
                        // One of this computer is the tracks that were added,
                        // whatever its page has gained.
                        tracks: (target.origin != Origin::Local).then_some(album.track_count as u32),
                        duration_ms, quality: lib.album_quality(row)?, ..Now::default()
                    })
                }
                None => None,
            },
            Kind::Playlist => match self.playlists.get(&row) {
                Some(list) => Some(Now { title: list.name.clone(), cover: Some(refs::playlist_cover(lib, list)?), tracks: Some(list.track_count as u32), ..Now::default() }),
                None => None,
            },
            Kind::Smart => refs::smart_name(lib, row)?.map(|title| Now { title, ..Now::default() }),
        })
    }
}

/// What tells one source from another, as the library's filters write it.
fn source_key(target: &ItemRef) -> String {
    match target.origin {
        Origin::Local => "local:default".into(),
        Origin::Chilpa => "chilpa".into(),
        Origin::Server | Origin::Plugin => format!("{}:{}", target.provider, target.instance),
    }
}

/// The name of an item's source, or the one it had when nobody says it now,
/// and its icon.
fn origin(lib: &Library, item: &NewItem, sources: &dyn Sources) -> rusqlite::Result<(String, String)> {
    let target = &item.target;
    let (name, icon) = match target.origin {
        Origin::Local => (words::local_library(), String::new()),
        Origin::Chilpa => ("Chilpa".into(), String::new()),
        Origin::Server => refs::server_named(lib, target)?.unwrap_or_default(),
        Origin::Plugin => sources.named(&target.instance),
    };
    Ok((if name.is_empty() { item.source_name.clone() } else { name }, icon))
}

/// The cover of an item that shows this. An empty one is no cover.
fn cover<'i>(item: &'i NewItem, now: &'i Now) -> &'i str { now.cover.as_ref().unwrap_or(&item.cover) }

fn row(Item { id, item, .. }: &Item, now: Option<Now>, missing: &Option<Why>, source: &str, (name, icon): &(String, String)) -> Value {
    let refused = now.as_ref().is_some_and(|now| now.refused);
    let now = now.unwrap_or_else(|| Now { title: item.title.clone(), artist: item.artist.clone(), ..Now::default() });
    let tracks = now.tracks.or(item.tracks);
    let release = if item.target.kind != Kind::Album { "" } else {
        release_kind(&now.release, &now.title, &now.artist, tracks.unwrap_or_default() as usize, now.duration_ms)
    };
    let why = missing.as_ref().or(refused.then_some(&Why::Empty)).map(|why| words::why(why, name)).unwrap_or_default();
    json!({ "id": id, "kind": item.target.kind.name(), "label": words::label(item.target.kind, release),
        "title": now.title, "artist": now.artist, "cover": cover(item, &now), "year": now.year.or(item.year), "tracks": tracks,
        "quality": { "label": now.quality.short(), "tier": now.quality.tier.rank() },
        "source": { "id": source, "name": name, "icon": icon }, "available": why.is_empty(), "why": why })
}

/// Where an item opens: a screen and the id it takes. Something of a plugin
/// opens by its card, not by the row the library may keep of it. What the
/// item would play is not read: that can wait for a disk.
pub fn open(lib: &Library, item: i64, sources: &dyn Sources) -> Value {
    let found = || -> rusqlite::Result<Value> {
        let Some(item) = store::item(lib, item)? else { return Ok(nowhere(&words::store_error(&StoreError::ItemGone))) };
        Ok(match place(lib, &item, sources)? {
            Ok((screen, id)) => json!({ "screen": screen, "id": id, "key": "", "error": "" }),
            Err(why) => nowhere(&words::why(&why, &origin(lib, &item, sources)?.0)),
        })
    };
    found().unwrap_or_else(|error| nowhere(&words::unread(&error)))
}

fn is_off(lib: &Library, target: &ItemRef, sources: &dyn Sources) -> rusqlite::Result<bool> {
    if target.origin == Origin::Plugin { Ok(sources.is_off(&target.instance)) } else { refs::is_off(lib, target) }
}

fn place(lib: &Library, item: &NewItem, sources: &dyn Sources) -> rusqlite::Result<Result<(&'static str, i64), Why>> {
    let target = &item.target;
    if is_off(lib, target, sources)? { return Ok(Err(Why::Off)); }
    if target.origin == Origin::Plugin {
        let card = sources.card(target);
        if card != 0 { return Ok(Ok(("album", card))); }
    }
    let Some(row) = refs::row_now(lib, item)? else {
        return Ok(Err(match (target.origin, target.kind) {
            (Origin::Plugin, Kind::Track) => Why::Failed(words::no_record()),
            (Origin::Plugin, _) => Why::Failed(words::not_opened_now()),
            _ => Why::Gone,
        }));
    };
    Ok(match target.kind {
        Kind::Track => refs::record_of_track(lib, row)?.map_or_else(|| Err(Why::Failed(words::no_record())), |album| Ok(("album", album))),
        Kind::Album => Ok(("album", row)),
        Kind::Playlist => Ok(("playlist", row)),
        Kind::Smart => Ok(("smartPlaylist", row)),
    })
}

/// Nothing opens, and why.
pub fn nowhere(error: &str) -> Value { json!({ "screen": "", "id": 0, "key": "", "error": error }) }

#[cfg(test)]
mod tests;
