//! The smart playlists a listener keeps, in the library's own database.
//!
//! What is stored is the rules. A row whose rules this version cannot read
//! (a newer Chilpa wrote them) is listed with its name and the reason, and
//! never rewritten or dropped.

use crate::model::Definition;
use crate::validate::{from_json, to_json, ValidationError};
use chilpa_library::{Library, PlaylistEdit, PlaylistEntry};
use rusqlite::{params, OptionalExtension, Row, Transaction, TransactionBehavior};
use std::fmt;

/// How many a library keeps.
pub const MAX_SMART_PLAYLISTS: usize = 128;
/// The longest name and description, in characters.
pub const MAX_NAME: usize = 200;
pub const MAX_DESCRIPTION: usize = 2_000;

#[derive(Clone, Debug, PartialEq)]
pub struct SmartPlaylist {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub definition: Result<Definition, ValidationError>,
    /// Shown in the sidebar.
    pub visible: bool,
    pub play_count: i64,
    pub last_played_at: Option<i64>,
    pub updated_at: i64,
}

#[derive(Debug)]
pub enum StoreError {
    NoName,
    /// `MAX_SMART_PLAYLISTS` are kept already.
    Full,
    /// It was deleted.
    Gone,
    Invalid(ValidationError),
    Library(rusqlite::Error),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoName => write!(f, "a smart playlist needs a name"),
            Self::Full => write!(f, "there are already {MAX_SMART_PLAYLISTS} smart playlists"),
            Self::Gone => write!(f, "that smart playlist is gone"),
            Self::Invalid(error) => error.fmt(f),
            Self::Library(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for StoreError {}
impl From<ValidationError> for StoreError {
    fn from(error: ValidationError) -> Self { Self::Invalid(error) }
}
impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self { Self::Library(error) }
}

const ROW: &str = "SELECT id, name, description, definition_json, visible_sidebar, play_count, last_played_at, updated_at FROM smart_playlists";

fn read(row: &Row<'_>) -> rusqlite::Result<SmartPlaylist> {
    Ok(SmartPlaylist {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        definition: from_json(&row.get::<_, String>(3)?),
        visible: row.get(4)?,
        play_count: row.get(5)?,
        last_played_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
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

/// Every one, in the listener's order.
pub fn list(lib: &Library) -> rusqlite::Result<Vec<SmartPlaylist>> {
    let mut stmt = lib.connection().prepare(&format!("{ROW} ORDER BY custom_position, id"))?;
    let rows = stmt.query_map([], read)?;
    rows.collect()
}

pub fn get(lib: &Library, id: i64) -> rusqlite::Result<Option<SmartPlaylist>> {
    lib.connection().query_row(&format!("{ROW} WHERE id = ?1"), [id], read).optional()
}

pub fn create(lib: &Library, name: &str, description: &str, definition: &Definition, now: i64) -> Result<i64, StoreError> {
    let (name, rules) = (named(name)?, to_json(definition)?);
    // One statement, so two windows cannot both take the last place.
    let added = lib.connection().execute(
        "INSERT INTO smart_playlists (name, description, definition_json, custom_position, created_at, updated_at)
         SELECT ?1, ?2, ?3, coalesce((SELECT max(custom_position) + 1 FROM smart_playlists), 0), ?4, ?4
         WHERE (SELECT count(*) FROM smart_playlists) < ?5",
        params![name, clipped(description, MAX_DESCRIPTION), rules, now, MAX_SMART_PLAYLISTS as i64])?;
    if added == 0 { return Err(StoreError::Full); }
    Ok(lib.connection().last_insert_rowid())
}

pub fn update(lib: &Library, id: i64, name: &str, description: &str, definition: &Definition, now: i64) -> Result<(), StoreError> {
    let (name, rules) = (named(name)?, to_json(definition)?);
    found(lib.connection().execute(
        "UPDATE smart_playlists SET name = ?2, description = ?3, definition_json = ?4, updated_at = ?5 WHERE id = ?1",
        params![id, name, clipped(description, MAX_DESCRIPTION), rules, now])?)
}

/// The name alone, which also works on one whose rules cannot be read.
pub fn rename(lib: &Library, id: i64, name: &str, now: i64) -> Result<(), StoreError> {
    found(lib.connection().execute("UPDATE smart_playlists SET name = ?2, updated_at = ?3 WHERE id = ?1", params![id, named(name)?, now])?)
}

pub fn delete(lib: &Library, id: i64) -> Result<(), StoreError> {
    found(lib.connection().execute("DELETE FROM smart_playlists WHERE id = ?1", [id])?)
}

pub fn set_visible(lib: &Library, id: i64, visible: bool) -> Result<(), StoreError> {
    found(lib.connection().execute("UPDATE smart_playlists SET visible_sidebar = ?2 WHERE id = ?1", params![id, visible])?)
}

/// Moves one a place up (-1) or down (1) among all of them.
pub fn move_by(lib: &Library, id: i64, step: i64) -> Result<(), StoreError> {
    let tx = Transaction::new_unchecked(lib.connection(), TransactionBehavior::Immediate)?;
    let mut ids: Vec<i64> = {
        let mut stmt = tx.prepare("SELECT id FROM smart_playlists ORDER BY custom_position, id")?;
        let rows = stmt.query_map([], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let from = ids.iter().position(|other| *other == id).ok_or(StoreError::Gone)?;
    let to = (from as i64 + step).clamp(0, ids.len() as i64 - 1) as usize;
    let moved = ids.remove(from);
    ids.insert(to, moved);
    for (at, id) in ids.iter().enumerate() {
        tx.execute("UPDATE smart_playlists SET custom_position = ?2 WHERE id = ?1", params![id, at as i64])?;
    }
    tx.commit()?;
    Ok(())
}

pub fn record_play(lib: &Library, id: i64, now: i64) -> Result<(), StoreError> {
    found(lib.connection().execute("UPDATE smart_playlists SET play_count = play_count + 1, last_played_at = ?2 WHERE id = ?1", params![id, now])?)
}

/// A playlist of its own with these tracks as they are now; rules do not
/// touch it again.
pub fn freeze(lib: &Library, name: &str, description: &str, track_ids: &[i64]) -> Result<i64, StoreError> {
    let edit = PlaylistEdit { name: named(name)?, description: clipped(description, MAX_DESCRIPTION), ..PlaylistEdit::default() };
    let mut entries = Vec::with_capacity(track_ids.len());
    for chunk in track_ids.chunks(500) {
        let marks = vec!["?"; chunk.len()].join(",");
        let mut stmt = lib.connection().prepare(&format!("SELECT id, source_id, external_id FROM tracks WHERE id IN ({marks})"))?;
        let found: std::collections::HashMap<i64, PlaylistEntry> = stmt
            .query_map(rusqlite::params_from_iter(chunk), |row| {
                let id = row.get(0)?;
                Ok((id, PlaylistEntry { track_id: Some(id), source_id: row.get(1)?, external_id: row.get(2)? }))
            })?
            .collect::<rusqlite::Result<_>>()?;
        entries.extend(chunk.iter().filter_map(|id| found.get(id).cloned()));
    }
    // Both writes join this one: half a playlist is not a playlist.
    let tx = Transaction::new_unchecked(lib.connection(), TransactionBehavior::Immediate)?;
    let source = lib.source_id("local", "default")?;
    let id = lib.create_playlist_with(source, &edit)?;
    lib.set_playlist_entries(id, &entries)?;
    tx.commit()?;
    Ok(id)
}
