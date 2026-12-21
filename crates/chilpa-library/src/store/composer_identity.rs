//! Who a composer credit names. One rule, followed by every path that files
//! a composer: a read of a file and its sidecar, the editor, a server's
//! overlay.
//!
//! - A file is classical when it names a work or a role (conductor,
//!   orchestra, ensemble, choir, soloist). Nothing else makes it so: not a
//!   lyricist, performers, sort names, composer ids or an album composer.
//! - A credit with an id is the person the id names. It registers its
//!   spelling as written, never what the classical table makes of it, and
//!   gives its id only to a row with no id called by that spelling, or to a
//!   new row. A row with another id is never taken.
//! - A credit with no id names, in a classical file, the composer the table
//!   makes of it ("J.S. Bach" is Johann Sebastian Bach, "G. Mahler" Gustav
//!   Mahler), and in any other file the name as written.
//! - The rows one credit reaches are one person, and the ones with no id
//!   join it. Which file was read first does not change who is who.
//! - A row is called by the best name its credits gave it: the table's own
//!   spelling, then one with no comma, then the longest. Two people with one
//!   spelling and two ids: the smaller id keeps the spelling, the other one
//!   shows the first eight characters of its id after it.

use crate::classical::{canonical_composer_key, composer};
use crate::store::query::fold;
use chilpa_tags::Tags;
use rusqlite::{params, Connection, OptionalExtension};
use std::cmp::Ordering;

/// Whether a credit is read the classical way: the file names a work or a
/// role.
pub(crate) fn names_classically(work: Option<&str>, has_roles: bool) -> bool {
    work.is_some_and(|work| !work.trim().is_empty()) || has_roles
}

/// [`names_classically`] for a file as read, sidecar laid over it.
pub(crate) fn file_is_classical(tags: &Tags) -> bool {
    names_classically(tags.work.as_deref(), !tags.roles.is_empty())
}

