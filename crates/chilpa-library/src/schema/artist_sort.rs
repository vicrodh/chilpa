//! From 66 to 67: the artist sort tags the files carry (`ARTISTSORT` /
//! `ALBUMARTISTSORT`, `TSOP` / `TSO2`, `soar` / `soaa`), trimmed, and empty
//! when there is none.
//!
//! Only the tags are stored; the key without a leading article is worked
//! out when a list is ordered (`artist_sort::sql_expr`), so a library that
//! upgrades sorts The Beatles under B before any rescan, and a writer that
//! knows nothing of sort tags leaves an empty one that falls back to the name.
//!
//! Every file was read before without its sort tags, and any of them may
//! carry one: the next scan reads again every scanned file, as V33 did.
//!
//! `albums_artist_sort_year_title` is `albums_artist_year_title` for the
//! album grid's new order: without it a page of the grid sorts every album.
//! `tracks_artist_sort` holds only the tracks that carry a tag, for reading
//! an artist's tag by name.

pub(super) const MIGRATION_V67: &str = r#"
ALTER TABLE albums ADD COLUMN album_artist_sort TEXT NOT NULL DEFAULT '';
ALTER TABLE tracks ADD COLUMN artist_sort TEXT NOT NULL DEFAULT '';
ALTER TABLE tracks ADD COLUMN album_artist_sort TEXT NOT NULL DEFAULT '';

CREATE INDEX albums_artist_sort_year_title ON albums(
    (CASE WHEN album_artist_sort <> '' THEN album_artist_sort
     WHEN album_artist LIKE 'the %' OR album_artist LIKE 'a %' OR album_artist LIKE 'an %'
     THEN coalesce(nullif(ltrim(substr(album_artist, instr(album_artist, ' ')), ' '), ''), album_artist)
     ELSE album_artist END) COLLATE NOCASE,
    album_artist COLLATE NOCASE,
    year,
    title COLLATE NOCASE
);

CREATE INDEX tracks_artist_sort ON tracks(artist COLLATE NOCASE, artist_sort) WHERE artist_sort <> '';

UPDATE tracks SET release_evidence_read = 0
 WHERE id IN (SELECT track_id FROM scanned_files WHERE track_id IS NOT NULL);
"#;
