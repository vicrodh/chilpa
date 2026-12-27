//! The mixtapes a listener keeps, in the library's own database.

use crate::{local, removed};
use crate::model::{Added, Item, ItemRef, Kind, Member, Mixtape, NewItem, Origin};
use chilpa_library::Library;
use rusqlite::types::Type;
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use std::collections::{BTreeSet, HashMap, HashSet};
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
const ITEMS: &str = "SELECT id, row_number() OVER (ORDER BY position, id) - 1, added_at, kind, origin, provider, instance, reference, members,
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
        members: local::read(row.get_ref(8)?),
    };
    let item = NewItem {
        target,
        title: row.get(9)?,
        artist: row.get(10)?,
        cover: row.get(11)?,
        year: row.get(12)?,
        tracks: row.get(13)?,
        source_name: row.get(14)?,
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

/// Whether a reference is this run's own name for what a source showed: an id
/// below zero or a `handle:`.
fn of_this_run(reference: &str) -> bool {
    reference.starts_with("handle:") || reference.parse::<i64>().is_ok_and(|id| id < 0)
}

/// Whether what an item names can still be found another day.
/// Something of this computer is found by its tracks, each with its proof.
pub(crate) fn lasts(target: &ItemRef) -> bool {
    if target.origin == Origin::Local {
        return !target.members.is_empty() && target.members.iter().all(|member| member.id > 0 && member.is_proof());
    }
    !of_this_run(&target.reference) && !target.reference.trim().is_empty()
}

/// Whether an item can have come out of a mixtape. One of this computer with
/// no tracks can: its row could not be read.
fn was_kept(target: &ItemRef) -> bool {
    let named = target.origin == Origin::Local || !target.reference.trim().is_empty();
    named && !of_this_run(&target.reference) && target.members.iter().all(|member| member.id > 0)
}

fn check(items: &[NewItem]) -> Result<(), StoreError> {
    if items.iter().all(|item| lasts(&item.target)) { Ok(()) } else { Err(StoreError::NoLastingReference) }
}

/// What makes two items the same one.
#[derive(PartialEq, Eq, Hash)]
enum Address {
    /// Something of this computer: the same tracks with the same proofs, in
    /// any order. Another file at the path of one of them is another track.
    Tracks(Kind, BTreeSet<Member>),
    Reference(Kind, Origin, String, String, String),
}

fn address_of(target: &ItemRef) -> Address {
    if target.origin == Origin::Local { return Address::Tracks(target.kind, target.members.iter().copied().collect()); }
    Address::Reference(target.kind, target.origin, target.provider.clone(), target.instance.clone(), target.reference.clone())
}

/// Those of `items` that the mixtape does not have yet, each once, and how
/// many of them it has.
fn not_there<'i>(db: &Connection, id: i64, items: &'i [NewItem]) -> rusqlite::Result<(Vec<&'i NewItem>, usize)> {
    let mut there: HashSet<Address> = items_of(db, id)?.iter().map(|item| address_of(&item.item.target)).collect();
    let mut new: Vec<&NewItem> = items.iter().filter(|item| !there.contains(&address_of(&item.target))).collect();
    let already = items.len() - new.len();
    new.retain(|item| there.insert(address_of(&item.target)));
    Ok((new, already))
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

/// One item, in whatever mixtape it is.
pub fn item(lib: &Library, id: i64) -> rusqlite::Result<Option<NewItem>> {
    let mixtape = lib.connection().query_row("SELECT mixtape_id FROM mixtape_items WHERE id = ?1", [id], |row| row.get(0)).optional()?;
    let Some(mixtape) = mixtape else { return Ok(None) };
    Ok(items(lib, mixtape)?.into_iter().find(|item| item.id == id).map(|item| item.item))
}

/// These items, in this order. Each collection they are in is read once, and
/// one that is gone is skipped.
pub fn those(lib: &Library, ids: &[i64]) -> rusqlite::Result<Vec<NewItem>> {
    let mut found = HashMap::new();
    for id in ids {
        if found.contains_key(id) { continue; }
        let mixtape: Option<i64> = lib.connection().query_row("SELECT mixtape_id FROM mixtape_items WHERE id = ?1", [id], |row| row.get(0)).optional()?;
        if let Some(mixtape) = mixtape { found.extend(items(lib, mixtape)?.into_iter().map(|item| (item.id, item.item))); }
    }
    Ok(ids.iter().filter_map(|id| found.remove(id)).collect())
}

/// The first `most` covers its items were kept with, each once.
pub fn covers(lib: &Library, id: i64, most: usize) -> rusqlite::Result<Vec<String>> {
    let mut stmt = lib.connection().prepare_cached("SELECT cover FROM mixtape_items WHERE mixtape_id = ?1 AND cover <> '' ORDER BY position, id")?;
    let mut rows = stmt.query([id])?;
    let (mut seen, mut covers) = (HashSet::new(), Vec::new());
    while covers.len() < most {
        let Some(row) = rows.next()? else { break };
        let cover: String = row.get(0)?;
        if seen.insert(cover.clone()) { covers.push(cover); }
    }
    Ok(covers)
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
        "INSERT INTO mixtape_items (id, mixtape_id, position, kind, origin, provider, instance, reference, members,
            title, artist, cover, year, tracks, source_name, added_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)")?
        .execute(params![id, mixtape, position, target.kind.name(), target.origin.name(), target.provider, target.instance, target.reference,
            local::written(&target.members), title, artist, cover, year, tracks, source_name, added_at])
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

/// How many of these it has.
pub fn already(lib: &Library, id: i64, items: &[NewItem]) -> rusqlite::Result<usize> {
    Ok(not_there(lib.connection(), id, items)?.1)
}

/// Adds them at the end, in the order given. Without `repeats`, one that was
/// there is left out and counted, and one that comes twice in `items` goes in
/// once.
pub fn add(lib: &Library, id: i64, items: &[NewItem], repeats: bool, now: i64) -> Result<Added, StoreError> {
    check(items)?;
    write(lib, id, |db| {
        let (new, already) = if repeats { (items.iter().collect(), 0) } else { not_there(db, id, items)? };
        if !new.is_empty() {
            append(db, id, &new, now)?;
            touch(db, id, now)?;
        }
        Ok(Added { added: new.len(), already })
    })
}

/// Takes these out and answers them as they were, for `restore`. One that is
/// no longer there is skipped.
pub fn remove(lib: &Library, id: i64, items: &[i64], now: i64) -> Result<Vec<Item>, StoreError> {
    let chosen: HashSet<i64> = items.iter().copied().collect();
    write(lib, id, |db| {
        let (gone, stay): (Vec<Item>, Vec<Item>) = items_of(db, id)?.into_iter().partition(|item| chosen.contains(&item.id));
        if gone.is_empty() { return Ok(gone); }
        for item in &gone {
            db.prepare_cached("DELETE FROM mixtape_items WHERE id = ?1")?.execute([item.id])?;
            removed::keep(db, item)?;
        }
        arrange(db, &stay.iter().map(|item| item.id).collect::<Vec<_>>())?;
        touch(db, id, now)?;
        Ok(gone)
    })
}

/// Puts back what `remove` took out, each where it was and as the item it
/// was. One that is there already is left alone.
pub fn restore(lib: &Library, id: i64, items: &[Item], now: i64) -> Result<(), StoreError> {
    if !items.iter().all(|item| was_kept(&item.item.target)) { return Err(StoreError::NoLastingReference); }
    let mut back: Vec<&Item> = items.iter().collect();
    back.sort_by_key(|item| item.position);
    write(lib, id, |db| {
        let mut ids = order(db, id)?;
        let mut there: HashSet<i64> = ids.iter().copied().collect();
        let before = ids.len();
        for item in back {
            if !there.insert(item.id) { continue; }
            insert(db, id, Some(item.id), item.position, &item.item, item.added_at)?;
            removed::came_back(db, item.id)?;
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
