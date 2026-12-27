//! What a shuffle reads of the tracks it orders: who plays each and the
//! work it is a movement of. A `BrowseTrack` carries a cover, plays and
//! formats a shuffle never looks at. The addresses are found by
//! `tracks_external_id` (schema V71), whatever the statistics and the
//! number of sources.

use std::collections::HashMap;

use rusqlite::params_from_iter;

use crate::store::Library;

/// One track as a shuffle weighs it. Each field reads as the field of the
/// same name of `BrowseTrack`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShuffleTrack {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album_id: Option<i64>,
    /// Who wrote it, joined with commas; empty when nobody is named.
    pub composers: String,
    pub work: Option<String>,
    pub duration_ms: u64,
    pub explicit: Option<bool>,
}

/// The columns, as `browse.rs` `ROW` reads them, followed by the list of
/// addresses asked for.
const SHUFFLE_ROW: &str = "SELECT t.external_id, t.id, t.title, t.artist, t.album_id,
        (SELECT group_concat(c.name, ', ') FROM track_composers tc JOIN composers c ON c.id = tc.composer_id WHERE tc.track_id = t.id),
        coalesce(nullif((SELECT rw.title FROM track_works tw JOIN works rw ON rw.id = tw.root_work_id WHERE tw.track_id = t.id AND tw.ordinal = 0), ''), t.work),
        t.duration_ms, t.explicit
    FROM tracks t
    WHERE t.external_id IN";

const BATCH: usize = 500;

impl Library {
    /// What a shuffle weighs of each of `paths`, in their order: `None` for
    /// what the library does not hold. Two sources holding the same address
    /// give the newer track.
    pub fn shuffle_tracks_by_paths(&self, paths: &[String]) -> rusqlite::Result<Vec<Option<ShuffleTrack>>> {
        let mut found: HashMap<String, ShuffleTrack> = HashMap::with_capacity(paths.len());
        for chunk in paths.chunks(BATCH) {
            let marks = vec!["?"; chunk.len()].join(",");
            let mut stmt = self.db.prepare_cached(&format!("{SHUFFLE_ROW} ({marks})"))?;
            let rows = stmt.query_map(params_from_iter(chunk.iter()), |r| {
                Ok((r.get::<_, String>(0)?, ShuffleTrack {
                    id: r.get(1)?,
                    title: r.get(2)?,
                    artist: r.get(3)?,
                    album_id: r.get(4)?,
                    composers: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                    work: r.get(6)?,
                    duration_ms: r.get::<_, i64>(7)? as u64,
                    explicit: r.get(8)?,
                }))
            })?;
            for row in rows {
                let (path, track) = row?;
                match found.get(&path) {
                    Some(held) if held.id > track.id => {}
                    _ => {
                        found.insert(path, track);
                    }
                }
            }
        }
        Ok(paths.iter().map(|path| found.get(path).cloned()).collect())
    }
}

#[cfg(test)]
mod tests {
    use crate::store::fixtures::sample_library;

    #[test]
    fn a_shuffle_reads_what_a_browse_row_says_of_the_same_tracks() {
        let lib = sample_library();
        lib.set_track_composers(1, &["Ludwig van Beethoven".into(), "Anonymous".into()]).unwrap();
        lib.set_track_composers(3, &["Ludwig van Beethoven".into()]).unwrap();
        lib.settle_composers().unwrap();
        lib.db.execute_batch(
            "UPDATE tracks SET artist = 'Creedence', title = 'Symphony No. 5: I. Allegro con brio', work = 'Tagged work' WHERE id = 1;
             UPDATE tracks SET artist = 'Tull', work = '  ', explicit = 1 WHERE id = 2;
             UPDATE tracks SET work = 'Tag under the stored work' WHERE id = 3;
             INSERT INTO works (id, title, sort_title, work_key) VALUES (7, 'Symphony No. 5', 'Symphony No. 5', 'k7');
             INSERT INTO track_works (track_id, root_work_id, source, ordinal) VALUES (3, 7, 'tag', 0);",
        ).unwrap();
        let paths: Vec<String> = ["/Cosmo.flac", "/nowhere.flac", "/Bayou.flac", "/Aqualung.flac"].map(String::from).to_vec();

        let light = lib.shuffle_tracks_by_paths(&paths).unwrap();
        let full = lib.tracks_by_paths(&paths).unwrap();
        assert_eq!(light.len(), paths.len());
        assert_eq!(light[1], None, "what the library does not hold");
        for (light, full) in light.iter().zip(&full) {
            let full = full.as_ref().map(|t| super::ShuffleTrack {
                id: t.id,
                title: t.title.clone(),
                artist: t.artist.clone(),
                album_id: t.album_id,
                composers: t.composers.clone(),
                work: t.work.clone(),
                duration_ms: t.duration_ms,
                explicit: t.explicit,
            });
            assert_eq!(light, &full);
        }
        assert!(light[0].as_ref().unwrap().duration_ms > 0);
        assert_eq!(light[0].as_ref().unwrap().work.as_deref(), Some("Symphony No. 5"), "the stored work over the tag");
        assert_eq!(light[2].as_ref().unwrap().composers.split(", ").count(), 2);
        assert!(lib.shuffle_tracks_by_paths(&[]).unwrap().is_empty());
    }

