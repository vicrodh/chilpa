//! The years column of the Library screen.
//!
//! With nothing chosen it opens with the screen, on the window's thread, so
//! it reads records instead of tracks: a record's year is its own, and one
//! visible track is enough to count it. Tracks without a record count one by
//! one, under their own year. Walking fifty thousand tracks for the same
//! answer took 75 ms (`tests/scale.rs`). Any choice narrows tracks, and then
//! the column walks them under the other columns' conditions.

use super::browse::FACET_FROM;
use super::{FacetEntry, Filter, Library};
use rusqlite::params_from_iter;

const YEAR: &str = "CASE WHEN t.album_id IS NULL THEN t.release_year ELSE a.year END";

impl Library {
    /// The years the other choices leave, newest first, with the records and
    /// loose tracks of each.
    pub fn facet_years_matching(&self, filter: &Filter) -> rusqlite::Result<Vec<FacetEntry>> {
        // Grouping orders the tracks and hides none of them.
        let unfiltered = Filter { grouped_by: String::new(), ..filter.clone() } == Filter::default();
        let (sql, args) = if unfiltered {
            (unfiltered_years(self.blacklist_shown()?), Vec::new())
        } else {
            let (clause, args) = self.browse_clause(filter)?;
            (format!("SELECT {YEAR}, count(DISTINCT coalesce(a.id, -t.id)) {FACET_FROM} {clause}
                AND {YEAR} IS NOT NULL GROUP BY {YEAR} ORDER BY {YEAR} DESC"), args)
        };
        let mut stmt = self.db.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args.iter()), |r| {
            let year: i32 = r.get(0)?;
            Ok(FacetEntry { key: year.to_string(), label: year.to_string(),
                albums: r.get::<_, i64>(1)? as usize, year: Some(year), icon: String::new() })
        })?;
        rows.collect()
    }

    pub fn facet_years(&self) -> rusqlite::Result<Vec<FacetEntry>> {
        self.facet_years_matching(&Filter::default())
    }
}

/// The same conditions `browse::clause` puts on a track, once per record and
/// once per loose track. A record's tracks are looked up inside
/// `tracks_present_source_album` without reading their rows: joining
/// `sources` read each row for its source and took 34 ms on a library of
/// 80,000 tracks whose disabled sources held half the records.
fn unfiltered_years(shown: super::blacklist::Shown) -> String {
    format!("SELECT year, count(*) FROM (
        SELECT a.year AS year FROM albums a WHERE a.year IS NOT NULL
            AND EXISTS (SELECT 1 FROM tracks member WHERE member.present = 1
                        AND member.source_id IN (SELECT id FROM sources WHERE enabled = 1) AND member.album_id = a.id{})
        UNION ALL
        SELECT t.release_year FROM tracks t WHERE t.album_id IS NULL AND t.release_year IS NOT NULL
            AND t.present = 1 AND t.source_id IN (SELECT id FROM sources WHERE enabled = 1){})
        GROUP BY year ORDER BY year DESC", shown.track("member"), shown.track("t"))
}

#[cfg(test)]
mod tests {
    use super::super::{FacetEntry, Filter, Library};
    use super::{unfiltered_years, FACET_FROM, YEAR};
    use rusqlite::{params, params_from_iter};

    fn counted(entries: Vec<FacetEntry>) -> Vec<(i32, usize)> {
        entries.into_iter().map(|e| (e.year.unwrap(), e.albums)).collect()
    }