/// [`names_classically`] for what the library keeps of a track: its work and
/// the roles its last read wrote. A performer is no role.
pub(crate) fn track_is_classical(conn: &Connection, track_id: i64) -> rusqlite::Result<bool> {
    let kept: Option<(Option<String>, bool)> = conn
        .prepare_cached(
            "SELECT work, EXISTS (SELECT 1 FROM track_credits WHERE track_id = ?1 AND role <> 'performer')
               FROM tracks WHERE id = ?1",
        )?
        .query_row(params![track_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    Ok(kept.is_some_and(|(work, roles)| names_classically(work.as_deref(), roles)))
}

struct Row {
    id: i64,
    name: String,
    mbid: Option<String>,
}

fn row(conn: &Connection, id: i64) -> rusqlite::Result<Row> {
    conn.prepare_cached("SELECT name, mbid FROM composers WHERE id = ?1")?
        .query_row(params![id], |r| Ok(Row { id, name: r.get(0)?, mbid: r.get(1)? }))
}

fn by_alias(conn: &Connection, alias: &str) -> rusqlite::Result<Option<i64>> {
    conn.prepare_cached("SELECT composer_id FROM composer_aliases WHERE alias_folded = ?1")?
        .query_row(params![alias], |r| r.get(0))
        .optional()
}

/// The row called `name`, case aside (the column is `COLLATE NOCASE`).
fn by_name(conn: &Connection, name: &str) -> rusqlite::Result<Option<i64>> {
    conn.prepare_cached("SELECT id FROM composers WHERE name = ?1")?.query_row(params![name], |r| r.get(0)).optional()
}

fn by_mbid(conn: &Connection, mbid: &str) -> rusqlite::Result<Option<i64>> {
    conn.prepare_cached("SELECT id FROM composers WHERE mbid = ?1")?.query_row(params![mbid], |r| r.get(0)).optional()
}

/// Inserts or resolves a composer by the rule of this module. Fills
/// `sort_name` only when empty.
pub(crate) fn store_composer(
    conn: &Connection,
    raw_name: &str,
    mbid: Option<&str>,
    sort_name: Option<&str>,
    classical: bool,
) -> rusqlite::Result<Option<i64>> {
    let spelled = raw_name.trim();
    if spelled.is_empty() {
        return Ok(None);
    }
    let mbid = mbid.map(str::trim).filter(|s| !s.is_empty());
    let sort_name = sort_name.map(str::trim).filter(|s| !s.is_empty());
    // What the credit is found by and registers, and the name it offers.
    let (keys, name) = match mbid {
        None if classical => {
            let name = composer(spelled).map_or_else(|| spelled.to_string(), |known| known.name.to_string());
            (vec![canonical_composer_key(spelled), fold(&name)], name)
        }
        _ => (vec![fold(spelled)], spelled.to_string()),
    };
    let mut reached: Vec<Row> = Vec::new();
    let mut ids: Vec<i64> = Vec::new();
    for key in keys.iter().filter(|key| !key.is_empty()) {
        ids.extend(by_alias(conn, key)?);
    }
    ids.extend(by_name(conn, &name)?);
    for id in ids {
        if !reached.iter().any(|row| row.id == id) {
            reached.push(row(conn, id)?);
        }
    }

    let id = match mbid {
        Some(mbid) => named_by_id(conn, mbid, &name, &reached)?,
        None => named_without_id(conn, &name, &reached)?,
    };
    let mut register = conn.prepare_cached("INSERT OR IGNORE INTO composer_aliases (alias_folded, composer_id) VALUES (?1, ?2)")?;
    for key in keys.iter().filter(|key| !key.is_empty()) {
        register.execute(params![key, id])?;
    }
    if let Some(sort) = sort_name {
        conn.prepare_cached("UPDATE composers SET sort_name = coalesce(nullif(sort_name, ''), ?2) WHERE id = ?1")?
            .execute(params![id, sort])?;
    }
    offer_name(conn, id, &name)?;
    Ok(Some(id))
}

/// A credit with an id: the row with the id, else the first row with no id
/// called by its spelling, case and accents aside, which takes the id, else
/// a new row. The other rows with no id called that join it.
fn named_by_id(conn: &Connection, mbid: &str, name: &str, reached: &[Row]) -> rusqlite::Result<i64> {
    // By its name: a spelling the classical table gave a row ("J.S. Bach"
    // filed under Johann Sebastian Bach) does not hand it an id.
    let spelled = fold(name);
    let unclaimed: Vec<&Row> = reached.iter().filter(|row| row.mbid.is_none() && fold(&row.name) == spelled).collect();
    let target = match by_mbid(conn, mbid)? {
        Some(id) => id,
        None => match unclaimed.first() {
            Some(row) => {
                conn.prepare_cached("UPDATE composers SET mbid = ?2 WHERE id = ?1")?.execute(params![row.id, mbid])?;
                row.id
            }
            None => insert(conn, name, Some(mbid))?,
        },
    };
    for row in unclaimed {
        if row.id != target {
            merge(conn, row.id, target)?;
        }
    }
    Ok(target)
}

/// A credit with no id: the row its name reaches, else a new one. When the
/// rows it reaches carry one id between them, they are that person and the
/// ones with no id join the one with it; two ids are two people, and nothing
/// is joined.
fn named_without_id(conn: &Connection, name: &str, reached: &[Row]) -> rusqlite::Result<i64> {
    let Some(first) = reached.first() else { return insert(conn, name, None) };
    let with_id: Vec<&Row> = reached.iter().filter(|row| row.mbid.is_some()).collect();
    if with_id.len() > 1 {
        return Ok(first.id);
    }
    let target = with_id.first().map_or(first.id, |row| row.id);
    for row in reached.iter().filter(|row| row.mbid.is_none() && row.id != target) {
        merge(conn, row.id, target)?;
    }
    Ok(target)
}

/// "Name (1a2b3c4d)": a person whose spelling a smaller id holds.
fn placeholder(name: &str, mbid: &str) -> String {
    format!("{name} ({})", mbid.chars().take(8).collect::<String>())
}

/// The spelling a placeholder stands for, when `name` is the placeholder of
/// `mbid`.
fn placeholder_base<'a>(name: &'a str, mbid: &str) -> Option<&'a str> {
    let suffix = format!(" ({})", mbid.chars().take(8).collect::<String>());
    name.strip_suffix(suffix.as_str()).filter(|base| !base.is_empty())
}

