//! The mixtapes a listener keeps, in the library's own database.

use crate::model::{Added, Item, ItemRef, Kind, Mixtape, NewItem, Origin};
use chilpa_library::Library;
use rusqlite::types::Type;
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use std::collections::HashSet;
use std::fmt;

/// The longest name and description, in characters.
pub const MAX_NAME: usize = 80;
pub const MAX_DESCRIPTION: usize = 2_000;

#[derive(Debug)]
pub enum StoreError {
    NoName,
    /// An item names something only this run of Chilpa can find.
    NoLastingReference,
    /// The mixtape was deleted.
    Gone,
    /// The item was removed.
    ItemGone,
    Library(rusqlite::Error),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoName => write!(f, "a mixtape needs a name"),
            Self::NoLastingReference => write!(f, "an item has no reference that lasts"),
            Self::Gone => write!(f, "that mixtape is gone"),
            Self::ItemGone => write!(f, "that item is not in the mixtape"),
            Self::Library(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for StoreError {}
impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self { Self::Library(error) }
}

const MIXTAPE: &str = "SELECT id, name, description, cover, visible_sidebar, play_count, last_played_at, created_at, updated_at,
    (SELECT count(*) FROM mixtape_items i WHERE i.mixtape_id = mixtapes.id) FROM mixtapes";

fn read_mixtape(row: &Row<'_>) -> rusqlite::Result<Mixtape> {
    Ok(Mixtape {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        cover: row.get(3)?,
        visible_sidebar: row.get(4)?,
        play_count: row.get(5)?,
        last_played_at: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
        items: row.get::<_, i64>(9)? as usize,
    })
}

/// The items of a mixtape, in order. Their positions are counted here: a
/// source that is removed takes its items out and leaves gaps in the column.
const ITEMS: &str = "SELECT id, row_number() OVER (ORDER BY position, id) - 1, added_at, kind, origin, provider, instance, reference, track_id, album_id,
    title, artist, cover, year, tracks, source_name FROM mixtape_items WHERE mixtape_id = ?1 ORDER BY position, id";

/// A name this version does not know, from a newer Chilpa or a damaged file.
fn unknown(column: usize, name: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, Type::Text, format!("unknown name {name:?}").into())
}

fn read_item(row: &Row<'_>) -> rusqlite::Result<Item> {
    let (kind, origin): (String, String) = (row.get(3)?, row.get(4)?);
    let target = ItemRef {
        kind: Kind::from_name(&kind).ok_or_else(|| unknown(3, kind))?,
        origin: Origin::from_name(&origin).ok_or_else(|| unknown(4, origin))?,
        provider: row.get(5)?,
        instance: row.get(6)?,
        reference: row.get(7)?,
        track_id: row.get(8)?,
        album_id: row.get(9)?,
    };
    let item = NewItem {
        target,
        title: row.get(10)?,
        artist: row.get(11)?,
        cover: row.get(12)?,
        year: row.get(13)?,
        tracks: row.get(14)?,
        source_name: row.get(15)?,
    };
    Ok(Item { id: row.get(0)?, position: row.get(1)?, added_at: row.get(2)?, item })
}

fn clipped(text: &str, most: usize) -> String {
    text.trim().chars().take(most).collect()
}

fn named(name: &str) -> Result<String, StoreError> {
    let name = clipped(name, MAX_NAME);
    if name.is_empty() { Err(StoreError::NoName) } else { Ok(name) }
}

fn found(changed: usize) -> Result<(), StoreError> {
    if changed == 0 { Err(StoreError::Gone) } else { Ok(()) }
}

/// Whether what an item names can still be found another day. Ids below zero
/// and `handle:` references are this run's own names for what a source showed.
pub(crate) fn lasts(target: &ItemRef) -> bool {
    let ours = |id: Option<i64>| id.is_some_and(|id| id < 0);
    if ours(target.track_id) || ours(target.album_id) || ours(target.reference.parse().ok()) || target.reference.starts_with("handle:") {
        return false;
    }
    // Without its anchor, a record could not be found again once the library
    // groups its tracks another way.
    if is_local_record(target) { target.track_id.is_some() } else { !target.reference.trim().is_empty() }
}

fn check(items: &[NewItem]) -> Result<(), StoreError> {
    if items.iter().all(|item| lasts(&item.target)) { Ok(()) } else { Err(StoreError::NoLastingReference) }
}

