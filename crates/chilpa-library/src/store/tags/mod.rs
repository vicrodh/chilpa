//! The listener's tags: words put on tracks, records and source items.
//!
//! A tag is a mark of the listener's, kept by the library and never written
//! into a file, so it works on anything the library can show, local or not.
//! A record's tag counts for every track on it: it is stored once, on the
//! record, and every set below adds the record's tracks when it reads it.
//! Nothing here runs during a scan; a tag is written when the listener
//! writes it.

mod lists;
mod offers;
mod suggest;
mod transfer;

pub use lists::TagList;
pub use offers::{Accepted, HeardAlbum, Offered, TurnedDown};
pub use suggest::{mood_score, Suggestion, MOOD_WORDS};
pub use transfer::Imported;

use super::{now_unix, Library};
use rusqlite::{params, params_from_iter, OptionalExtension};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicI64, Ordering};

/// The groups a tag can be in; a word the listener writes starts in `mine`.
pub const GROUPS: [&str; 4] = ["mine", "mood", "style", "occasion"];

/// The longest name a tag keeps, in characters.
const NAME_LIMIT: usize = 64;

/// Every (track, tag) pair, with a record's tags reaching each of its tracks.
pub(crate) const TAGGED: &str = "SELECT track_id, tag_id FROM track_tags
     UNION SELECT t.id, a.tag_id FROM album_tags a JOIN tracks t ON t.album_id = a.album_id";

/// Which tag it is, for whoever comes back to it later. Its number is given
/// to another once it is gone; when it was made stays with it, and no two are
/// made at the same time (`moment`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TagId {
    pub number: i64,
    pub made: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub id: i64,
    pub made: i64,
    pub name: String,
    pub group: String,
    pub word_key: Option<String>,
    /// Tracks that carry it, their own or through their record, plus the
    /// source items it is on.
    pub uses: i64,
}

impl Tag {
    pub fn which(&self) -> TagId {
        TagId { number: self.id, made: self.made }
    }
}

/// The last one given.
static MOMENT: AtomicI64 = AtomicI64::new(0);

/// The time in seconds, and never the same twice nor before one given
/// already: it tells what was made or put by one act from the next, however
/// close.
fn moment() -> i64 {
    let after = |last: i64| now_unix().max(last + 1);
    let mut given = 0;
    let _ = MOMENT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |last| {
        given = after(last);
        Some(given)
    });
    given
}

/// The tag of one of Chilpa's words: one of the listener's own that is called
/// as the word is, in English or as the window shows it, before the one kept
/// by its key.
pub fn tag_of_word<'a>(tags: &'a [Tag], key: &str, name: &str) -> Option<&'a Tag> {
    let names = [folded(name), folded(&chilpa_i18n::t(name))];
    tags.iter()
        .find(|tag| tag.word_key.is_none() && names.contains(&folded(&tag.name)))
        .or_else(|| tags.iter().find(|tag| tag.word_key.as_deref() == Some(key)))
}

/// Which tags a set must have, may have and must not have. `all_of` and
/// `any_of` both empty select nothing: a rule with no tag is not the whole
/// library.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TagRule {
    pub all_of: Vec<i64>,
    pub any_of: Vec<i64>,
    pub none_of: Vec<i64>,
}

impl TagRule {
    pub fn is_empty(&self) -> bool {
        self.all_of.is_empty() && self.any_of.is_empty()
    }

    pub fn names(&self, tag: i64) -> bool {
        self.all_of.contains(&tag) || self.any_of.contains(&tag) || self.none_of.contains(&tag)
    }

    fn holds(&self, tags: &BTreeSet<i64>) -> bool {
        !self.is_empty()
            && self.all_of.iter().all(|tag| tags.contains(tag))
            && (self.any_of.is_empty() || self.any_of.iter().any(|tag| tags.contains(tag)))
            && !self.none_of.iter().any(|tag| tags.contains(tag))
    }
}

/// An item a source lists, named the way `external_ratings` names it.
#[derive(Clone, Copy, Debug)]
pub struct SourceItem<'a> {
    pub source: &'a str,
    pub kind: &'a str,
    pub identity: &'a str,
    pub isrc: Option<&'a str>,
}

