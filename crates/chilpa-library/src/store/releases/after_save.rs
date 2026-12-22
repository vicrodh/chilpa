//! The album a file will be in once pending values are saved, assembled the
//! way a save assembles it: the rows a save reconciles with it, read by the
//! assembly's own query, each pending file settled the way the scan settles
//! it, and all of them grouped by [`presentation::release_parts`]. The local
//! tracks are read once per call, then found by folder and by place.
use super::{super::Library, local_rows, metadata::component, parts::{folded, Track}, placed, presentation};
use crate::store::browse::folder_prefix;
use rusqlite::params;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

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

/// The album the other files of a folder share, as the scan gives it to
/// a file without a title: its id, its title and its album artist.
type Neighbours = Option<(i64, String, Option<String>)>;

/// What the library holds of a pending file it knows.
struct Known {
    id: i64,
    source: i64,
    album: Option<i64>,
    present: bool,
    root: Option<String>,
    local: Option<(String, String, String)>,
}

/// The folder whose files are `path`'s neighbours, as the scan asks for it.
fn folder_of(path: &str) -> Option<String> {
    Path::new(path).parent().map(|dir| folder_prefix(&dir.display().to_string()))
}

/// The local tracks of every album as the library holds them, read once:
/// by path, by folder, and by what a save reconciles a file with.
struct Local {
    tracks: Vec<Track>,
    /// The album's own title and artist, which a neighbour without a
    /// title takes.
    albums: Vec<(String, Option<String>)>,
    placed: Vec<bool>,
    by_path: HashMap<String, usize>,
    by_folder: HashMap<(i64, String), Vec<usize>>,
    by_album: HashMap<i64, Vec<usize>>,
    by_join: HashMap<String, Vec<usize>>,
    by_place: HashMap<String, Vec<usize>>,
}

impl Local {
    fn read(db: &rusqlite::Connection) -> rusqlite::Result<Self> {
        let rows = local_rows(db, "", [])?;
        let mut local = Local { tracks: Vec::with_capacity(rows.len()), albums: Vec::with_capacity(rows.len()),
            placed: Vec::with_capacity(rows.len()), by_path: HashMap::new(), by_folder: HashMap::new(),
            by_album: HashMap::new(), by_join: HashMap::new(), by_place: HashMap::new() };
        for (at, (track, title, artist)) in rows.into_iter().enumerate() {
            let placed = placed(&track.path);
            if let Some(folder) = folder_of(&track.path) {
                local.by_folder.entry((track.source, folder)).or_default().push(at);
            }
            // The assembly reads placed files only.
            if placed {
                local.by_path.insert(track.path.clone(), at);
                local.by_album.entry(track.album).or_default().push(at);
                if let Some((key, _, _)) = &track.local {
                    local.by_join.entry(key.clone()).or_default().push(at);
                }
                local.by_place.entry(component(&track.path, &track.title)).or_default().push(at);
            }
            local.tracks.push(track);
            local.albums.push((title, artist));
            local.placed.push(placed);
        }
        Ok(local)
    }

    /// What the scan finds for `path` among its folder's files as the
    /// library holds them: the album they all share, when they share one.
    fn neighbours(&self, source: i64, path: &str) -> Neighbours {
        let mut found: Vec<usize> = Vec::new();
        for at in folder_of(path).and_then(|folder| self.by_folder.get(&(source, folder))).into_iter().flatten() {
            if self.tracks[*at].path == path || found.iter().any(|seen| self.tracks[*seen].album == self.tracks[*at].album) {
                continue;
            }
            found.push(*at);
            if found.len() > 1 {
                return None;
            }
        }
        found.pop().map(|at| (self.tracks[at].album, self.albums[at].0.clone(), self.albums[at].1.clone()))
    }

    /// The same, with the pending files of the folder as they will read
    /// once saved. An album is its title and album artist here: whichever
    /// file is saved first, a file without a title then finds it.
    fn neighbours_saved(&self, source: i64, path: &str, saved: &HashMap<&str, &Option<Track>>,
        pending: &HashMap<(i64, String), Vec<&str>>) -> Neighbours {
        let Some(folder) = folder_of(path) else { return None };
        let key = (source, folder);
        let held = self.by_folder.get(&key).into_iter().flatten()
            .filter(|at| !saved.contains_key(self.tracks[**at].path.as_str()))
            .map(|at| (self.albums[*at].0.clone(), self.albums[*at].1.clone()));
        let pending = pending.get(&key).into_iter().flatten().filter(|other| **other != path)
            .filter_map(|other| saved.get(other).and_then(|track| track.as_ref()))
            .map(|track| (track.title.clone(), Some(track.credit.clone())));
        let mut found: Vec<(String, Option<String>)> = Vec::new();
        for (title, artist) in held.chain(pending) {
            let same = |(seen, by): &(String, Option<String>)| folded(seen) == folded(&title)
                && folded(by.as_deref().unwrap_or("")) == folded(artist.as_deref().unwrap_or(""));
            if found.iter().any(same) {
                continue;
            }
            found.push((title, artist));
            if found.len() > 1 {
                return None;
            }
        }
        found.pop().map(|(title, artist)| (0, title, artist))
    }

