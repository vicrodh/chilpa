//! Persistence for 3-level works, canonical composer identities, structured
//! recording credits, and album composer rollups (schema V66).

use super::Library;
use crate::classical::canonical_composer_key;
use crate::store::query::fold;
use chilpa_tags::Tags;
use rusqlite::{params, OptionalExtension};
use serde_json::json;
use std::collections::{HashMap, HashSet};

/// Placeholder composer names excluded from album composer rollups.
pub(crate) fn is_excluded_composer(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "[anonymous]" | "[traditional]" | "[unknown]" | "anonymous" | "traditional" | "unknown"
    )
}

/// Inserts or resolves a composer. A file with a work or roles names its
/// composers the classical way: by `mbid`, which tells apart two composers
/// one spelling can name, then by the canonical key, which knows the
/// classical table and its initials ("J.S. Bach"), then by the name without
/// case. Any other file names them as written: by a spelling
/// a classical file already gave a composer, then by the name, so
/// "R. Williams" on a song stays the song's writer. Fills `mbid` and
/// `sort_name` only when empty.
pub(crate) fn store_composer(
    conn: &rusqlite::Connection,
    raw_name: &str,
    mbid: Option<&str>,
    sort_name: Option<&str>,
    classical: bool,
) -> rusqlite::Result<Option<i64>> {
    let name = raw_name.trim();
    if name.is_empty() {
        return Ok(None);
    }
    let mbid = mbid.map(str::trim).filter(|s| !s.is_empty());
    let sort_name = sort_name.map(str::trim).filter(|s| !s.is_empty());
    let folded = fold(name);
    let key = if classical { canonical_composer_key(name) } else { folded.clone() };

    let mut found: Option<i64> = None;
    if let Some(id_str) = mbid {
        found = conn
            .prepare_cached("SELECT id FROM composers WHERE mbid = ?1")?
            .query_row(params![id_str], |r| r.get(0))
            .optional()?;
    }
    if found.is_none() && !key.is_empty() {
        found = conn
            .prepare_cached("SELECT composer_id FROM composer_aliases WHERE alias_folded = ?1")?
            .query_row(params![key], |r| r.get(0))
            .optional()?;
    }
    if found.is_none() {
        found = conn
            .prepare_cached("SELECT id FROM composers WHERE name = ?1")?
            .query_row(params![name], |r| r.get(0))
            .optional()?;
    }

    let id = match found {
        Some(existing) => {
            if let Some(id_str) = mbid {
                let taken: Option<i64> = conn
                    .prepare_cached("SELECT id FROM composers WHERE mbid = ?1 AND id <> ?2")?
                    .query_row(params![id_str, existing], |r| r.get(0))
                    .optional()?;
                if taken.is_none() {
                    conn.prepare_cached(
                        "UPDATE composers SET mbid = coalesce(nullif(mbid, ''), ?2) WHERE id = ?1",
                    )?
                    .execute(params![existing, id_str])?;
                }
            }
            if let Some(sort) = sort_name {
                conn.prepare_cached(
                    "UPDATE composers SET sort_name = coalesce(nullif(sort_name, ''), ?2) WHERE id = ?1",
                )?
                .execute(params![existing, sort])?;
            }
            existing
        }
        None => {
            conn.prepare_cached("INSERT OR IGNORE INTO composers (name, mbid, sort_name) VALUES (?1, ?2, ?3)")?
                .execute(params![name, mbid, sort_name])?;
            conn.prepare_cached("SELECT id FROM composers WHERE name = ?1")?
                .query_row(params![name], |r| r.get(0))?
        }
    };

    if classical {
        let mut alias_insert = conn.prepare_cached(
            "INSERT OR IGNORE INTO composer_aliases (alias_folded, composer_id) VALUES (?1, ?2)",
        )?;
        for spelling in [&key, &folded] {
            if !spelling.is_empty() {
                alias_insert.execute(params![spelling, id])?;
            }
        }
    }
    Ok(Some(id))
}