fn insert(conn: &Connection, name: &str, mbid: Option<&str>) -> rusqlite::Result<i64> {
    let mut called = name.to_string();
    if let (Some(holder), Some(mine)) = (by_name(conn, name)?, mbid) {
        // Only a row with another id can hold the spelling here: a row with
        // none would have been reached and taken.
        let holder = row(conn, holder)?;
        match holder.mbid.as_deref() {
            Some(theirs) if mine < theirs => rename(conn, holder.id, &placeholder(&holder.name, theirs))?,
            _ => called = placeholder(name, mine),
        }
    }
    conn.prepare_cached("INSERT INTO composers (name, mbid) VALUES (?1, ?2)")?.execute(params![called, mbid])?;
    Ok(conn.last_insert_rowid())
}

fn rename(conn: &Connection, id: i64, name: &str) -> rusqlite::Result<()> {
    conn.prepare_cached("UPDATE composers SET name = ?2 WHERE id = ?1")?.execute(params![id, name])?;
    Ok(())
}

/// How good a name is for a row: the table's own spelling, then no comma,
/// then more letters and digits.
fn standing(name: &str) -> (bool, bool, usize) {
    let table = composer(name).is_some_and(|known| known.name == name);
    (table, !name.contains(','), name.chars().filter(|c| c.is_alphanumeric()).count())
}

fn better(offered: &str, current: &str) -> bool {
    match standing(offered).cmp(&standing(current)) {
        Ordering::Greater => true,
        Ordering::Less => false,
        // A fixed tie-break, so the order of the reads does not pick.
        Ordering::Equal => offered < current,
    }
}

/// Gives row `id` the name `offered` when it is better than the one it has.
/// A row with another id holding it keeps it unless its id is the larger.
fn offer_name(conn: &Connection, id: i64, offered: &str) -> rusqlite::Result<()> {
    let current = row(conn, id)?;
    let held = current.mbid.as_deref().and_then(|mine| placeholder_base(&current.name, mine)).is_some();
    if offered == current.name || (!held && !better(offered, &current.name)) {
        return Ok(());
    }
    match by_name(conn, offered)? {
        Some(other) if other != id => {
            let holder = row(conn, other)?;
            match (current.mbid.as_deref(), holder.mbid.as_deref()) {
                (Some(mine), Some(theirs)) if mine < theirs => {
                    rename(conn, holder.id, &placeholder(&holder.name, theirs))?;
                    rename(conn, id, offered)?;
                }
                _ => return Ok(()),
            }
        }
        _ => rename(conn, id, offered)?,
    }
    restore(conn, &current.name)
}

/// A name that went free goes back to the person a placeholder kept from it:
/// the one with the smallest id.
pub(crate) fn restore(conn: &Connection, freed: &str) -> rusqlite::Result<()> {
    if by_name(conn, freed)?.is_some() {
        return Ok(());
    }
    let waiting: Option<i64> = conn
        .prepare_cached(
            "SELECT id FROM composers
              WHERE mbid IS NOT NULL AND name = ?1 || ' (' || substr(mbid, 1, 8) || ')'
              ORDER BY mbid LIMIT 1",
        )?
        .query_row(params![freed], |r| r.get(0))
        .optional()?;
    if let Some(id) = waiting {
        rename(conn, id, freed)?;
    }
    Ok(())
}