    /// The files the assembly puts in one album with `targets`, the
    /// pending files read as `saved`: `limit` and one more at most.
    fn album(&self, targets: &[String], pending: &[Pending], saved: &[Option<Track>], limit: usize) -> Vec<String> {
        let saved: HashMap<&str, &Option<Track>> = pending.iter().map(|file| file.path.as_str()).zip(saved).collect();
        let (mut albums, mut joins, mut places) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        let mut wanted = HashSet::new();
        for target in targets {
            let today = self.by_path.get(target.as_str()).map(|at| &self.tracks[*at]);
            albums.extend(today.map(|track| track.album));
            let track = match saved.get(target.as_str()) {
                Some(saved) => saved.as_ref(),
                None => today,
            };
            let Some(track) = track else { continue };
            wanted.insert(track.id);
            joins.extend(track.local.as_ref().map(|(key, _, _)| key.clone()));
            places.insert(component(&track.path, &track.title));
        }
        if wanted.is_empty() {
            return Vec::new();
        }
        let mut chosen = BTreeSet::new();
        for album in &albums {
            chosen.extend(self.by_album.get(album).into_iter().flatten().copied());
        }
        for key in &joins {
            chosen.extend(self.by_join.get(key).into_iter().flatten().copied());
        }
        for place in &places {
            chosen.extend(self.by_place.get(place).into_iter().flatten().copied());
        }
        let mut rows: Vec<Track> = chosen.into_iter().map(|at| &self.tracks[at])
            .filter(|track| !saved.contains_key(track.path.as_str())).cloned().collect();
        rows.extend(pending.iter().filter_map(|file| saved.get(file.path.as_str()).and_then(|track| track.as_ref()))
            .filter(|track| placed(&track.path) && (albums.contains(&track.album)
                || track.local.as_ref().is_some_and(|(key, _, _)| joins.contains(key))
                || places.contains(&component(&track.path, &track.title))))
            .cloned());
        if rows.len() > limit {
            return rows.into_iter().take(limit + 1).map(|track| track.path).collect();
        }
        let (parts, releases, _) = presentation::release_parts(rows);
        let mut files = Vec::new();
        for ids in releases {
            let members = || ids.iter().flat_map(|at| &parts[*at].tracks);
            if members().any(|track| wanted.contains(&track.id)) {
                files.extend(members().map(|track| track.path.clone()));
            }
        }
        files
    }
}

impl Library {
    /// The local files this library puts in one album with any of
    /// `targets` once `pending` is saved. A save reconciles a file with
    /// its album, its join and the files of its place ([`component`]);
    /// the same rows go to the assembly's grouping, the pending files as
    /// they will read. A file the library does not hold is grouped as it
    /// reads. Only the library is read, once: `limit` files and one more
    /// at most, so a caller sees when there are more. `None` once `cancel`
    /// is set, which is looked at between the steps.
    ///
    /// A save goes file by file, and a file without a title takes the
    /// album its folder's files have when it is saved. Which of them are
    /// saved before it is not known here, so the album is the one the
    /// library gives with the folders as they are, and with them as the
    /// pending files leave them, together.
    pub fn album_after_save(&self, targets: &[String], pending: &[Pending], limit: usize, cancel: &AtomicBool)
        -> rusqlite::Result<Option<Vec<String>>> {
        let local = Local::read(&self.db)?;
        if cancel.load(Ordering::Acquire) {
            return Ok(None);
        }
        let known = self.known(pending)?;
        let id = |at: usize| -1 - i64::try_from(at).unwrap_or(i64::MAX - 1);
        let mut today = Vec::with_capacity(pending.len());
        for (at, file) in pending.iter().enumerate() {
            today.push(settled(file, known.get(file.path.as_str()), id(at), |source, path| local.neighbours(source, path))?);
        }
        if cancel.load(Ordering::Acquire) {
            return Ok(None);
        }
        let mut files = local.album(targets, pending, &today, limit);
        // Only a file without a title asks its neighbours.
        let untitled = pending.iter().any(|file| file.album.is_none() && known.get(file.path.as_str()).is_some_and(|known| known.root.is_some()));
        if !untitled || files.len() > limit {
            return Ok(Some(files));
        }
        let saved: HashMap<&str, &Option<Track>> = pending.iter().map(|file| file.path.as_str()).zip(&today).collect();
        let mut folders = HashMap::<(i64, String), Vec<&str>>::new();
        for file in pending {
            if let (Some(known), Some(folder)) = (known.get(file.path.as_str()), folder_of(&file.path)) {
                folders.entry((known.source, folder)).or_default().push(file.path.as_str());
            }
        }
        let mut then = Vec::with_capacity(pending.len());
        for (at, file) in pending.iter().enumerate() {
            then.push(settled(file, known.get(file.path.as_str()), id(at),
                |source, path| local.neighbours_saved(source, path, &saved, &folders))?);
        }
        if cancel.load(Ordering::Acquire) {
            return Ok(None);
        }
        let mut seen: HashSet<String> = files.iter().cloned().collect();
        for file in local.album(targets, pending, &then, limit) {
            if seen.insert(file.clone()) {
                files.push(file);
            }
        }
        Ok(Some(files))
    }

