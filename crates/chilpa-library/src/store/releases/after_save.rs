//! The album a file will be in once pending values are saved, assembled the
//! way a save assembles it: the rows a save reconciles with it, read by the
//! assembly's own query, each pending file settled the way the scan settles
//! it, and all of them grouped by [`presentation::release_parts`].
use super::{super::Library, local_tracks, metadata::component, parts::Track, placed, presentation, TITLE};
use rusqlite::{OptionalExtension, functions::FunctionFlags, params};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

/// A local file as it will read once its pending values are saved.
#[derive(Clone, Debug, Default)]
pub struct Pending {
    /// Its path, as the library names it.
    pub path: String,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    /// What its artist field says, value by value.
    pub artists: Vec<String>,
    pub disc: Option<u16>,
    pub disc_total: Option<u16>,
}

impl Library {
    /// The local files this library puts in one album with any of
    /// `targets` once `pending` is saved. A save reconciles a file with
    /// its album, its join and the files of its place
    /// ([`component`]); the same rows go to the assembly's grouping, the
    /// pending files as they will read. A file the library does not hold
    /// is grouped as it reads. Only the library is read: `limit` files
    /// and one more at most, so a caller sees when there are more.
    pub fn album_after_save(&self, targets: &[String], pending: &[Pending], limit: usize) -> rusqlite::Result<Vec<String>> {
        let mut saved = HashMap::new();
        for (at, file) in pending.iter().enumerate() {
            saved.insert(file.path.as_str(), self.saved(file, -1 - i64::try_from(at).unwrap_or(i64::MAX - 1))?);
        }
        let (mut albums, mut joins, mut places) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        let mut wanted = HashSet::new();
        for target in targets {
            let today = local_tracks(&self.db, "AND t.external_id = ?1", [target])?.pop();
            albums.extend(today.as_ref().map(|track| track.album));
            let Some(track) = saved.get(target.as_str()).cloned().unwrap_or(today) else { continue };
            wanted.insert(track.id);
            joins.extend(track.local.as_ref().map(|(key, _, _)| key.clone()));
            places.insert(component(&track.path, &track.title));
        }
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        self.db.create_scalar_function("metadata_container", 2, FunctionFlags::SQLITE_DETERMINISTIC,
            |context| Ok(component(&context.get::<String>(0)?, &context.get::<String>(1)?)))?;
        let (albums_listed, joins_listed, places_listed) = (serde_json::to_string(&albums).unwrap_or_default(),
            serde_json::to_string(&joins).unwrap_or_default(), serde_json::to_string(&places).unwrap_or_default());
        let mut rows = local_tracks(&self.db, &format!("AND (t.album_id IN (SELECT value FROM json_each(?1))
            OR local.group_key IN (SELECT value FROM json_each(?2))
            OR metadata_container(t.external_id, {TITLE}) IN (SELECT value FROM json_each(?3)))"),
            params![albums_listed, joins_listed, places_listed])?;
        rows.retain(|track| !saved.contains_key(track.path.as_str()));
        rows.extend(saved.into_values().flatten().filter(|track| placed(&track.path) && (albums.contains(&track.album)
            || track.local.as_ref().is_some_and(|(key, _, _)| joins.contains(key))
            || places.contains(&component(&track.path, &track.title)))));
        if rows.len() > limit {
            return Ok(rows.into_iter().take(limit + 1).map(|track| track.path).collect());
        }
        let (parts, releases, _) = presentation::release_parts(rows);
        let mut files = Vec::new();
        for ids in releases {
            let members = || ids.iter().flat_map(|at| &parts[*at].tracks);
            if members().any(|track| wanted.contains(&track.id)) {
                files.extend(members().map(|track| track.path.clone()));
            }
        }
        Ok(files)
    }

    /// `file` as the assembly will read it once saved: settled the way the
    /// scan settles it when the library holds it, or as it reads with `id`
    /// when it does not. `None` when it will be in no album.
    fn saved(&self, file: &Pending, id: i64) -> rusqlite::Result<Option<Track>> {
        let known = self.db.query_row(&format!("SELECT t.id, t.source_id, t.album_id,
                NOT EXISTS (SELECT 1 FROM removed_tracks WHERE track_id = t.id), {}, local.group_key, local.title, local.artist
            FROM tracks t JOIN sources s ON s.id = t.source_id LEFT JOIN local_release_members local ON local.track_id = t.id
            WHERE s.provider = 'local' AND t.external_id = ?1", crate::scan::ROOT_OF), [&file.path], |row| {
                let local = row.get::<_, Option<String>>(5)?
                    .map(|key| Ok::<_, rusqlite::Error>((key, row.get::<_, String>(6)?, row.get::<_, String>(7)?))).transpose()?;
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, Option<i64>>(2)?, row.get::<_, bool>(3)?,
                    row.get::<_, Option<String>>(4)?, local))
            }).optional()?;
        let mut tags = chilpa_tags::Tags { album: file.album.clone(), album_artist: file.album_artist.clone(),
            artists: file.artists.clone(), disc_number: file.disc, disc_total: file.disc_total, ..Default::default() };
        if let Some((_, source, _, _, root, _)) = &known {
            crate::scan::settle(self, *source, &file.path, &mut tags, root.as_deref().map(Path::new))?;
        }
        let Some(title) = tags.album.clone() else { return Ok(None) };
        let (id, source, album, present, local) = known.map_or((id, 0, 0, true, None),
            |(id, source, album, present, _, local)| (id, source, album.unwrap_or(0), present, local));
        Ok(Some(Track { id, album, source, path: file.path.clone(), title, artist: tags.artist_line(),
            credit: tags.album_artist.as_deref().unwrap_or("").trim().to_string(), disc: tags.disc_number,
            total: tags.disc_total, present, year: None, artwork: None, local }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// 26,000 tracks in 2,600 albums and a box of 1,000 files without a
    /// title, every one of them pending: the batch's worst case.
    fn library() -> (Library, Vec<String>) {
        let library = Library::in_memory().unwrap();
        let source = library.source_id("local", "default").unwrap();
        library.db.execute_batch(&format!("
            INSERT INTO roots(id, source_id, path) VALUES (1, {source}, '/music');
            WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2600)
            INSERT INTO albums(id, title, album_artist) SELECT i, 'Album ' || i, 'Artist ' || (i % 300) FROM n;
            WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 27000)
            INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, duration_ms, added_at)
            SELECT i, {source}, CASE WHEN i <= 26000
                THEN '/music/Artist ' || (((i - 1) / 10 + 1) % 300) || '/Album ' || ((i - 1) / 10 + 1) || '/' || i || '.flac'
                ELSE '/music/Box/' || i || '.flac' END,
                'Track ' || i, 'Artist', CASE WHEN i <= 26000 THEN (i - 1) / 10 + 1 END, 200000, i FROM n;
            INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at)
                SELECT 1, external_id, 1, 1, id, 1 FROM tracks;")).unwrap();
        (library, (26_001..=27_000).map(|i| format!("/music/Box/{i}.flac")).collect())
    }

    #[test]
    fn a_box_of_a_thousand_untitled_files_is_assembled_in_time() {
        let (library, boxed) = library();
        let pending: Vec<Pending> = boxed.iter().map(|path| Pending { path: path.clone(), ..Pending::default() }).collect();
        let start = Instant::now();
        let files = library.album_after_save(&boxed, &pending, 20_000).unwrap();
        let took = start.elapsed();
        eprintln!("album_after_save over 27,000 tracks with 1,000 pending: {took:?}");
        assert_eq!(files.len(), 1000, "the box is one album of its folder");
    }
}