/// Links a track to the composers its credit names, replacing what it had:
/// a value with several names is split as `split_composers` says, and each
/// name goes through `store_composer`, the classical way when `classical`. An id or a sort name goes to a name
/// only when the file gives one per name; by position otherwise, the id of
/// one of two writers would land on a credit that names both. A composer the
/// track leaves with no track and no record goes, with its spellings.
pub(crate) fn link_track_composers(
    conn: &rusqlite::Connection,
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
    let mut link = conn.prepare_cached("INSERT OR IGNORE INTO track_composers (track_id, composer_id) VALUES (?1, ?2)")?;
    for (index, name) in names.iter().enumerate() {
        let (id, sort) = (paired(ids, index), paired(sorts, index));
        if let Some(composer) = store_composer(conn, name, id.as_deref(), sort.as_deref(), classical)? {
            link.execute(params![track_id, composer])?;
        }
    }
    for composer in before {
        let gone = conn
            .prepare_cached(
                "DELETE FROM composers WHERE id = ?1
                   AND NOT EXISTS (SELECT 1 FROM track_composers WHERE composer_id = ?1)
                   AND NOT EXISTS (SELECT 1 FROM album_composers WHERE composer_id = ?1)",
            )?
            .execute(params![composer])?;
        if gone > 0 {
            conn.prepare_cached("DELETE FROM composer_aliases WHERE composer_id = ?1")?.execute(params![composer])?;
        }
    }
    Ok(())
}