    /// What the library holds of each pending file it knows, read at once.
    fn known(&self, pending: &[Pending]) -> rusqlite::Result<HashMap<String, Known>> {
        let paths = serde_json::to_string(&pending.iter().map(|file| &file.path).collect::<Vec<_>>()).unwrap_or_default();
        let mut known = HashMap::new();
        let mut stmt = self.db.prepare("SELECT t.external_id, t.id, t.source_id, t.album_id,
                NOT EXISTS (SELECT 1 FROM removed_tracks WHERE track_id = t.id), local.group_key, local.title, local.artist
            FROM tracks t JOIN sources s ON s.id = t.source_id LEFT JOIN local_release_members local ON local.track_id = t.id
            WHERE s.provider = 'local' AND t.external_id IN (SELECT value FROM json_each(?1))")?;
        let mut rows = stmt.query(params![paths])?;
        while let Some(row) = rows.next()? {
            let local = row.get::<_, Option<String>>(5)?
                .map(|key| Ok::<_, rusqlite::Error>((key, row.get::<_, String>(6)?, row.get::<_, String>(7)?))).transpose()?;
            known.insert(row.get::<_, String>(0)?, Known { id: row.get(1)?, source: row.get(2)?, album: row.get(3)?,
                present: row.get(4)?, root: None, local });
        }
        // The root a file was scanned under, as `scan::ROOT_OF` reads it.
        let ids = serde_json::to_string(&known.values().map(|known| known.id).collect::<Vec<_>>()).unwrap_or_default();
        let mut roots = HashMap::new();
        let mut stmt = self.db.prepare("SELECT sf.track_id, r.path FROM scanned_files sf JOIN roots r ON r.id = sf.root_id
            WHERE sf.track_id IN (SELECT value FROM json_each(?1)) ORDER BY sf.id")?;
        let mut rows = stmt.query(params![ids])?;
        while let Some(row) = rows.next()? {
            roots.entry(row.get::<_, i64>(0)?).or_insert(row.get::<_, String>(1)?);
        }
        for file in known.values_mut() {
            file.root = roots.remove(&file.id);
        }
        Ok(known)
    }
}

/// `file` as the assembly will read it once saved: settled the way the
/// scan settles it when the library holds it, the album of its folder's
/// files given by `neighbours`, or as it reads with `id` when the library
/// does not hold it. `None` when it will be in no album.
fn settled(file: &Pending, known: Option<&Known>, id: i64, neighbours: impl FnOnce(i64, &str) -> Neighbours)
    -> rusqlite::Result<Option<Track>> {
    let mut tags = chilpa_tags::Tags { album: file.album.clone(), album_artist: file.album_artist.clone(),
        artists: file.artists.clone(), disc_number: file.disc, disc_total: file.disc_total, ..Default::default() };
    if let Some(known) = known {
        crate::scan::settle_with(&file.path, &mut tags, known.root.as_deref().map(Path::new),
            || Ok(neighbours(known.source, &file.path)))?;
    }
    let Some(title) = tags.album.clone() else { return Ok(None) };
    let (id, source, album, present, local) = known.map_or((id, 0, 0, true, None),
        |known| (known.id, known.source, known.album.unwrap_or(0), known.present, known.local.clone()));
    Ok(Some(Track { id, album, source, path: file.path.clone(), title, artist: tags.artist_line(),
        credit: tags.album_artist.as_deref().unwrap_or("").trim().to_string(), disc: tags.disc_number,
        total: tags.disc_total, present, year: None, artwork: None, local }))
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

    /// Before the library was read once, this took 16 s in release: a
    /// read of the roots and of the folder per pending file.
    #[test]
    fn a_box_of_a_thousand_untitled_files_is_assembled_in_time() {
        let (library, boxed) = library();
        let pending: Vec<Pending> = boxed.iter().map(|path| Pending { path: path.clone(), ..Pending::default() }).collect();
        let start = Instant::now();
        let files = library.album_after_save(&boxed, &pending, 20_000, &AtomicBool::new(false)).unwrap().unwrap();
        let took = start.elapsed();
        eprintln!("album_after_save over 27,000 tracks with 1,000 pending: {took:?}");
        assert_eq!(files.len(), 1000, "the box is one album of its folder");
    }

    #[test]
    fn a_cancel_stops_it_between_its_steps() {
        let library = Library::in_memory().unwrap();
        let pending = [Pending { path: "/music/one.flac".into(), album: Some("A".into()), ..Pending::default() }];
        let targets = [pending[0].path.clone()];
        assert!(library.album_after_save(&targets, &pending, 10, &AtomicBool::new(true)).unwrap().is_none());
        assert_eq!(library.album_after_save(&targets, &pending, 10, &AtomicBool::new(false)).unwrap(), Some(targets.to_vec()),
            "a file the library does not hold is grouped as it reads");
    }
}