    /// The query this column ran before it read records, for every filter:
    /// the walk over tracks that the answers are held to.
    fn walked(lib: &Library, filter: &Filter) -> Vec<(i32, usize)> {
        let (clause, args) = lib.browse_clause(filter).unwrap();
        let sql = format!("SELECT {YEAR}, count(DISTINCT coalesce(a.id, -t.id)) {FACET_FROM} {clause}
            AND {YEAR} IS NOT NULL GROUP BY {YEAR} ORDER BY {YEAR} DESC");
        let mut stmt = lib.db.prepare(&sql).unwrap();
        let rows = stmt.query_map(params_from_iter(args.iter()), |r| Ok((r.get::<_, i32>(0)?, r.get::<_, i64>(1)? as usize)));
        rows.unwrap().map(Result::unwrap).collect()
    }

    /// Records with and without a year, tracks whose own year disagrees with
    /// their record's, loose tracks with and without one, three sources with
    /// one turned off, and tracks gone. Years of 0, stored as text and as a
    /// real, and a track whose record row is missing.
    fn mixed() -> Library {
        let lib = Library::in_memory().unwrap();
        let sources = [
            lib.source_id("local", "default").unwrap(),
            lib.source_id("server", "home").unwrap(),
            lib.source_id("server", "off").unwrap(),
        ];
        lib.db.execute("UPDATE sources SET enabled = 0 WHERE id = ?1", [sources[2]]).unwrap();
        for id in 1..=40_i64 {
            let year = (id % 7 != 0).then_some(1990 + id % 9);
            lib.db.execute("INSERT INTO albums (id, title, album_artist, year) VALUES (?1, ?2, 'Band', ?3)",
                params![id, format!("Record {id}"), year]).unwrap();
        }
        lib.db.execute_batch("INSERT INTO albums (id, title, album_artist, year) VALUES
            (41, 'Record 41', 'Band', 0), (42, 'Record 42', 'Band', '1995'), (43, 'Record 43', 'Band', 2000.0)").unwrap();
        // A fixed sequence stands in for a random one, so a failure repeats.
        let mut state: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = |n: u64| { state ^= state << 13; state ^= state >> 7; state ^= state << 17; state % n };
        for id in 1..=600_i64 {
            let album = (next(10) > 2).then(|| 1 + next(43) as i64);
            let year = (next(4) != 0).then(|| 1985 + next(12) as i64);
            let present = i64::from(next(8) != 0);
            let source = sources[next(3) as usize];
            lib.db.execute("INSERT INTO tracks (id, source_id, external_id, title, artist, album_id, release_year,
                                                present, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, 'Band', ?5, ?6, ?7, 1000, ?1)",
                params![id, source, format!("/music/{id}.flac"), format!("Song {id}"), album, year, present]).unwrap();
        }
        let local = sources[0];
        lib.db.execute_batch(&format!("PRAGMA foreign_keys = OFF;
            INSERT INTO tracks (id, source_id, external_id, title, album_id, release_year, duration_ms, added_at) VALUES
                (601, {local}, '/music/601.flac', 'Song 601', 999, 1990, 1000, 601),
                (602, {local}, '/music/602.flac', 'Song 602', NULL, 0, 1000, 602),
                (603, {local}, '/music/603.flac', 'Song 603', NULL, '1993', 1000, 603);
            PRAGMA foreign_keys = ON;")).unwrap();
        lib
    }

    fn filters() -> Vec<Filter> {
        vec![
            Filter::default(),
            Filter { grouped_by: "year".into(), ..Filter::default() },
            Filter { excluded_sources: vec!["nowhere:none".into()], ..Filter::default() },
            Filter { excluded_sources: vec!["server:home".into()], ..Filter::default() },
            Filter { albumless: true, ..Filter::default() },
            Filter { years: vec![1990, 1993], ..Filter::default() },
            Filter { album: Some(3), ..Filter::default() },
            Filter { text: "Song 1".into(), ..Filter::default() },
        ]
    }

    #[test]
    fn every_filter_counts_what_the_walk_over_tracks_counts() {
        let lib = mixed();
        let unfiltered = walked(&lib, &Filter::default());
        assert!(unfiltered.len() > 5 && unfiltered.iter().any(|(_, n)| *n > 1), "the data reaches the cases: {unfiltered:?}");
        let check = |lib: &Library, when: &str| {
            for filter in filters() {
                assert_eq!(counted(lib.facet_years_matching(&filter).unwrap()), walked(lib, &filter), "{when}: {filter:?}");
            }
        };
        check(&lib, "nothing hidden");
        // Prepared extra candidates narrow nothing when nothing extra is chosen.
        lib.with_browse_candidates(&Filter::default(), || check(&lib, "with candidates")).unwrap();
        lib.db.execute_batch("INSERT INTO blacklist_hidden_tracks (track_id) SELECT id FROM tracks WHERE id % 5 = 0").unwrap();
        check(&lib, "a fifth hidden");
        lib.db.execute_batch("INSERT OR IGNORE INTO blacklist_hidden_tracks (track_id) SELECT id FROM tracks WHERE album_id = 2").unwrap();
        check(&lib, "a record hidden whole");
    }

    #[test]
    fn a_record_counts_once_under_its_own_year_and_a_loose_track_under_its_own() {
        let lib = Library::in_memory().unwrap();
        let local = lib.source_id("local", "default").unwrap();
        let off = lib.source_id("server", "off").unwrap();
        lib.db.execute("UPDATE sources SET enabled = 0 WHERE id = ?1", [off]).unwrap();
        for (id, year) in [(1, Some(2001)), (2, Some(2001)), (3, Some(2001)), (4, Some(2001)), (5, None), (6, Some(2001)), (7, Some(1999))] {
            lib.db.execute("INSERT INTO albums (id, title, album_artist, year) VALUES (?1, ?2, 'Band', ?3)",
                params![id, format!("Record {id}"), year]).unwrap();
        }
        // Record 1 keeps one of its two tracks once 2 is hidden, record 2 is
        // hidden whole, 3 is gone, 4 is on a source turned off and 5 has no
        // year: its track's own year does not count.
        for (id, album, year, present, source) in [
            (1, Some(1), None, 1, local), (2, Some(1), None, 1, local), (3, Some(2), None, 1, local),
            (4, Some(3), None, 0, local), (5, Some(4), None, 1, off), (6, Some(5), Some(1990), 1, local),
            (7, Some(6), None, 1, local), (8, Some(7), None, 1, local),
            (9, None, Some(1999), 1, local), (11, None, Some(2001), 1, local), (12, None, None, 1, local),
            (13, None, Some(1980), 0, local), (14, None, Some(1981), 1, off), (15, None, Some(1982), 1, local),
        ] {
            lib.db.execute("INSERT INTO tracks (id, source_id, external_id, title, album_id, release_year, present,
                                                duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1000, ?1)",
                params![id, source, format!("/music/{id}.flac"), format!("Song {id}"), album, year, present]).unwrap();
        }
        assert_eq!(counted(lib.facet_years().unwrap()), [(2001, 4), (1999, 2), (1982, 1)]);
        lib.db.execute_batch("INSERT INTO blacklist_hidden_tracks (track_id) VALUES (2), (3), (15)").unwrap();
        assert_eq!(counted(lib.facet_years().unwrap()), [(2001, 3), (1999, 2)]);
    }

    /// Choosing years picks the tracks the record's year, or a loose track's
    /// own, picked when the filter was a CASE over both.
    #[test]
    fn choosing_years_picks_the_tracks_the_case_over_both_picked() {
        let lib = mixed();
        let ids = |sql: &str, args: Vec<Box<dyn rusqlite::ToSql>>| -> Vec<i64> {
            let mut stmt = lib.db.prepare(sql).unwrap();
            let rows = stmt.query_map(params_from_iter(args.iter()), |r| r.get(0)).unwrap();
            rows.map(Result::unwrap).collect()
        };
        for years in [vec![1990], vec![0], vec![1985, 1991, 1995, 2000], vec![2030],
                      vec![1990, 1991, 1992, 1993, 1994, 1995], (1985..=1999).collect()] {
            let filter = Filter { years: years.clone(), ..Filter::default() };
            let (clause, args) = lib.browse_clause(&filter).unwrap();
            let chosen = ids(&format!("SELECT t.id {FACET_FROM} {clause} ORDER BY t.id"), args);
            let marks = vec!["?"; years.len()].join(",");
            let before = ids(&format!("SELECT t.id {FACET_FROM} WHERE t.present = 1 AND t.source_id IN (SELECT id FROM sources WHERE enabled = 1)
                AND {YEAR} IN ({marks}) ORDER BY t.id"), years.iter().map(|y| Box::new(*y) as Box<dyn rusqlite::ToSql>).collect());
            assert_eq!(chosen, before, "{years:?}");
            assert_eq!(chosen.is_empty(), years == [2030], "{years:?}");
        }
    }

    /// The column with nothing chosen reads records and loose tracks by an
    /// index, and a record's tracks from the index alone, hidden tracks or
    /// not; the walk it replaces scanned `tracks`.
    #[test]
    fn the_unfiltered_column_reads_tracks_only_by_an_index() {
        let lib = mixed();
        lib.db.execute_batch("ANALYZE").unwrap();
        for shown in [lib.blacklist_shown().unwrap(), super::super::blacklist::Shown { tracks: true, ..Default::default() }] {
            let mut stmt = lib.db.prepare(&format!("EXPLAIN QUERY PLAN {}", unfiltered_years(shown))).unwrap();
            let plan: Vec<String> = stmt.query_map([], |r| r.get(3)).unwrap().map(Result::unwrap).collect();
            for line in &plan {
                assert!(!(line.starts_with("SCAN t") || line.starts_with("SCAN member")), "a walk over tracks: {plan:?}");
            }
            assert!(plan.iter().any(|line| line.starts_with("SEARCH member") && line.contains("USING COVERING INDEX")), "{plan:?}");
            // Loose tracks come from an index on tracks, not from rowids handed in.
            assert!(plan.iter().any(|line| line.starts_with("SEARCH t USING INDEX") || line.starts_with("SEARCH t USING COVERING INDEX")),
                "loose tracks are not read through an index: {plan:?}");
        }
    }

    /// A few years pick their tracks by id; more keep the CASE over both
    /// years, which walks the tracks once and costs less when the ids would
    /// be a large part of the library: on a copy of a real library of 79,497
    /// tracks, 36 years (27,707 tracks) took 75 ms by id and 25 ms walking.
    /// What each form costs is held by `tests/scale.rs`; a plan on a few
    /// hundred tracks does not say which one the planner takes on a library.
    #[test]
    fn a_few_years_are_read_by_id_and_more_walk_the_tracks_once() {
        let walk = "CASE WHEN t.album_id IS NULL THEN t.release_year ELSE a.year END IN (";
        for (years, by_id) in [(vec![1990], true), ((1990..1994).collect::<Vec<i32>>(), true),
                               ((1990..1995).collect(), false), ((1985..2021).collect(), false)] {
            let (clause, args) = super::super::browse::clause(&Filter { years: years.clone(), ..Filter::default() }, Default::default());
            assert_eq!((clause.contains("SELECT dated.id"), clause.contains(walk)), (by_id, !by_id), "{years:?}: {clause}");
            assert_eq!(args.len(), years.len() * if by_id { 2 } else { 1 }, "{years:?}");
        }
    }
}
