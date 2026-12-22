//! Missing album metadata must not hide a track from any track surface.
use super::{Filter, Library, TrackOrder};
use super::query::{Field, Node, Values};
use rusqlite::params;

fn library() -> Library {
    let lib = Library::in_memory().unwrap();
    let local = lib.source_id("local", "default").unwrap();
    let other = lib.source_id("server", "hidden").unwrap();
    lib.connection().execute("UPDATE sources SET enabled=0 WHERE id=?1", [other]).unwrap();
    lib.connection().execute("INSERT INTO albums(id,title,album_artist,year) VALUES(1,'Record','Band',2001)", []).unwrap();
    for (id, album, artist, year, present, reachable, source) in [
        (1, Some(1), "Band", 2001, 1, 1, local),
        (2, None, "Solo", 1997, 1, 1, local),
        (3, None, "Solo", 1997, 1, 0, local),
        (4, None, "Gone", 1996, 0, 1, local),
        (5, None, "Hidden", 1998, 1, 1, other),
    ] {
        lib.connection().execute("INSERT INTO tracks(id,source_id,external_id,title,artist,album_id,release_year,present,reachable,duration_ms,added_at,bit_depth,sample_rate_hz)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,1000,1,16,44100)",
            params![id, source, format!("/music/{id}.flac"), format!("Song {id}"), artist, album, year, present, reachable]).unwrap();
        lib.set_track_genres(id, &["Jazz".into()]).unwrap();
        lib.set_track_composers(id, &["Writer".into()]).unwrap();
    }
    lib.rebuild_composers().unwrap();
    lib
}

