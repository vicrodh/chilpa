//! Persistence for 3-level works, structured recording credits, and album
//! composer rollups (schema V66). Who a composer credit names is
//! `composer_identity`'s.

use super::Library;
use super::composer_identity::{replace_album_credits, replace_track_credits};
use crate::classical::canonical_composer_key;
use crate::store::query::fold;
use chilpa_tags::Tags;
use rusqlite::{params, OptionalExtension};
use serde_json::json;
use std::collections::HashSet;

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
    /// Persists the composer credits, 3-level works, work credits and
    /// recording credits of a track read from local tags or sidecar
    /// overrides, and a record's own composers when the file names them. Who
    /// the composers are follows at the next `settle_composers`.
    pub fn save_track_classical_records(
        &self,
        track_id: i64,
        album_id: Option<i64>,
        tags: &Tags,
        source: &str,
    ) -> rusqlite::Result<()> {
        let tx = self.own_transaction()?;
        let raw_names = super::split_composers(&tags.composers);
        let real_composers: Vec<(String, Option<&str>, Option<&str>)> = raw_names
            .iter()
            .enumerate()
            .filter(|(_, name)| !crate::classical::is_placeholder_composer(name))
            .map(|(ordering, name)| {
                let mbid = if tags.musicbrainz_composer_ids.len() == raw_names.len() {
                    tags.musicbrainz_composer_ids.get(ordering).map(String::as_str)
                } else {
                    None
                };
                let sort_name = if tags.composer_sort.len() == raw_names.len() {
                    tags.composer_sort.get(ordering).map(String::as_str)
                } else {
                    None
                };
                (name.clone(), mbid, sort_name)
            })
            .collect();
        let split_names: Vec<String> = real_composers.iter().map(|(name, _, _)| name.clone()).collect();
        replace_track_credits(&tx, track_id, &tags.composers, &tags.musicbrainz_composer_ids, &tags.composer_sort, source)?;

        // Replace existing work/credit rows from tags or sidecars.
        clear_classical_rows(&tx, track_id)?;

        if let Some(root_title) = tags
            .work
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !crate::work_titles::suppress_track_work(tags.title.as_deref().unwrap_or(""), s, &raw_names))
        {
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
            for (ordering, (name, mbid, sort_name)) in real_composers.iter().enumerate() {
                let person_key = canonical_composer_key(name);
                if person_key.is_empty() {
                    continue;
                }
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

        // A record's own composers, when this file names them; a file that
        // names none leaves what another file of the record named.
        if let Some(aid) = album_id.filter(|_| !tags.album_composers.is_empty()) {
            replace_album_credits(&tx, aid, &tags.album_composers, source)?;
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

}

fn clear_classical_rows(conn: &rusqlite::Connection, track_id: i64) -> rusqlite::Result<()> {
    conn.prepare_cached("DELETE FROM track_works WHERE track_id = ?1")?.execute(params![track_id])?;
    conn.prepare_cached("DELETE FROM track_credits WHERE track_id = ?1")?.execute(params![track_id])?;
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
        lib.rebuild_composers().unwrap();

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
        lib.rebuild_composers().unwrap();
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
        lib.rebuild_composers().unwrap();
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

    #[test]
    fn placeholder_composers_and_applause_works_are_excluded_locally() {
        let lib = Library::in_memory().unwrap();
        let source = lib.source_id("local", "default").unwrap();
        let album = lib.source_edition(source, "live", "Mahler: Symphony No. 6 (Live)", "Orchestra", Some(2004)).unwrap();
        for (id, title) in [
            (1, "Symphony No. 6 in A minor: I. Allegro energico"),
            (2, "Applause (Live From Philharmonie, Berlin 2005)"),
            (3, "Applause"),
            (4, "Prelude"),
            (5, "Interlude"),
        ] {
            lib.connection().execute(
                "INSERT INTO tracks(id, source_id, external_id, title, album_id, track_number, added_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?1, 1)",
                params![id, source, format!("/m/{id}.flac"), title, album],
            ).unwrap();
        }
        lib.save_track_classical_records(1, Some(album), &Tags {
            title: Some("Symphony No. 6 in A minor: I. Allegro energico".into()),
            work: Some("Symphony No. 6 in A minor".into()),
            composers: vec!["Gustav Mahler".into()],
            ..Default::default()
        }, "tag").unwrap();
        lib.save_track_classical_records(2, Some(album), &Tags {
            title: Some("Applause (Live From Philharmonie, Berlin 2005)".into()),
            work: Some("Non-Royalty Bearing: Applause".into()),
            composers: vec!["Non-applicable".into()],
            ..Default::default()
        }, "tag").unwrap();
        lib.save_track_classical_records(3, Some(album), &Tags {
            title: Some("Applause".into()),
            work: Some("コウキョウキョクダイ６バン".into()),
            composers: vec!["Not Applicable".into()],
            ..Default::default()
        }, "tag").unwrap();
        lib.save_track_classical_records(4, Some(album), &Tags {
            title: Some("Prelude".into()),
            work: Some("Non-Royalty Bearing: Applause".into()),
            composers: vec!["N/A".into()],
            ..Default::default()
        }, "tag").unwrap();
        lib.save_track_classical_records(5, Some(album), &Tags {
            title: Some("Interlude".into()),
            composers: vec!["Various Composers".into()],
            ..Default::default()
        }, "tag").unwrap();
        lib.connection().execute(
            "UPDATE tracks SET work = 'Non-Royalty Bearing: Applause' WHERE id = 2",
            [],
        ).unwrap();
        lib.connection().execute(
            "UPDATE tracks SET work = 'コウキョウキョクダイ６バン' WHERE id = 3",
            [],
        ).unwrap();
        lib.rebuild_composers().unwrap();

        let composers: Vec<String> = lib.connection().prepare("SELECT name FROM composers ORDER BY name").unwrap()
            .query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(composers, ["Gustav Mahler"]);
        let album_composers: Vec<String> = lib.connection().prepare(
            "SELECT c.name FROM album_composers ac JOIN composers c ON c.id = ac.composer_id WHERE ac.album_id = ?1",
        ).unwrap().query_map([album], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(album_composers, ["Gustav Mahler"]);
        let works = lib.compositions("", "", 0).unwrap().0;
        assert_eq!(works.iter().map(|work| work.title.as_str()).collect::<Vec<_>>(), ["Symphony No. 6 in A minor"]);
    }
}