/// How many of the given targets carry each tag, and how many of those carry
/// it only through their record (which a track cannot take off on its own).
pub type TagCounts = BTreeMap<i64, (usize, usize)>;

fn invalid(what: &str) -> rusqlite::Error {
    rusqlite::Error::InvalidParameterName(what.into())
}

/// The name as kept: trimmed, inner runs of space made one, at most
/// `NAME_LIMIT` characters.
pub fn clean_name(name: &str) -> Option<String> {
    let joined = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let kept: String = joined.chars().take(NAME_LIMIT).collect();
    (!kept.is_empty()).then_some(kept)
}

fn folded(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn group_of(group: &str) -> rusqlite::Result<&str> {
    GROUPS.iter().copied().find(|known| *known == group).ok_or_else(|| invalid("unknown tag group"))
}

fn origin_of(origin: &str) -> rusqlite::Result<&str> {
    ["hand", "accepted"].into_iter().find(|known| *known == origin).ok_or_else(|| invalid("unknown tag origin"))
}

pub(crate) fn marks(n: usize) -> String {
    vec!["?"; n].join(",")
}

impl Library {
    /// Every tag, by name, with how much it is used.
    pub fn tags(&self) -> rusqlite::Result<Vec<Tag>> {
        let mut uses: BTreeMap<i64, i64> = BTreeMap::new();
        let mut counted = self.db.prepare(&format!(
            "SELECT x.tag_id, count(*) FROM ({TAGGED}) x
             JOIN tracks t ON t.id = x.track_id AND t.present = 1
             GROUP BY x.tag_id"
        ))?;
        for row in counted.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
            let (tag, n) = row?;
            *uses.entry(tag).or_default() += n;
        }
        let mut listed = self.db.prepare("SELECT tag_id, count(*) FROM source_tags GROUP BY tag_id")?;
        for row in listed.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
            let (tag, n) = row?;
            *uses.entry(tag).or_default() += n;
        }
        let mut tags = self.tag_words()?;
        tags.iter_mut().for_each(|tag| tag.uses = uses.get(&tag.id).copied().unwrap_or(0));
        Ok(tags)
    }

    /// The same without counting, with no uses: what counts reads every track
    /// that has a tag.
    pub fn tag_words(&self) -> rusqlite::Result<Vec<Tag>> {
        let mut stmt = self.db.prepare("SELECT id, name, grp, word_key, created_at FROM tags ORDER BY name COLLATE NATURAL_ORDER, id")?;
        let rows = stmt.query_map([], |r| {
            Ok(Tag { id: r.get(0)?, name: r.get(1)?, group: r.get(2)?, word_key: r.get(3)?, made: r.get(4)?, uses: 0 })
        })?;
        rows.collect()
    }

    /// The names of the tags some reachable track carries, the way the
    /// query vocabulary reads them.
    pub fn tag_names_in_use(&self) -> rusqlite::Result<Vec<String>> {
        let mut stmt = self.db.prepare(&format!(
            "SELECT DISTINCT g.name FROM tags g JOIN ({TAGGED}) x ON x.tag_id = g.id JOIN tracks t ON t.id = x.track_id
             WHERE t.present = 1 AND t.source_id IN (SELECT id FROM sources WHERE enabled = 1) ORDER BY g.name COLLATE NATURAL_ORDER"
        ))?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        rows.collect()
    }

    /// The Library's tag column: each tag the filter's tracks carry, their
    /// own or through their record, with how many records hold it, and the
    /// key of Chilpa's word when it is one (shown translated). Names that
    /// differ only in case are one entry.
    pub fn facet_tags(&self, filter: &super::Filter) -> rusqlite::Result<Vec<(super::FacetEntry, Option<String>)>> {
        let (condition, args) = self.browse_clause(filter)?;
        let mut stmt = self.db.prepare(&format!(
            "SELECT min(g.name), max(g.word_key), count(DISTINCT coalesce(a.id, -t.id))
             FROM tracks t LEFT JOIN albums a ON a.id = t.album_id
             JOIN ({TAGGED}) x ON x.track_id = t.id JOIN tags g ON g.id = x.tag_id
             {condition} GROUP BY g.name COLLATE NOCASE ORDER BY min(g.name) COLLATE NATURAL_ORDER LIMIT 4096"
        ))?;
        let rows = stmt.query_map(params_from_iter(args.iter()), |r| {
            let name: String = r.get(0)?;
            let entry = super::FacetEntry { key: name.clone(), label: name, albums: r.get::<_, i64>(2)? as usize, year: None, icon: String::new() };
            Ok((entry, r.get(1)?))
        })?;
        rows.collect()
    }

    /// The tag with that name, ignoring case and spacing, if there is one. A
    /// word the listener wrote wins over one of Chilpa's with the same name.
    pub fn tag_named(&self, name: &str) -> rusqlite::Result<Option<i64>> {
        let wanted = folded(name);
        let mut stmt = self.db.prepare("SELECT id, name FROM tags ORDER BY word_key IS NOT NULL, id")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, name) = row?;
            if folded(&name) == wanted {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    /// Makes a tag the listener wrote, or gives back the one that already
    /// has that name.
    pub fn create_tag(&self, name: &str, group: &str) -> rusqlite::Result<i64> {
        let name = clean_name(name).ok_or_else(|| invalid("empty tag name"))?;
        let group = group_of(group)?;
        if let Some(id) = self.tag_named(&name)? {
            return Ok(id);
        }
        self.db.execute("INSERT INTO tags (name, grp, created_at) VALUES (?1, ?2, ?3)", params![name, group, moment()])?;
        Ok(self.db.last_insert_rowid())
    }

    /// One of Chilpa's own words, made the first time it is used unless the
    /// listener has a tag called as it (`tag_of_word`).
    pub fn word_tag(&self, key: &str, name: &str, group: &str) -> rusqlite::Result<i64> {
        let group = group_of(group)?;
        if key.is_empty() {
            return Err(invalid("empty vocabulary key"));
        }
        if let Some(tag) = tag_of_word(&self.tag_words()?, key, name) {
            return Ok(tag.id);
        }
        let name = clean_name(name).ok_or_else(|| invalid("empty tag name"))?;
        self.db.execute(
            "INSERT INTO tags (name, grp, word_key, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![name, group, key, moment()],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn rename_tag(&self, id: i64, name: &str) -> rusqlite::Result<()> {
        let name = clean_name(name).ok_or_else(|| invalid("empty tag name"))?;
        if self.tag_named(&name)?.is_some_and(|other| other != id) {
            return Err(invalid("another tag has that name"));
        }
        self.db.execute("UPDATE tags SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    pub fn regroup_tag(&self, id: i64, group: &str) -> rusqlite::Result<()> {
        let group = group_of(group)?;
        self.db.execute("UPDATE tags SET grp = ?2 WHERE id = ?1", params![id, group])?;
        Ok(())
    }

    /// Takes the tag off everything that carries it and out of the rules that
    /// name it, and forgets what was turned down for it: nothing keeps its
    /// number, which the next tag made may get.
    pub fn delete_tag(&self, id: i64) -> rusqlite::Result<()> {
        let tx = self.own_transaction()?;
        let word: Option<String> = tx.query_row("SELECT word_key FROM tags WHERE id = ?1", [id], |r| r.get(0)).optional()?.flatten();
        if let Some(word) = word {
            tx.execute("DELETE FROM tag_dismissed WHERE tag_key = ?1", [word])?;
        }
        self.drop_tag(id)?;
        tx.finish()
    }

    /// The same, but for what was turned down of the word it is, which may
    /// have been before there was a tag of it.
    fn drop_tag(&self, id: i64) -> rusqlite::Result<()> {
        if let Some(made) = self.db.query_row("SELECT created_at FROM tags WHERE id = ?1", [id], |r| r.get(0)).optional()? {
            // The clock may have been set back since.
            MOMENT.fetch_max(made, Ordering::Relaxed);
        }
        self.db.execute("DELETE FROM tag_dismissed WHERE tag_key = ?1", [format!("tag:{id}")])?;
        self.leave_out_of_lists(id)?;
        self.db.execute("DELETE FROM tags WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Puts the tag on the tracks, or takes it off. A track that is not in
    /// the library is passed over. Returns how many links changed.
    pub fn tag_tracks(&self, tag: i64, tracks: &[i64], on: bool, origin: &str) -> rusqlite::Result<usize> {
        let origin = origin_of(origin)?;
        let tx = self.own_transaction()?;
        let now = now_unix();
        let mut changed = 0;
        for track in tracks {
            changed += if on {
                tx.execute(
                    "INSERT OR IGNORE INTO track_tags (tag_id, track_id, origin, added_at)
                     SELECT ?1, id, ?3, ?4 FROM tracks WHERE id = ?2",
                    params![tag, track, origin, now],
                )?
            } else {
                tx.execute("DELETE FROM track_tags WHERE tag_id = ?1 AND track_id = ?2", params![tag, track])?
            };
        }
        tx.finish()?;
        Ok(changed)
    }

    /// Puts the tag on the records, or takes it off. It then counts for each
    /// of their tracks.
    pub fn tag_albums(&self, tag: i64, albums: &[i64], on: bool, origin: &str) -> rusqlite::Result<usize> {
        let origin = origin_of(origin)?;
        let tx = self.own_transaction()?;
        let now = now_unix();
        let mut changed = 0;
        for album in albums {
            changed += if on {
                tx.execute(
                    "INSERT OR IGNORE INTO album_tags (tag_id, album_id, origin, added_at)
                     SELECT ?1, id, ?3, ?4 FROM albums WHERE id = ?2",
                    params![tag, album, origin, now],
                )?
            } else {
                tx.execute("DELETE FROM album_tags WHERE tag_id = ?1 AND album_id = ?2", params![tag, album])?
            };
        }
        tx.finish()?;
        Ok(changed)
    }

    /// Puts the tag on items a source lists, or takes it off. The ISRC, when
    /// the source gave one, lets a copy of the same recording in the library
    /// be offered the tag.
    pub fn tag_source_items(&self, tag: i64, items: &[SourceItem], on: bool, origin: &str) -> rusqlite::Result<usize> {
        let origin = origin_of(origin)?;
        if items.iter().any(|item| item.source.is_empty() || item.identity.is_empty() || !["track", "album"].contains(&item.kind)) {
            return Err(invalid("invalid source item"));
        }
        let tx = self.own_transaction()?;
        let now = now_unix();
        let mut changed = 0;
        for item in items {
            let isrc = item.isrc.map(str::trim).filter(|isrc| !isrc.is_empty());
            changed += if on {
                tx.execute(
                    "INSERT INTO source_tags (tag_id, source, kind, external_id, isrc, origin, added_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(tag_id, source, kind, external_id)
                     DO UPDATE SET isrc = COALESCE(excluded.isrc, source_tags.isrc)
                     WHERE source_tags.isrc IS NOT excluded.isrc AND excluded.isrc IS NOT NULL",
                    params![tag, item.source, item.kind, item.identity, isrc, origin, now],
                )?
            } else {
                tx.execute(
                    "DELETE FROM source_tags WHERE tag_id = ?1 AND source = ?2 AND kind = ?3 AND external_id = ?4",
                    params![tag, item.source, item.kind, item.identity],
                )?
            };
        }
        tx.finish()?;
        Ok(changed)
    }

    /// For each tag on any of the tracks: how many carry it, and how many of
    /// those only through their record.
    pub fn tag_counts_for_tracks(&self, tracks: &[i64]) -> rusqlite::Result<TagCounts> {
        let mut own: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
        let mut inherited: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
        for chunk in tracks.chunks(500) {
            let mut stmt = self.db.prepare(&format!(
                "SELECT tag_id, track_id FROM track_tags WHERE track_id IN ({})", marks(chunk.len())
            ))?;
            for row in stmt.query_map(params_from_iter(chunk), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
                let (tag, track) = row?;
                own.entry(tag).or_default().insert(track);
            }
            let mut stmt = self.db.prepare(&format!(
                "SELECT a.tag_id, t.id FROM album_tags a JOIN tracks t ON t.album_id = a.album_id
                 WHERE t.id IN ({})", marks(chunk.len())
            ))?;
            for row in stmt.query_map(params_from_iter(chunk), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
                let (tag, track) = row?;
                inherited.entry(tag).or_default().insert(track);
            }
        }
        let mut counts = TagCounts::new();
        for tag in own.keys().chain(inherited.keys()) {
            let mine = own.get(tag).cloned().unwrap_or_default();
            let theirs = inherited.get(tag).cloned().unwrap_or_default();
            let all = mine.union(&theirs).count();
            let only_record = theirs.difference(&mine).count();
            counts.insert(*tag, (all, only_record));
        }
        Ok(counts)
    }

    /// For each tag on any of the records, how many of them carry it.
    pub fn tag_counts_for_albums(&self, albums: &[i64]) -> rusqlite::Result<TagCounts> {
        let mut counts = TagCounts::new();
        for chunk in albums.chunks(500) {
            let mut stmt = self.db.prepare(&format!(
                "SELECT tag_id, count(*) FROM album_tags WHERE album_id IN ({}) GROUP BY tag_id", marks(chunk.len())
            ))?;
            for row in stmt.query_map(params_from_iter(chunk), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? as usize)))? {
                let (tag, n) = row?;
                counts.entry(tag).or_insert((0, 0)).0 += n;
            }
        }
        Ok(counts)
    }

    /// For each tag on any of the items (source, kind, identity), how many
    /// of them carry it.
    pub fn tag_counts_for_source(&self, items: &[(String, String, String)]) -> rusqlite::Result<TagCounts> {
        let mut counts = TagCounts::new();
        let mut stmt = self.db.prepare("SELECT tag_id FROM source_tags WHERE source = ?1 AND kind = ?2 AND external_id = ?3")?;
        for (source, kind, identity) in items {
            for tag in stmt.query_map(params![source, kind, identity], |r| r.get::<_, i64>(0))? {
                counts.entry(tag?).or_insert((0, 0)).0 += 1;
            }
        }
        Ok(counts)
    }

    /// The names of the tags on each source item, keyed (source, kind,
    /// identity): how a library screen filters the items it shows.
    pub fn source_item_tags(&self) -> rusqlite::Result<BTreeMap<(String, String, String), Vec<String>>> {
        let mut stmt = self.db.prepare(
            "SELECT s.source, s.kind, s.external_id, g.name FROM source_tags s JOIN tags g ON g.id = s.tag_id
             ORDER BY g.name COLLATE NATURAL_ORDER",
        )?;
        let mut out: BTreeMap<(String, String, String), Vec<String>> = BTreeMap::new();
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))? {
            let (source, kind, identity, name) = row?;
            out.entry((source, kind, identity)).or_default().push(name);
        }
        Ok(out)
    }

    /// The library tracks the rule selects, present and from an enabled
    /// source, in shelf order.
    pub fn tagged_track_ids(&self, rule: &TagRule) -> rusqlite::Result<Vec<i64>> {
        if rule.is_empty() {
            return Ok(Vec::new());
        }
        let (condition, args) = rule_condition(rule);
        let mut stmt = self.db.prepare(&format!(
            "WITH tagged(track_id, tag_id) AS ({TAGGED})
             SELECT t.id FROM tracks t
             JOIN sources s ON s.id = t.source_id AND s.enabled = 1
             WHERE t.present = 1 {condition}
             ORDER BY t.artist_key, t.artist COLLATE NOCASE, t.album_id, t.disc_number, t.track_number, t.title_key"
        ))?;
        let rows = stmt.query_map(params_from_iter(args), |r| r.get::<_, i64>(0))?;
        rows.collect()
    }

    /// How many library tracks the rule selects and how long they run.
    pub fn tagged_duration(&self, rule: &TagRule) -> rusqlite::Result<(i64, i64)> {
        if rule.is_empty() {
            return Ok((0, 0));
        }
        let (condition, args) = rule_condition(rule);
        self.db.query_row(
            &format!(
                "WITH tagged(track_id, tag_id) AS ({TAGGED})
                 SELECT count(*), COALESCE(sum(t.duration_ms), 0) FROM tracks t
                 JOIN sources s ON s.id = t.source_id AND s.enabled = 1
                 WHERE t.present = 1 {condition}"
            ),
            params_from_iter(args),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    }

    /// The source tracks (source, identity) the rule selects.
    pub fn tagged_source_tracks(&self, rule: &TagRule) -> rusqlite::Result<Vec<(String, String)>> {
        if rule.is_empty() {
            return Ok(Vec::new());
        }
        Ok(self
            .source_tag_sets("track")?
            .into_iter()
            .filter(|(_, tags)| rule.holds(tags))
            .map(|((source, identity), _)| (source, identity))
            .collect())
    }

    fn source_tag_sets(&self, kind: &str) -> rusqlite::Result<BTreeMap<(String, String), BTreeSet<i64>>> {
        let mut stmt = self.db.prepare("SELECT source, external_id, tag_id FROM source_tags WHERE kind = ?1")?;
        let mut sets: BTreeMap<(String, String), BTreeSet<i64>> = BTreeMap::new();
        for row in stmt.query_map([kind], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))? {
            let (source, identity, tag) = row?;
            sets.entry((source, identity)).or_default().insert(tag);
        }
        Ok(sets)
    }

    /// For each tag, how many tracks carry it together with every picked
    /// tag: library tracks and source items alike.
    pub fn tag_co_counts(&self, picked: &[i64]) -> rusqlite::Result<BTreeMap<i64, i64>> {
        let picked: Vec<i64> = picked.iter().copied().collect::<BTreeSet<_>>().into_iter().collect();
        let mut counts: BTreeMap<i64, i64> = BTreeMap::new();
        if picked.is_empty() {
            return Ok(counts);
        }
        let mut args: Vec<i64> = picked.clone();
        args.push(picked.len() as i64);
        let mut stmt = self.db.prepare(&format!(
            "WITH tagged(track_id, tag_id) AS ({TAGGED}),
             chosen(track_id) AS (
                 SELECT x.track_id FROM tagged x JOIN tracks t ON t.id = x.track_id AND t.present = 1
                 WHERE x.tag_id IN ({}) GROUP BY x.track_id HAVING count(DISTINCT x.tag_id) = ?
             )
             SELECT tag_id, count(*) FROM tagged WHERE track_id IN (SELECT track_id FROM chosen) GROUP BY tag_id",
            marks(picked.len())
        ))?;
        for row in stmt.query_map(params_from_iter(args), |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
            let (tag, n) = row?;
            *counts.entry(tag).or_default() += n;
        }
        for kind in ["track", "album"] {
            for tags in self.source_tag_sets(kind)?.values() {
                if picked.iter().all(|tag| tags.contains(tag)) {
                    for tag in tags {
                        *counts.entry(*tag).or_default() += 1;
                    }
                }
            }
        }
        Ok(counts)
    }
}