/// The one item with no reference of its own.
fn is_local_record(target: &ItemRef) -> bool {
    target.origin == Origin::Local && target.kind == Kind::Album
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Address {
    Anchor(i64),
    Reference(Kind, Origin, String, String, String),
}

/// `None` for a record that lost its anchor.
fn address_of(target: &ItemRef) -> Option<Address> {
    if is_local_record(target) { return target.track_id.map(Address::Anchor); }
    Some(Address::Reference(target.kind, target.origin, target.provider.clone(), target.instance.clone(), target.reference.clone()))
}

/// The record a track is in now.
fn record_of(db: &Connection, track: i64) -> rusqlite::Result<Option<i64>> {
    Ok(db.prepare_cached("SELECT album_id FROM tracks WHERE id = ?1")?.query_row([track], |row| row.get(0)).optional()?.flatten())
}

/// The items a mixtape has, to tell which of others are there.
///
/// A local item is its row, and a record that lost its own is the one its
/// anchor is in now. A path, or an anchor in no record, only speaks for an
/// item when one of the two compared has no row: a new file can take the path
/// of a track that moved.
struct Known<'a> {
    db: &'a Connection,
    rows: HashSet<(Kind, i64)>,
    addresses: HashSet<Address>,
    /// The addresses of those without a row.
    lost: HashSet<Address>,
}

impl<'a> Known<'a> {
    fn read(db: &'a Connection, id: i64) -> rusqlite::Result<Self> {
        let mut known = Self { db, rows: HashSet::new(), addresses: HashSet::new(), lost: HashSet::new() };
        for item in items_of(db, id)? { known.learn(&item.item.target)?; }
        Ok(known)
    }

    /// The library row that says which item a local one is.
    fn row_of(&self, target: &ItemRef) -> rusqlite::Result<Option<(Kind, i64)>> {
        let row = match (target.origin, target.kind, target.album_id, target.track_id) {
            (Origin::Local, Kind::Track, _, track) => track,
            (Origin::Local, Kind::Album, None, Some(anchor)) => record_of(self.db, anchor)?,
            (Origin::Local, Kind::Album, album, _) => album,
            _ => None,
        };
        Ok(row.map(|id| (target.kind, id)))
    }

    fn learn(&mut self, target: &ItemRef) -> rusqlite::Result<()> {
        let (row, address) = (self.row_of(target)?, address_of(target));
        if row.is_none() { self.lost.extend(address.clone()); }
        self.rows.extend(row);
        self.addresses.extend(address);
        Ok(())
    }

    fn has(&self, target: &ItemRef) -> rusqlite::Result<bool> {
        let is_in = |addresses: &HashSet<Address>| address_of(target).is_some_and(|address| addresses.contains(&address));
        Ok(match self.row_of(target)? {
            Some(row) => self.rows.contains(&row) || is_in(&self.lost),
            None => is_in(&self.addresses),
        })
    }

    /// Those that are not there yet, each once.
    fn missing<'i>(&mut self, items: &'i [NewItem]) -> rusqlite::Result<Vec<&'i NewItem>> {
        let mut new = Vec::new();
        for item in items {
            if self.has(&item.target)? { continue; }
            self.learn(&item.target)?;
            new.push(item);
        }
        Ok(new)
    }
}

fn items_of(db: &Connection, id: i64) -> rusqlite::Result<Vec<Item>> {
    let mut stmt = db.prepare(ITEMS)?;
    let rows = stmt.query_map([id], read_item)?;
    rows.collect()
}

/// Every one, in the listener's order.
pub fn list(lib: &Library) -> rusqlite::Result<Vec<Mixtape>> {
    let mut stmt = lib.connection().prepare(&format!("{MIXTAPE} ORDER BY custom_position, id"))?;
    let rows = stmt.query_map([], read_mixtape)?;
    rows.collect()
}

pub fn get(lib: &Library, id: i64) -> rusqlite::Result<Option<Mixtape>> {
    lib.connection().query_row(&format!("{MIXTAPE} WHERE id = ?1"), [id], read_mixtape).optional()
}

/// Its items, in order. None when it does not exist.
pub fn items(lib: &Library, id: i64) -> rusqlite::Result<Vec<Item>> {
    items_of(lib.connection(), id)
}

/// Writes to a mixtape that exists, whole or not at all.
fn write<T>(lib: &Library, id: i64, change: impl FnOnce(&Connection) -> Result<T, StoreError>) -> Result<T, StoreError> {
    let tx = Transaction::new_unchecked(lib.connection(), TransactionBehavior::Immediate)?;
    if !tx.query_row("SELECT EXISTS (SELECT 1 FROM mixtapes WHERE id = ?1)", [id], |row| row.get(0))? { return Err(StoreError::Gone); }
    let out = change(&tx)?;
    tx.commit()?;
    Ok(out)
}

fn touch(db: &Connection, id: i64, now: i64) -> rusqlite::Result<()> {
    db.execute("UPDATE mixtapes SET updated_at = ?2 WHERE id = ?1", params![id, now]).map(drop)
}

