//! What else is where a form's records are: a save asks it before it writes,
//! so nothing outside the form changes with it.

use super::parts::{folded, Track};
use super::presentation::release_parts;
use crate::album_folder::set_folder;
use crate::Library;
use rusqlite::params;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, MAIN_SEPARATOR};

impl Library {
    /// Whether the folder holds a file, here now or away, of a record that is
    /// not one of these. What is said of the whole folder would reach it.
    pub fn folder_is_shared(&self, folder: &Path, albums: &[i64]) -> rusqlite::Result<bool> {
        let mut from = folder.display().to_string();
        if !from.ends_with(MAIN_SEPARATOR) { from.push(MAIN_SEPARATOR); }
        // Everything under it sorts from its name to the next one after the separator.
        let mut to = from.clone();
        to.pop();
        to.push(char::from(MAIN_SEPARATOR as u8 + 1));
        let mut found = self.db.prepare_cached(
            "SELECT t.external_id, t.album_id FROM sources s JOIN tracks t ON t.source_id = s.id
             WHERE s.provider = 'local' AND t.external_id >= ?1 AND t.external_id < ?2")?;
        let mut rows = found.query(params![from, to])?;
        while let Some(row) = rows.next()? {
            let path: String = row.get(0)?;
            let album: Option<i64> = row.get(1)?;
            if Path::new(&path).parent() == Some(folder) && !album.is_some_and(|album| albums.contains(&album)) { return Ok(true); }
        }
        Ok(false)
    }

    /// The record a save would take apart without having it in the form: its
    /// discs are one now, and beside what the save says they would not be.
    /// It asks the assembly itself, on what the files would say.
    pub fn set_taken_apart(&self, said: &[DiscSaid]) -> rusqlite::Result<Option<String>> {
        let Some(first) = said.first() else { return Ok(None) };
        let of: String = self.db.query_row("SELECT external_id FROM tracks WHERE id = ?1", [first.track], |r| r.get(0))?;
        let folder = set_folder(&of);
        let titles: BTreeSet<String> = said.iter().filter_map(|said| said.title.as_deref()).map(folded).collect();
        // Only records under a title the save gives can be put with them.
        let own: BTreeSet<i64> = said.iter().map(|said| said.track).collect();
        let mut found = self.db.prepare_cached("SELECT id, title FROM albums")?;
        let named: Vec<i64> = found.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
            .filter_map(Result::ok).filter(|(_, title)| titles.contains(&folded(title))).map(|(id, _)| id).collect();
        let mut tracks: Vec<Track> = Vec::new();
        for album in named {
            tracks.extend(super::local_tracks(&self.db, "AND t.album_id = ?1", [album])?.into_iter().filter(|track| set_folder(&track.path) == folder));
        }
        tracks.retain(|track| !own.contains(&track.id));
        if tracks.is_empty() { return Ok(None); }
        let outside: Vec<(i64, String)> = tracks.iter().filter(|track| track.present).map(|track| (track.id, track.title.clone())).collect();
        let before = release_of(tracks.clone());
        for said in said {
            for mut track in super::local_tracks(&self.db, "AND t.id = ?1", [said.track])? {
                if let Some(title) = &said.title { track.title.clone_from(title); }
                if let Some(credit) = &said.credit { track.credit.clone_from(credit); }
                if let Some(disc) = said.disc { track.disc = disc; }
                if said.total.is_some() { track.total = said.total; }
                if said.alone { track.local = None; }
                tracks.push(track);
            }
        }
        let after = release_of(tracks);
        let mut now = BTreeMap::new();
        for (id, title) in outside {
            let (was, is) = (before.get(&id), after.get(&id));
            if *now.entry(was).or_insert(is) != is { return Ok(Some(title)); }
        }
        Ok(None)
    }
}

/// What a save says of a track that decides the record it is on. What it
/// does not say stays as the library has it.
#[derive(Clone, Debug, Default)]
pub struct DiscSaid {
    pub track: i64,
    pub title: Option<String>,
    pub credit: Option<String>,
    pub disc: Option<Option<u16>>,
    pub total: Option<u16>,
    /// It leaves the group the folder editor put it in.
    pub alone: bool,
}

/// The release the assembly puts each track in.
fn release_of(tracks: Vec<Track>) -> BTreeMap<i64, usize> {
    let (parts, releases, _) = release_parts(tracks);
    releases.iter().enumerate().flat_map(|(at, ids)| ids.iter().flat_map(|id| &parts[*id].tracks).map(move |track| (track.id, at))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path as this system writes it.
    fn native(path: &str) -> String { path.replace('/', std::path::MAIN_SEPARATOR_STR) }

    fn library(files: &[(&str, i64, bool)]) -> Library {
        let library = Library::in_memory().unwrap();
        let local = library.source_id("local", "default").unwrap();
        for album in [1, 2, 3] {
            library.db.execute("INSERT INTO albums (id, title, album_artist) VALUES (?1, ?2, 'Someone')", params![album, format!("Album {album}")]).unwrap();
        }
        for (path, album, present) in files {
            library.db.execute("INSERT INTO tracks (source_id, external_id, title, artist, duration_ms, added_at, album_id, present)
                VALUES (?1, ?2, 'T', 'A', 1000, 1, ?3, ?4)", params![local, native(path), album, present]).unwrap();
        }
        library
    }

    #[test]
    fn a_folder_is_shared_by_a_file_of_another_record_even_while_it_is_away() {
        let here = library(&[("/m/Flat/1.flac", 1, true), ("/m/Flat/2.flac", 2, true), ("/m/Flat/Below/3.flac", 3, true), ("/m/Flat 2/4.flac", 3, true)]);
        assert!(here.folder_is_shared(Path::new(&native("/m/Flat")), &[1]).unwrap());
        assert!(!here.folder_is_shared(Path::new(&native("/m/Flat")), &[1, 2]).unwrap(), "a folder below and one beside have homes of their own");
        let away = library(&[("/m/Flat/1.flac", 1, true), ("/m/Flat/3.flac", 3, false)]);
        assert!(away.folder_is_shared(Path::new(&native("/m/Flat")), &[1]).unwrap());
    }

    /// Discs of "Set", one folder each: which album, disc and total.
    fn set(discs: &[(i64, &str, u16, Option<u16>)]) -> Library {
        let files: Vec<(String, i64, bool)> = discs.iter().map(|(album, folder, _, _)| (format!("/m/Set/{folder}/1.flac"), *album, true)).collect();
        let library = library(&files.iter().map(|(path, album, present)| (path.as_str(), *album, *present)).collect::<Vec<_>>());
        for (at, (_, _, disc, total)) in discs.iter().enumerate() {
            library.db.execute("UPDATE tracks SET disc_number = ?2, disc_total = ?3, album_title = 'Album ' || album_id, album_credit = 'Someone' WHERE id = ?1",
                params![at as i64 + 1, disc, total]).unwrap();
        }
        library
    }

    fn third(disc: u16, total: Option<u16>) -> [DiscSaid; 1] {
        [DiscSaid { track: 3, title: Some("Album 1".into()), disc: Some(Some(disc)), total, ..Default::default() }]
    }

    #[test]
    fn a_disc_that_does_not_fit_beside_a_joined_set_is_told_of_it() {
        let two = set(&[(1, "a", 1, Some(2)), (1, "b", 2, Some(2)), (2, "c", 1, None)]);
        assert_eq!(two.set_taken_apart(&third(3, None)).unwrap().as_deref(), Some("Album 1"), "the third of two");
        assert_eq!(two.set_taken_apart(&third(1, None)).unwrap().as_deref(), Some("Album 1"), "there is a first");
        let elsewhere = [DiscSaid { title: Some("Album 9".into()), ..third(3, None)[0].clone() }];
        assert_eq!(two.set_taken_apart(&elsewhere).unwrap(), None);
    }

    #[test]
    fn a_disc_that_fits_or_that_takes_nothing_apart_is_saved() {
        let open = set(&[(1, "a", 1, None), (1, "b", 2, None), (2, "c", 1, None)]);
        assert_eq!(open.set_taken_apart(&third(3, None)).unwrap(), None, "it goes with them");
        let single = set(&[(1, "a", 1, Some(1)), (3, "b", 1, None), (2, "c", 1, None)]);
        assert_eq!(single.set_taken_apart(&third(1, None)).unwrap(), None, "another edition of one disc stays whole");
    }
}