/// The rule as SQL over a `tagged` CTE and a `tracks t`, with its arguments.
pub(crate) fn rule_condition(rule: &TagRule) -> (String, Vec<i64>) {
    let mut sql = String::new();
    let mut args = Vec::new();
    let all: Vec<i64> = rule.all_of.iter().copied().collect::<BTreeSet<_>>().into_iter().collect();
    if !all.is_empty() {
        sql.push_str(&format!(
            " AND t.id IN (SELECT track_id FROM tagged WHERE tag_id IN ({}) GROUP BY track_id HAVING count(DISTINCT tag_id) = ?)",
            marks(all.len())
        ));
        args.extend(all.iter().copied());
        args.push(all.len() as i64);
    }
    if !rule.any_of.is_empty() {
        sql.push_str(&format!(" AND t.id IN (SELECT track_id FROM tagged WHERE tag_id IN ({}))", marks(rule.any_of.len())));
        args.extend(rule.any_of.iter().copied());
    }
    if !rule.none_of.is_empty() {
        sql.push_str(&format!(" AND t.id NOT IN (SELECT track_id FROM tagged WHERE tag_id IN ({}))", marks(rule.none_of.len())));
        args.extend(rule.none_of.iter().copied());
    }
    (sql, args)
}

#[cfg(test)]
mod tests;