/// Puts one in a mixtape. With an `id`, it comes back as the item it was.
fn insert(db: &Connection, mixtape: i64, id: Option<i64>, position: i64, item: &NewItem, added_at: i64) -> rusqlite::Result<()> {
    let NewItem { target, title, artist, cover, year, tracks, source_name } = item;
    db.prepare_cached(
        "INSERT INTO mixtape_items (id, mixtape_id, position, kind, origin, provider, instance, reference, track_id, album_id,
            title, artist, cover, year, tracks, source_name, added_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)")?
        .execute(params![id, mixtape, position, target.kind.name(), target.origin.name(), target.provider, target.instance, target.reference,
            target.track_id, target.album_id, title, artist, cover, year, tracks, source_name, added_at])
        .map(drop)
}

/// The ids of its items, in order.
fn order(db: &Connection, id: i64) -> rusqlite::Result<Vec<i64>> {
    let mut stmt = db.prepare("SELECT id FROM mixtape_items WHERE mixtape_id = ?1 ORDER BY position, id")?;
    let rows = stmt.query_map([id], |row| row.get(0))?;
    rows.collect()
}

/// Numbers the items from 0, in this order.
fn arrange(db: &Connection, ids: &[i64]) -> rusqlite::Result<()> {
    let mut stmt = db.prepare("UPDATE mixtape_items SET position = ?2 WHERE id = ?1 AND position <> ?2")?;
    for (at, id) in ids.iter().enumerate() { stmt.execute(params![id, at as i64])?; }
    Ok(())
}

/// Adds them last. The items already there are numbered again first: a source
/// that is removed takes its own out without coming through here.
fn append(db: &Connection, id: i64, items: &[&NewItem], now: i64) -> rusqlite::Result<()> {
    let there = order(db, id)?;
    arrange(db, &there)?;
    for (at, item) in items.iter().enumerate() { insert(db, id, None, (there.len() + at) as i64, item, now)?; }
    Ok(())
}