/// Every placeholder whose spelling is free again takes it back: after rows
/// go in bulk.
pub(crate) fn restore_all(conn: &Connection) -> rusqlite::Result<()> {
    let held: Vec<String> = {
        let mut stmt = conn.prepare("SELECT name, mbid FROM composers WHERE mbid IS NOT NULL AND name LIKE '% (%)'")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut held = Vec::new();
        for found in rows {
            let (name, mbid) = found?;
            held.extend(placeholder_base(&name, &mbid).map(str::to_string));
        }
        held
    };
    for base in held {
        restore(conn, &base)?;
    }
    Ok(())
}

/// Row `from` is row `into`'s person: its tracks, its albums and its
/// spellings go to `into`, which may take its name, and it goes.
fn merge(conn: &Connection, from: i64, into: i64) -> rusqlite::Result<()> {
    let gone = row(conn, from)?;
    for sql in [
        "INSERT OR IGNORE INTO track_composers (track_id, composer_id) SELECT track_id, ?2 FROM track_composers WHERE composer_id = ?1",
        "DELETE FROM track_composers WHERE composer_id = ?1",
        "INSERT OR IGNORE INTO album_composers (album_id, composer_id, ordering, source)
           SELECT album_id, ?2, ordering, source FROM album_composers WHERE composer_id = ?1",
        "DELETE FROM album_composers WHERE composer_id = ?1",
        "UPDATE composer_aliases SET composer_id = ?2 WHERE composer_id = ?1",
        "UPDATE composers SET sort_name = coalesce(nullif(sort_name, ''), (SELECT sort_name FROM composers WHERE id = ?1)) WHERE id = ?2",
        "DELETE FROM composers WHERE id = ?1",
    ] {
        conn.prepare_cached(sql)?.execute(params![from, into])?;
    }
    offer_name(conn, into, &gone.name)?;
    restore(conn, &gone.name)
}

/// Links a track to the composers its credit names, replacing what it had:
/// a value with several names is split as `split_composers` says, and each
/// name goes through [`store_composer`]. An id or a sort name goes to a name
/// only when the file gives one per name; by position otherwise, the id of
/// one of two writers would land on a credit that names both. A composer the
/// track leaves with no track and no record goes, with its spellings.
pub(crate) fn link_track_composers(
    conn: &Connection,
    track_id: i64,
    composers: &[String],
    ids: &[String],
    sorts: &[String],
    classical: bool,
) -> rusqlite::Result<()> {
    let before: Vec<i64> = conn
        .prepare_cached("SELECT composer_id FROM track_composers WHERE track_id = ?1")?
        .query_map(params![track_id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    conn.prepare_cached("DELETE FROM track_composers WHERE track_id = ?1")?.execute(params![track_id])?;
    let names = super::split_composers(composers);
    let paired = |list: &[String], index: usize| if list.len() == names.len() { list.get(index).cloned() } else { None };
    for (index, name) in names.iter().enumerate() {
        let (id, sort) = (paired(ids, index), paired(sorts, index));
        if let Some(composer) = store_composer(conn, name, id.as_deref(), sort.as_deref(), classical)? {
            conn.prepare_cached("INSERT OR IGNORE INTO track_composers (track_id, composer_id) VALUES (?1, ?2)")?
                .execute(params![track_id, composer])?;
        }
    }
    for composer in before {
        let name: Option<String> = conn
            .prepare_cached(
                "SELECT name FROM composers WHERE id = ?1
                   AND NOT EXISTS (SELECT 1 FROM track_composers WHERE composer_id = ?1)
                   AND NOT EXISTS (SELECT 1 FROM album_composers WHERE composer_id = ?1)",
            )?
            .query_row(params![composer], |r| r.get(0))
            .optional()?;
        if let Some(name) = name {
            conn.prepare_cached("DELETE FROM composer_aliases WHERE composer_id = ?1")?.execute(params![composer])?;
            conn.prepare_cached("DELETE FROM composers WHERE id = ?1")?.execute(params![composer])?;
            restore(conn, &name)?;
        }
    }
    Ok(())
}