/// Inserts or updates a work node in `works`, keyed by `mbid` when present or
/// `work_key` otherwise. A node found again takes `title` when `titled`: the
/// file read last says what the work is called now. A part known only by its
/// id passes the work's title and is not `titled`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn store_work(
    conn: &rusqlite::Connection,
    title: &str,
    titled: bool,
    work_key: &str,
    mbid: Option<&str>,
    parent_work_id: Option<i64>,
    depth: i64,
    work_type: Option<&str>,
    opus: Option<&str>,
) -> rusqlite::Result<i64> {
    let title = title.trim();
    let sort_title = title.to_lowercase();
    let mbid = mbid.map(str::trim).filter(|s| !s.is_empty());
    let work_type = work_type.map(str::trim).filter(|s| !s.is_empty());
    let opus = opus.map(str::trim).filter(|s| !s.is_empty());

    let existing: Option<i64> = if let Some(id_str) = mbid {
        conn.prepare_cached("SELECT id FROM works WHERE mbid = ?1")?
            .query_row(params![id_str], |r| r.get(0))
            .optional()?
    } else {
        None
    }
    .or_else(|| {
        conn.prepare_cached("SELECT id FROM works WHERE work_key = ?1")
            .ok()?
            .query_row(params![work_key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    });

    if let Some(id) = existing {
        let can_set_mbid = match mbid {
            Some(id_str) => conn
                .prepare_cached("SELECT id FROM works WHERE mbid = ?1 AND id <> ?2")?
                .query_row(params![id_str, id], |r| r.get::<_, i64>(0))
                .optional()?
                .is_none(),
            None => false,
        };
        // A node is never its own parent.
        conn.prepare_cached(
            "UPDATE works SET
                mbid = CASE WHEN ?2 IS NOT NULL AND ?3 = 1 THEN ?2 ELSE mbid END,
                parent_work_id = CASE WHEN ?4 = ?1 THEN parent_work_id ELSE coalesce(parent_work_id, ?4) END,
                work_type = coalesce(nullif(work_type, ''), ?5),
                opus = coalesce(nullif(opus, ''), ?6),
                title = CASE WHEN ?7 = 1 AND ?8 <> '' THEN ?8 ELSE title END,
                sort_title = CASE WHEN ?7 = 1 AND ?8 <> '' THEN ?9 ELSE sort_title END
             WHERE id = ?1",
        )?
        .execute(params![id, mbid, i64::from(can_set_mbid), parent_work_id, work_type, opus, i64::from(titled), title, sort_title])?;
        return Ok(id);
    }

    conn.prepare_cached(
        "INSERT INTO works (mbid, parent_work_id, depth, title, sort_title, work_type, opus, work_key)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?
    .execute(params![mbid, parent_work_id, depth, title, sort_title, work_type, opus, work_key])?;
    Ok(conn.last_insert_rowid())
}

fn parse_performer_entry(raw: &str) -> (String, String) {
    let trimmed = raw.trim();
    if let Some(without_end) = trimmed.strip_suffix(')') {
        if let Some((name, detail)) = without_end.rsplit_once('(') {
            let name = name.trim();
            let detail = detail.trim();
            if !name.is_empty() && !detail.is_empty() {
                return (name.to_string(), detail.to_string());
            }
        }
    }
    (trimmed.to_string(), String::new())
}

impl Library {
    /// Persists composer identities, 3-level works, work credits, recording
    /// credits, and album composer rollups for a track read from local tags
    /// or sidecar overrides.
    pub fn save_track_classical_records(
        &self,
        track_id: i64,
        album_id: Option<i64>,
        tags: &Tags,
        source: &str,
    ) -> rusqlite::Result<()> {
        let tx = self.own_transaction()?;
        let split_names = super::split_composers(&tags.composers);
        link_track_composers(&tx, track_id, &tags.composers, &tags.musicbrainz_composer_ids, &tags.composer_sort, true)?;

        // Replace existing work/credit rows from tags or sidecars.
        clear_classical_rows(&tx, track_id)?;

        if let Some(root_title) = tags.work.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let unknown_scope = json!(album_id.unwrap_or(-track_id));
            let root_key = super::compositions::work_key(root_title, &split_names, unknown_scope.clone());
            let root_id = store_work(
                &tx,
                root_title,
                true,
                &root_key,
                tags.musicbrainz_work_id.as_deref(),
                None,
                0,
                tags.work_type.as_deref(),
                tags.opus.as_deref(),
            )?;

            let section_id = match tags.section.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(section_title) => {
                    let section_key = format!("section:{root_key}:{}", section_title.to_lowercase());
                    Some(store_work(&tx, section_title, true, &section_key, None, Some(root_id), 1, None, None)?)
                }
                None => None,
            };

            let part_title = tags.movement.as_deref().map(str::trim).filter(|s| !s.is_empty());
            // A recording of the whole work names the work's own id: no part.
            let whole = |id: &str| tags.musicbrainz_work_id.as_deref().is_some_and(|work| work.trim().eq_ignore_ascii_case(id.trim()));
            let recorded = tags.musicbrainz_recording_work_id.as_deref().filter(|id| !whole(id));
            let part_id = match (part_title, recorded) {
                (Some(title), mbid) => {
                    let parent = section_id.unwrap_or(root_id);
                    let part_key = format!("part:{parent}:{}", title.to_lowercase());
                    Some(store_work(&tx, title, true, &part_key, mbid, Some(parent), 2, None, None)?)
                }
                (None, Some(mbid)) if !mbid.trim().is_empty() => {
                    let parent = section_id.unwrap_or(root_id);
                    let part_key = format!("part:{parent}:{}", mbid.trim().to_lowercase());
                    Some(store_work(&tx, root_title, false, &part_key, Some(mbid), Some(parent), 2, None, None)?)
                }
                _ => None,
            };

            tx.prepare_cached(
                "INSERT INTO track_works
                   (track_id, root_work_id, section_work_id, part_work_id, part_title,
                    movement_number, movement_total, section_ordinal, source, ordinal)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, 0)",
            )?
            .execute(params![
                track_id,
                root_id,
                section_id,
                part_id,
                part_title,
                tags.movement_number.map(i64::from),
                tags.movement_total.map(i64::from),
                source,
            ])?;

            let mut insert_work_credit = tx.prepare_cached(
                "INSERT INTO work_credits (work_id, person_key, mbid, name, sort_name, role, attributes, ordering, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', ?7, ?8)
                 ON CONFLICT(work_id, role, person_key) DO UPDATE SET
                   mbid = coalesce(nullif(work_credits.mbid, ''), excluded.mbid),
                   sort_name = coalesce(nullif(work_credits.sort_name, ''), excluded.sort_name),
                   source = CASE WHEN excluded.source IN ('tag', 'sidecar') THEN excluded.source ELSE work_credits.source END",
            )?;
            for (ordering, name) in split_names.iter().enumerate() {
                let person_key = canonical_composer_key(name);
                if person_key.is_empty() {
                    continue;
                }
                let mbid = if tags.musicbrainz_composer_ids.len() == split_names.len() {
                    tags.musicbrainz_composer_ids.get(ordering).map(String::as_str)
                } else {
                    None
                };
                let sort_name = if tags.composer_sort.len() == split_names.len() {
                    tags.composer_sort.get(ordering).map(String::as_str)
                } else {
                    None
                };
                insert_work_credit.execute(params![root_id, person_key, mbid, name, sort_name, "composer", ordering as i64, source])?;
            }
            for (role, list) in [("lyricist", &tags.lyricists), ("arranger", &tags.arrangers)] {
                for (ordering, name) in list.iter().enumerate() {
                    let trimmed = name.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    insert_work_credit.execute(params![root_id, fold(trimmed), Option::<&str>::None, trimmed, Option::<&str>::None, role, ordering as i64, source])?;
                }
            }
        }

        let mut insert_credit = tx.prepare_cached(
            "INSERT OR IGNORE INTO track_credits
               (track_id, entity_key, mbid, name, sort_name, role, role_detail, attributes, ordering, source)
             VALUES (?1, ?2, NULL, ?3, NULL, ?4, ?5, '', ?6, ?7)",
        )?;
        let mut seen_roles: HashSet<(String, String)> = HashSet::new();
        for (ordering, credit) in tags.roles.iter().enumerate() {
            let entity_key = fold(&credit.name);
            if entity_key.is_empty() {
                continue;
            }
            seen_roles.insert((credit.role.to_string(), entity_key.clone()));
            insert_credit.execute(params![track_id, entity_key, credit.name.trim(), credit.role, "", ordering as i64, source])?;
        }
        let base_order = tags.roles.len();
        for (offset, entry) in tags.performers.iter().enumerate() {
            let (name, detail) = parse_performer_entry(entry);
            let entity_key = fold(&name);
            if entity_key.is_empty() {
                continue;
            }
            if let Some(mapped) = chilpa_tags::role_of(&detail) {
                if seen_roles.contains(&(mapped.to_string(), entity_key.clone())) {
                    continue;
                }
            }
            insert_credit.execute(params![track_id, entity_key, name, "performer", detail, (base_order + offset) as i64, source])?;
        }
        drop(insert_credit);

        if let Some(aid) = album_id {
            if !tags.album_composers.is_empty() {
                tx.prepare_cached("DELETE FROM album_composers WHERE album_id = ?1")?.execute(params![aid])?;
                let mut insert_ac = tx.prepare_cached(
                    "INSERT OR IGNORE INTO album_composers (album_id, composer_id, ordering, source)
                     VALUES (?1, ?2, ?3, ?4)",
                )?;
                for (ordering, name) in super::split_composers(&tags.album_composers).into_iter().enumerate() {
                    if is_excluded_composer(&name) {
                        continue;
                    }
                    if let Some(composer_id) = store_composer(&tx, &name, None, None, true)? {
                        insert_ac.execute(params![aid, composer_id, ordering as i64, source])?;
                    }
                }
            } else {
                let explicit: i64 = tx
                    .prepare_cached("SELECT count(*) FROM album_composers WHERE album_id = ?1 AND source IN ('tag', 'sidecar')")?
                    .query_row(params![aid], |r| r.get(0))?;
                if explicit == 0 {
                    recompute_album_composers_on(&tx, aid)?;
                }
            }
        }

        tx.finish()
    }

    /// Takes away the works and the recording credits a track had, for a
    /// read of its file that finds none of them any more.
    pub(crate) fn clear_track_classical_records(&self, track_id: i64) -> rusqlite::Result<()> {
        let tx = self.own_transaction()?;
        clear_classical_rows(&tx, track_id)?;
        tx.finish()
    }

    /// Composers no track and no record names, taken away with their
    /// spellings. A read takes away the ones it leaves; this catches the ones
    /// an earlier build left. Returns how many went.
    pub fn forget_unlinked_composers(&self) -> rusqlite::Result<usize> {
        const UNLINKED: &str = "SELECT id FROM composers
            WHERE id NOT IN (SELECT composer_id FROM track_composers)
              AND id NOT IN (SELECT composer_id FROM album_composers)";
        let tx = self.own_transaction()?;
        tx.execute(&format!("DELETE FROM composer_aliases WHERE composer_id IN ({UNLINKED})"), [])?;
        let gone = tx.execute(&format!("DELETE FROM composers WHERE id IN ({UNLINKED})"), [])?;
        tx.finish()?;
        Ok(gone)
    }

    /// Recomputes `album_composers` from its present tracks when no explicit
    /// `ALBUM_COMPOSER` tag exists: excludes `[anonymous]`, `[traditional]`,
    /// `[unknown]`; if composers appearing on more than one track cover at
    /// least half the tracks (`covered * 2 >= total`), keeps only those.
    pub fn recompute_album_composers(&self, album_id: i64) -> rusqlite::Result<()> {
        let tx = self.own_transaction()?;
        recompute_album_composers_on(&tx, album_id)?;
        tx.finish()
    }
}