/// A new one, last in the listener's order. The items go in as given, one
/// chosen twice included.
pub fn create(lib: &Library, name: &str, items: &[NewItem], now: i64) -> Result<i64, StoreError> {
    let name = named(name)?;
    check(items)?;
    let tx = Transaction::new_unchecked(lib.connection(), TransactionBehavior::Immediate)?;
    tx.execute(
        "INSERT INTO mixtapes (name, custom_position, created_at, updated_at)
         VALUES (?1, coalesce((SELECT max(custom_position) + 1 FROM mixtapes), 0), ?2, ?2)", params![name, now])?;
    let id = tx.last_insert_rowid();
    append(&tx, id, &items.iter().collect::<Vec<_>>(), now)?;
    tx.commit()?;
    Ok(id)
}

pub fn edit(lib: &Library, id: i64, name: &str, description: &str, now: i64) -> Result<(), StoreError> {
    found(lib.connection().execute(
        "UPDATE mixtapes SET name = ?2, description = ?3, updated_at = ?4 WHERE id = ?1",
        params![id, named(name)?, clipped(description, MAX_DESCRIPTION), now])?)
}

/// The listener's own cover; an empty path takes it away.
pub fn set_cover(lib: &Library, id: i64, path: &str, now: i64) -> Result<(), StoreError> {
    found(lib.connection().execute("UPDATE mixtapes SET cover = ?2, updated_at = ?3 WHERE id = ?1", params![id, path, now])?)
}

pub fn set_visible(lib: &Library, id: i64, visible: bool) -> Result<(), StoreError> {
    found(lib.connection().execute("UPDATE mixtapes SET visible_sidebar = ?2 WHERE id = ?1", params![id, visible])?)
}

/// Moves one a place up (-1) or down (1) among all of them.
pub fn move_by(lib: &Library, id: i64, step: i64) -> Result<(), StoreError> {
    write(lib, id, |db| {
        let mut ids: Vec<i64> = {
            let mut stmt = db.prepare("SELECT id FROM mixtapes ORDER BY custom_position, id")?;
            let rows = stmt.query_map([], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let from = ids.iter().position(|other| *other == id).ok_or(StoreError::Gone)?;
        let to = (from as i64).saturating_add(step).clamp(0, ids.len() as i64 - 1) as usize;
        let moved = ids.remove(from);
        ids.insert(to, moved);
        for (at, id) in ids.iter().enumerate() {
            db.execute("UPDATE mixtapes SET custom_position = ?2 WHERE id = ?1", params![id, at as i64])?;
        }
        Ok(())
    })
}

/// Its items go with it.
pub fn delete(lib: &Library, id: i64) -> Result<(), StoreError> {
    found(lib.connection().execute("DELETE FROM mixtapes WHERE id = ?1", [id])?)
}

/// How many of these `add` would leave out without `repeats`.
pub fn already(lib: &Library, id: i64, items: &[NewItem]) -> rusqlite::Result<usize> {
    Ok(items.len() - Known::read(lib.connection(), id)?.missing(items)?.len())
}

/// Adds them at the end, in the order given. Without `repeats`, one that is
/// there, or that came earlier in `items`, is left out and counted.
pub fn add(lib: &Library, id: i64, items: &[NewItem], repeats: bool, now: i64) -> Result<Added, StoreError> {
    check(items)?;
    write(lib, id, |db| {
        let new: Vec<&NewItem> = if repeats { items.iter().collect() } else { Known::read(db, id)?.missing(items)? };
        if !new.is_empty() {
            append(db, id, &new, now)?;
            touch(db, id, now)?;
        }
        Ok(Added { added: new.len(), already: items.len() - new.len() })
    })
}

/// Takes these out and answers them as they were, for `restore`. One that is
/// no longer there is skipped.
pub fn remove(lib: &Library, id: i64, items: &[i64], now: i64) -> Result<Vec<Item>, StoreError> {
    let chosen: HashSet<i64> = items.iter().copied().collect();
    write(lib, id, |db| {
        let (gone, stay): (Vec<Item>, Vec<Item>) = items_of(db, id)?.into_iter().partition(|item| chosen.contains(&item.id));
        if gone.is_empty() { return Ok(gone); }
        for item in &gone { db.prepare_cached("DELETE FROM mixtape_items WHERE id = ?1")?.execute([item.id])?; }
        arrange(db, &stay.iter().map(|item| item.id).collect::<Vec<_>>())?;
        touch(db, id, now)?;
        Ok(gone)
    })
}

fn exists(db: &Connection, sql: &str, id: Option<i64>) -> rusqlite::Result<bool> {
    let Some(id) = id else { return Ok(false) };
    db.prepare_cached(sql)?.exists([id])
}

/// An item with the rows it still has.
///
/// A track's id is never given out twice, so finding it is enough. A record's
/// is, so the record under it is only the same one if the anchor is in it:
/// titles and artists are shared by strangers and by editions. When it is
/// not, which of the two is right cannot be told, and the item keeps neither.
fn with_live_rows(db: &Connection, item: &NewItem) -> rusqlite::Result<NewItem> {
    let ItemRef { kind, track_id, album_id, .. } = item.target;
    let track_id = if exists(db, "SELECT 1 FROM tracks WHERE id = ?1", track_id)? { track_id } else { None };
    let album_id = if exists(db, "SELECT 1 FROM albums WHERE id = ?1", album_id)? { album_id } else { None };
    let record = track_id.map(|track| record_of(db, track)).transpose()?.flatten();
    let (track_id, album_id) = match album_id {
        Some(_) if album_id != record => (track_id.filter(|_| kind == Kind::Track), None),
        _ => (track_id, album_id),
    };
    Ok(NewItem { target: ItemRef { track_id, album_id, ..item.target.clone() }, ..item.clone() })
}

/// Puts back what `remove` took out, each where it was and as the item it
/// was. One that is there already is left alone.
pub fn restore(lib: &Library, id: i64, items: &[Item], now: i64) -> Result<(), StoreError> {
    let mut back: Vec<&Item> = items.iter().collect();
    back.sort_by_key(|item| item.position);
    write(lib, id, |db| {
        let mut ids = order(db, id)?;
        let mut there: HashSet<i64> = ids.iter().copied().collect();
        let before = ids.len();
        for item in back {
            if !there.insert(item.id) { continue; }
            insert(db, id, Some(item.id), item.position, &with_live_rows(db, &item.item)?, item.added_at)?;
            ids.insert((item.position.max(0) as usize).min(ids.len()), item.id);
        }
        if ids.len() == before { return Ok(()); }
        arrange(db, &ids)?;
        touch(db, id, now)?;
        Ok(())
    })
}

/// Moves an item so it ends up `to` places from the start.
pub fn move_item(lib: &Library, id: i64, item: i64, to: usize, now: i64) -> Result<(), StoreError> {
    write(lib, id, |db| {
        let mut ids = order(db, id)?;
        let from = ids.iter().position(|other| *other == item).ok_or(StoreError::ItemGone)?;
        let to = to.min(ids.len() - 1);
        if from == to { return Ok(()); }
        let moved = ids.remove(from);
        ids.insert(to, moved);
        arrange(db, &ids)?;
        touch(db, id, now)?;
        Ok(())
    })
}

pub fn record_play(lib: &Library, id: i64, now: i64) -> Result<(), StoreError> {
    found(lib.connection().execute("UPDATE mixtapes SET play_count = play_count + 1, last_played_at = ?2 WHERE id = ?1", params![id, now])?)
}