#[test]
fn albumless_tracks_keep_ids_rows_paths_availability_and_real_album_totals() {
    let lib = library();
    for grouped in [false, true] {
        lib.set_group_album_versions(grouped).unwrap();
        let all = lib.grouped_snapshot(&Filter::default(), TrackOrder::Title).unwrap();
        assert_eq!(all.ids, [1, 2, 3]);
        assert_eq!(all.album_ids, [1]);
        assert_eq!((all.totals.tracks, all.totals.albums, all.totals.duration_ms), (3, 1, 3000));
        let loose = lib.grouped_snapshot(&Filter { albumless: true, ..Default::default() }, TrackOrder::Title).unwrap();
        assert_eq!(loose.ids, [2, 3]);
        assert_eq!(loose.totals.albums, 0);
        assert!(loose.album_ids.is_empty());
        let rows = lib.tracks_by_ids(&loose.ids).unwrap();
        assert!(rows.iter().all(|row| row.album_id.is_none() && row.album.is_empty()));
        assert_eq!(rows.iter().map(|row| row.available).collect::<Vec<_>>(), [true, false]);
        let paths: Vec<_> = rows.iter().map(|row| row.external_id.clone()).collect();
        assert_eq!(lib.tracks_by_paths(&paths).unwrap(), rows.into_iter().map(Some).collect::<Vec<_>>());
    }
    assert_eq!(lib.folder_children("/music").unwrap().1.iter().map(|row| row.id).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(lib.find("Song", 20).unwrap().tracks.len(), 3);
    assert_eq!(lib.find("Writer", 20).unwrap().tracks.len(), 3);
}

#[test]
fn loose_tracks_contribute_to_columns_refine_and_split_artist_credits() {
    let lib = library();
    let loose = Filter { albumless: true, ..Default::default() };
    assert_eq!(lib.facet_years_matching(&loose).unwrap().iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["1997"]);
    assert_eq!(lib.facet_artists(&loose).unwrap().iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["Solo"]);
    assert!(lib.facet_albums(&loose).unwrap().is_empty());
    for filter in [
        Filter { artist: Some("Solo".into()), year: Some(1997), ..loose.clone() },
        Filter { queries: ["1997".into(), "Jazz".into(), "".into(), "Writer".into(), "".into(), "Solo".into(), "".into(), "".into(), "".into(), "".into()], ..loose.clone() },
        Filter { formats: vec!["flac".into()], qualities: vec!["lossless".into()], ..loose.clone() },
    ] {
        assert_eq!(lib.browse_ids(&filter, TrackOrder::Title).unwrap().ids, [2, 3]);
        assert_eq!(lib.query_count(&filter).unwrap(), 2);
    }
    for text in ["artist:Solo year:1997", "title:Song", "quality:cd", "genre:Jazz composer:Writer", "-album:Record"] {
        let query = super::query::parse(text).unwrap();
        let filter = Filter { query: Some(query), ..loose.clone() };
        assert_eq!(lib.query_count(&filter).unwrap(), 2, "{text}");
        assert_eq!(lib.browse_ids(&filter, TrackOrder::Title).unwrap().ids, [2, 3], "{text}");
        assert_eq!(lib.query_counts(&[&filter]).unwrap(), [2]);
    }
    let (baseline, artists) = lib.query_facet_counts(&loose, None, Field::Artist, "so").unwrap();
    assert_eq!(baseline, 0);
    assert_eq!(artists, [("Solo".into(), 2)]);
    assert!(lib.query_vocabulary().unwrap().iter().find(|(f, _)| *f == Field::Artist).unwrap().1.contains(&"Solo".into()));
    lib.connection().execute("UPDATE tracks SET artist='Alpha & Beta' WHERE id=2", []).unwrap();
    lib.state_credit("Alpha & Beta", &["Alpha".into(), "Beta".into()]).unwrap();
    let filter = Filter { query: Some(Node::Is(Field::Artist, Values::Any(vec!["Beta".into()]))), ..loose };
    assert_eq!(lib.browse_ids(&filter, TrackOrder::Title).unwrap().ids, [2]);
    assert_eq!(lib.query_facet_counts(&filter, None, Field::Artist, "beta").unwrap().1, [("Beta".into(), 1)]);
}

#[test]
fn keyed_order_matches_sql_with_missing_records_and_each_group() {
    let lib = library();
    for group in ["", "album", "artist", "year", "decade", "genre", "composer", "name"] {
        for order in [TrackOrder::Artist, TrackOrder::ArtistDescending, TrackOrder::Year, TrackOrder::YearDescending, TrackOrder::Album, TrackOrder::Title] {
            let filter = Filter { grouped_by: group.into(), ..Default::default() };
            let (snapshot, keys) = lib.keyed_snapshot(&filter, order).unwrap();
            assert_eq!(snapshot.ids.len(), 3);
            assert!(keys.windows(2).all(|pair| !order.compare(group, &pair[0], &pair[1]).is_gt()), "{group} {order:?}");
        }
    }
}

/// Records credited to four artists and a guest, loose tracks by name, by a
/// credit split into two parts and with `_` and `%` in their names, some
/// gone and some on a source turned off.
fn credited() -> Library {
    let lib = Library::in_memory().unwrap();
    let db = lib.connection();
    let local = lib.source_id("local", "default").unwrap();
    let off = lib.source_id("server", "off").unwrap();
    db.execute("UPDATE sources SET enabled = 0 WHERE id = ?1", [off]).unwrap();
    db.execute_batch("INSERT INTO credit_parts(credit,position,name,origin) VALUES
        ('Duo X & Duo Y',0,'Duo X','stated'), ('Duo X & Duo Y',1,'Duo Y','stated')").unwrap();
    for id in 1..=12_i64 {
        db.execute("INSERT INTO albums(id,title,album_artist,year) VALUES(?1,?2,?3,2000)",
            params![id, format!("Record {id}"), format!("Artist {}", id % 4)]).unwrap();
        db.execute("INSERT INTO album_artist_rollup(album_id,artist,tracks) VALUES(?1,?2,1)", params![id, format!("Artist {}", id % 4)]).unwrap();
    }
    db.execute("INSERT INTO album_artist_rollup(album_id,artist,tracks) VALUES(5,'Guest',1)", []).unwrap();
    for id in 1..=120_i64 {
        let album = (id % 3 != 0).then_some(1 + id % 12);
        let artist = ["Artist 1", "artist 2", "Guest", "Solo", "", "Duo X & Duo Y", "Under_score", "100% Pure"][(id % 8) as usize];
        let source = if id % 11 == 0 { off } else { local };
        db.execute("INSERT INTO tracks(id,source_id,external_id,title,artist,album_id,present,duration_ms,added_at)
            VALUES(?1,?2,?3,?4,?5,?6,?7,1000,1)",
            params![id, source, format!("/music/{id}.flac"), format!("Song {id}"), artist, album, i64::from(id % 7 != 0)]).unwrap();
    }
    lib
}

/// Choosing artists picks the tracks the `OR` between a record's credits and
/// a loose track's artist picked, by name in any case, by more names than
/// are read by id, and by a header search with `_` and `%` in it.
#[test]
fn choosing_artists_picks_the_tracks_the_or_over_records_and_loose_tracks_picked() {
    let lib = credited();
    let db = lib.connection();
    let ids = |sql: &str, args: Vec<Box<dyn rusqlite::ToSql>>| -> Vec<i64> {
        let mut stmt = db.prepare(sql).unwrap();
        let rows = stmt.query_map(rusqlite::params_from_iter(args.iter()), |r| r.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    };
    let before = |suffix: &str| format!("(a.id IN (SELECT album_id FROM album_artist_rollup WHERE artist {suffix})
        OR t.id IN (SELECT track_id FROM ({}) WHERE artist {suffix}))", super::albumless::ARTISTS);
    let from = "SELECT t.id FROM tracks t LEFT JOIN albums a ON a.id = t.album_id
        WHERE t.present = 1 AND t.source_id IN (SELECT id FROM sources WHERE enabled = 1)";
    let mut cases = Vec::new();
    for names in [vec!["Artist 1"], vec!["ARTIST 2", "guest"], vec!["Solo"], vec!["Nobody"], vec!["duo y"],
                  vec!["Artist 0", "Artist 1", "artist 2", "Artist 3", "Guest", "Duo X"]] {
        let filter = Filter { artists: names.iter().map(|n| n.to_string()).collect(), ..Filter::default() };
        let marks = vec!["?"; names.len()].join(",");
        let args = || names.iter().chain(names.iter()).map(|n| Box::new(n.to_string()) as Box<dyn rusqlite::ToSql>).collect::<Vec<_>>();
        cases.push((filter, before(&format!("COLLATE NOCASE IN ({marks})")), args()));
    }
    for text in ["rtist", "a", "_", "0%", "duo"] {
        let mut typed = Filter::default();
        typed.queries[5] = text.into();
        let pattern = format!("%{}%", text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        cases.push((typed, before("LIKE ? ESCAPE '\\'"), vec![Box::new(pattern.clone()) as Box<dyn rusqlite::ToSql>, Box::new(pattern)]));
    }
    for (filter, condition, args) in cases {
        let (clause, now) = lib.browse_clause(&filter).unwrap();
        let chosen = ids(&format!("SELECT t.id FROM tracks t LEFT JOIN albums a ON a.id = t.album_id {clause} ORDER BY t.id"), now);
        let picked = ids(&format!("{from} AND {condition} ORDER BY t.id"), args);
        assert_eq!(chosen, picked, "{filter:?}");
        assert_eq!(chosen.is_empty(), filter.artists == ["Nobody"], "{filter:?}");
    }
}

/// A few names pick their tracks by id; more names, and a header search,
/// whose first letter matches most of a library, keep the `OR`, which walks
/// the tracks once. On a copy of a real library of 79,497 tracks, `a`
/// matched 26,171 tracks and took 74 ms by id and 34 ms walking. What each
/// form costs is held by `tests/scale.rs`.
#[test]
fn a_few_artists_are_read_by_id_and_a_search_walks_the_tracks_once() {
    let lib = Library::in_memory().unwrap();
    let names = |n: usize| Filter { artists: ["Artist 0", "Artist 1", "Artist 2", "Artist 3", "Guest"][..n].iter().map(|v| v.to_string()).collect(), ..Filter::default() };
    let mut typed = Filter::default();
    typed.queries[5] = "a".into();
    for (filter, by_id, walk) in [
        (names(1), true, String::new()), (names(4), true, String::new()),
        (names(5), false, super::albumless::artist_condition("COLLATE NOCASE IN (?,?,?,?,?)")),
        (typed, false, super::albumless::artist_condition("LIKE ? ESCAPE '\\'")),
    ] {
        let (clause, _) = lib.browse_clause(&filter).unwrap();
        assert_eq!(clause.contains("SELECT credited.id"), by_id, "{clause}");
        assert!(walk.is_empty() || clause.contains(&walk), "{clause}");
    }
}