fn clear_classical_rows(conn: &rusqlite::Connection, track_id: i64) -> rusqlite::Result<()> {
    conn.prepare_cached("DELETE FROM track_works WHERE track_id = ?1")?.execute(params![track_id])?;
    conn.prepare_cached("DELETE FROM track_credits WHERE track_id = ?1")?.execute(params![track_id])?;
    Ok(())
}

fn recompute_album_composers_on(conn: &rusqlite::Connection, album_id: i64) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare_cached(
        "SELECT tc.track_id, c.id, c.name
         FROM tracks t
         JOIN track_composers tc ON tc.track_id = t.id
         JOIN composers c ON c.id = tc.composer_id
         WHERE t.album_id = ?1 AND t.present = 1
         ORDER BY c.id, tc.track_id",
    )?;
    let mut by_composer: HashMap<i64, (String, HashSet<i64>)> = HashMap::new();
    let mut all_tracks: HashSet<i64> = HashSet::new();
    let rows = stmt.query_map(params![album_id], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
    })?;
    for row in rows {
        let (track_id, composer_id, name) = row?;
        if is_excluded_composer(&name) {
            continue;
        }
        all_tracks.insert(track_id);
        by_composer.entry(composer_id).or_insert_with(|| (name, HashSet::new())).1.insert(track_id);
    }
    drop(stmt);

    let total = all_tracks.len();
    let multi_tracks: HashSet<i64> = by_composer
        .values()
        .filter(|(_, tracks)| tracks.len() > 1)
        .flat_map(|(_, tracks)| tracks.iter().copied())
        .collect();
    let use_multi_only = !multi_tracks.is_empty() && multi_tracks.len() * 2 >= total;

    let mut chosen: Vec<(i64, usize)> = by_composer
        .into_iter()
        .filter(|(_, (_, tracks))| !use_multi_only || tracks.len() > 1)
        .map(|(id, (_, tracks))| (id, tracks.len()))
        .collect();
    chosen.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    conn.prepare_cached("DELETE FROM album_composers WHERE album_id = ?1 AND source = 'rollup'")?
        .execute(params![album_id])?;
    let mut insert = conn.prepare_cached(
        "INSERT OR IGNORE INTO album_composers (album_id, composer_id, ordering, source)
         VALUES (?1, ?2, ?3, 'rollup')",
    )?;
    for (ordering, (composer_id, _)) in chosen.into_iter().enumerate() {
        insert.execute(params![album_id, composer_id, ordering as i64])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chilpa_tags::RoleCredit;

    #[test]
    fn saves_three_level_work_composer_mbid_credits_and_album_rollup() {
        let lib = Library::in_memory().unwrap();
        let source = lib.source_id("local", "default").unwrap();
        let album = lib.source_edition(source, "sym", "Symphonies", "Various", Some(1985)).unwrap();
        for (id, num) in [(1, 1), (2, 2), (3, 3)] {
            lib.connection().execute(
                "INSERT INTO tracks(id, source_id, external_id, title, album_id, track_number, added_at)
                 VALUES(?1, ?2, ?3, 'Track', ?4, ?5, 1)",
                params![id, source, format!("/m/{id}.flac"), album, num],
            ).unwrap();
        }
        let tags1 = Tags {
            work: Some("The Marriage of Figaro".into()),
            section: Some("Act I".into()),
            movement: Some("Duettino".into()),
            movement_number: Some(1),
            movement_total: Some(28),
            work_type: Some("Opera".into()),
            opus: Some("K. 492".into()),
            composers: vec!["W. A. Mozart".into()],
            composer_sort: vec!["Mozart, Wolfgang Amadeus".into()],
            musicbrainz_composer_ids: vec!["b972f589-fb0e-474e-b64a-803b0364fa75".into()],
            musicbrainz_work_id: Some("11111111-1111-1111-1111-111111111111".into()),
            musicbrainz_recording_work_id: Some("22222222-2222-2222-2222-222222222222".into()),
            lyricists: vec!["Example Librettist".into()],
            roles: vec![
                RoleCredit { role: "conductor", name: "Sir Georg Solti".into() },
                RoleCredit { role: "orchestra", name: "London Philharmonic Orchestra".into() },
                RoleCredit { role: "choir", name: "London Opera Chorus".into() },
            ],
            performers: vec!["Example Singer (soloist)".into()],
            ..Default::default()
        };
        let tags2 = Tags {
            composers: vec!["Wolfgang Amadeus Mozart".into()],
            musicbrainz_composer_ids: vec!["b972f589-fb0e-474e-b64a-803b0364fa75".into()],
            ..Default::default()
        };
        let tags3 = Tags {
            composers: vec!["Guest Composer".into()],
            ..Default::default()
        };

        lib.save_track_classical_records(1, Some(album), &tags1, "tag").unwrap();
        lib.save_track_classical_records(2, Some(album), &tags2, "tag").unwrap();
        lib.save_track_classical_records(3, Some(album), &tags3, "tag").unwrap();

        // Both Mozart entries deduplicated by MBID into one composer row.
        let composer_count: i64 = lib.connection().query_row(
            "SELECT count(*) FROM composers WHERE mbid = 'b972f589-fb0e-474e-b64a-803b0364fa75'",
            [],
            |r| r.get(0),
        ).unwrap();
        assert_eq!(composer_count, 1);

        // 3-level works linked on track 1.
        let (root_depth, section_depth, part_depth): (i64, i64, i64) = lib.connection().query_row(
            "SELECT r.depth, s.depth, p.depth FROM track_works tw
             JOIN works r ON r.id = tw.root_work_id
             JOIN works s ON s.id = tw.section_work_id
             JOIN works p ON p.id = tw.part_work_id
             WHERE tw.track_id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).unwrap();
        assert_eq!((root_depth, section_depth, part_depth), (0, 1, 2));

        // Album composer rollup excludes Guest Composer because Mozart covers 2/3 >= 50%.
        let album_composers: Vec<String> = lib.connection().prepare(
            "SELECT c.name FROM album_composers ac JOIN composers c ON c.id = ac.composer_id WHERE ac.album_id = ?1",
        ).unwrap().query_map([album], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(album_composers.len(), 1);

        // Track credits preserve distinct roles.
        let roles: Vec<String> = lib.connection().prepare(
            "SELECT role FROM track_credits WHERE track_id = 1 ORDER BY ordering",
        ).unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(roles, ["conductor", "orchestra", "choir", "performer"]);
    }

    fn one_track_album(lib: &Library, ids: &[i64]) -> i64 {
        let source = lib.source_id("local", "default").unwrap();
        let album = lib.source_edition(source, "fifth", "Fifth", "Orchestra", Some(1975)).unwrap();
        for id in ids {
            lib.connection().execute(
                "INSERT INTO tracks(id, source_id, external_id, title, album_id, track_number, added_at) VALUES(?1, ?2, ?3, 'Track', ?4, ?1, 1)",
                params![id, source, format!("/m/{id}.flac"), album],
            ).unwrap();
        }
        album
    }

    #[test]
    fn a_work_read_again_takes_the_title_its_file_says_now() {
        let lib = Library::in_memory().unwrap();
        let album = one_track_album(&lib, &[1, 2]);
        let mut tags = Tags {
            work: Some("Symphony no.5".into()),
            movement: Some("Allegro con brio".into()),
            composers: vec!["Ludwig van Beethoven".into()],
            musicbrainz_work_id: Some("33333333-3333-3333-3333-333333333333".into()),
            musicbrainz_recording_work_id: Some("44444444-4444-4444-4444-444444444444".into()),
            ..Default::default()
        };
        lib.save_track_classical_records(1, Some(album), &tags, "tag").unwrap();
        tags.work = Some("Symphony No. 5 in C minor, Op. 67".into());
        tags.movement = Some("I. Allegro con brio".into());
        lib.save_track_classical_records(1, Some(album), &tags, "tag").unwrap();
        let titles = |lib: &Library| -> (String, String) {
            lib.connection().query_row(
                "SELECT r.title, p.title FROM track_works tw JOIN works r ON r.id = tw.root_work_id JOIN works p ON p.id = tw.part_work_id WHERE tw.track_id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            ).unwrap()
        };
        assert_eq!(titles(&lib), ("Symphony No. 5 in C minor, Op. 67".to_string(), "I. Allegro con brio".to_string()));
        assert_eq!(lib.compositions("", "", 0).unwrap().0[0].title, "Symphony No. 5 in C minor, Op. 67");

        // A file that names the part only by its id leaves the part's title alone.
        tags.movement = None;
        lib.save_track_classical_records(2, Some(album), &tags, "tag").unwrap();
        assert_eq!(titles(&lib).1, "I. Allegro con brio");
    }

    #[test]
    fn a_recording_of_the_whole_work_makes_no_work_its_own_parent() {
        let lib = Library::in_memory().unwrap();
        let album = one_track_album(&lib, &[1]);
        let tags = Tags {
            work: Some("Bolero".into()),
            composers: vec!["Maurice Ravel".into()],
            musicbrainz_work_id: Some("55555555-5555-5555-5555-555555555555".into()),
            musicbrainz_recording_work_id: Some("55555555-5555-5555-5555-555555555555".into()),
            ..Default::default()
        };
        lib.save_track_classical_records(1, Some(album), &tags, "tag").unwrap();
        lib.save_track_classical_records(1, Some(album), &tags, "tag").unwrap();
        let own: i64 = lib.connection().query_row("SELECT count(*) FROM works WHERE parent_work_id = id", [], |r| r.get(0)).unwrap();
        assert_eq!(own, 0);
    }

    #[test]
    fn composers_an_earlier_build_left_unlinked_go_with_their_spellings() {
        let lib = Library::in_memory().unwrap();
        one_track_album(&lib, &[1]);
        lib.set_track_composers(1, &["Erik Satie".into()]).unwrap();
        lib.connection().execute_batch(
            "INSERT INTO composers(id, name) VALUES(900, 'Left Behind');
             INSERT INTO composer_aliases(alias_folded, composer_id) VALUES('left behind', 900);",
        ).unwrap();
        assert_eq!(lib.forget_unlinked_composers().unwrap(), 1);
        let names: Vec<String> = lib.connection().prepare("SELECT name FROM composers").unwrap()
            .query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(names, ["Erik Satie"]);
        let spellings: i64 = lib.connection().query_row("SELECT count(*) FROM composer_aliases WHERE composer_id = 900", [], |r| r.get(0)).unwrap();
        assert_eq!(spellings, 0);
    }

    #[test]
    fn a_composer_only_an_album_names_is_kept() {
        let lib = Library::in_memory().unwrap();
        let album = one_track_album(&lib, &[1]);
        let tags = Tags {
            work: Some("Requiem".into()),
            composers: vec!["Gabriel Faure".into()],
            album_composers: vec!["Maurice Durufle".into()],
            ..Default::default()
        };
        lib.save_track_classical_records(1, Some(album), &tags, "tag").unwrap();
        assert_eq!(lib.forget_unlinked_composers().unwrap(), 0);
        let kept: i64 = lib.connection().query_row("SELECT count(*) FROM composers WHERE name = 'Maurice Durufle'", [], |r| r.get(0)).unwrap();
        assert_eq!(kept, 1);
    }

    #[test]
    fn a_work_is_never_filed_under_itself() {
        let lib = Library::in_memory().unwrap();
        let id = store_work(lib.connection(), "Bolero", true, "bolero", None, None, 0, None, None).unwrap();
        store_work(lib.connection(), "Bolero", true, "bolero", None, Some(id), 0, None, None).unwrap();
        let parent: Option<i64> = lib.connection().query_row("SELECT parent_work_id FROM works WHERE id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(parent, None);
    }
}