    #[test]
    fn more_tracks_than_one_batch_come_back_in_the_order_asked() {
        let lib = sample_library();
        let source = lib.source_id("local", "default").unwrap();
        for n in 0..1_200 {
            lib.db.execute(
                "INSERT INTO tracks (source_id, external_id, title, artist, added_at) VALUES (?1, ?2, 'T', ?3, 1)",
                rusqlite::params![source, format!("/many/{n}.flac"), format!("A{n}")],
            ).unwrap();
        }
        let paths: Vec<String> = (0..1_200).rev().map(|n| format!("/many/{n}.flac")).collect();
        let got = lib.shuffle_tracks_by_paths(&paths).unwrap();
        let artists: Vec<String> = got.into_iter().map(|t| t.unwrap().artist).collect();
        assert_eq!(artists, (0..1_200).rev().map(|n| format!("A{n}")).collect::<Vec<_>>());
    }

    #[test]
    fn an_address_two_sources_hold_reads_as_the_track_with_the_higher_id() {
        let lib = crate::store::Library::in_memory().unwrap();
        let (first, second) = (lib.source_id("local", "default").unwrap(), lib.source_id("server-a", "one").unwrap());
        lib.db.execute_batch(&format!(
            "INSERT INTO tracks (id, source_id, external_id, title, artist, added_at) VALUES (9, {second}, '/same.flac', 'T', 'Higher', 1);
             INSERT INTO tracks (id, source_id, external_id, title, artist, added_at) VALUES (4, {first}, '/same.flac', 'T', 'Lower', 1);"
        )).unwrap();
        let paths = vec!["/same.flac".to_string(), "/same.flac".to_string()];
        let got: Vec<(i64, String)> = lib.shuffle_tracks_by_paths(&paths).unwrap().into_iter().map(|t| t.map(|t| (t.id, t.artist)).unwrap()).collect();
        assert_eq!(got, [(9, "Higher".to_string()), (9, "Higher".to_string())], "the same track for each time it is asked");
    }

    /// How SQLite reaches `table` for one batch of addresses after `sql`.
    fn reach(lib: &crate::store::Library, sql: &str, table: &str) -> String {
        let marks = vec!["?"; super::BATCH].join(",");
        let mut stmt = lib.db.prepare(&format!("EXPLAIN QUERY PLAN {sql} ({marks})")).unwrap();
        let steps: Vec<String> = stmt
            .query_map(rusqlite::params_from_iter((0..super::BATCH).map(|n| format!("/many/{n}.flac"))), |r| r.get(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let (search, scan) = (format!("SEARCH {table} "), format!("SCAN {table}"));
        steps.into_iter()
            .find(|step| step.starts_with(&search) || step == &scan || step.starts_with(&format!("{scan} ")))
            .unwrap_or_default()
    }

    #[test]
    fn addresses_are_found_by_their_index_with_or_without_statistics_and_with_many_sources() {
        let lib = crate::store::Library::in_memory().unwrap();
        lib.db.execute_batch("BEGIN").unwrap();
        for s in 0..8 {
            let source = lib.source_id(if s == 0 { "local" } else { "server" }, &format!("instance-{s}")).unwrap();
            for n in 0..600 {
                lib.db.execute(
                    "INSERT INTO tracks (source_id, external_id, title, artist, added_at) VALUES (?1, ?2, 'T', 'A', 1)",
                    rusqlite::params![source, format!("/many/{s}/{n}.flac")],
                ).unwrap();
            }
        }
        lib.db.execute_batch("COMMIT").unwrap();
        let upgraded = format!("DROP INDEX tracks_external_id; ANALYZE; {}", crate::schema::track_addresses::MIGRATION_V71);
        let states: [(&str, &str); 3] = [
            ("no statistics", ""),
            ("analyzed", "ANALYZE;"),
            // Analyzed by a scan before the index existed, then upgraded.
            ("analyzed, then upgraded", &upgraded),
        ];
        for (state, prepare) in states {
            lib.db.execute_batch(prepare).unwrap();
            for (sql, table) in [(super::SHUFFLE_ROW, "t"), (crate::store::servers::UNPLAYABLE, "tracks")] {
                let step = reach(&lib, sql, table);
                assert!(step.starts_with("SEARCH ") && step.contains("tracks_external_id"), "{state}: {step:?}");
            }
        }
    }
}
