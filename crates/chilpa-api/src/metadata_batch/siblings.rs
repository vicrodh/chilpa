//! The files of an album that a group being filled does not hold. A plain
//! group is keyed by its release, so the files of an album saved with a
//! release leave its group for one of their own; the selection still
//! holds them in the same folder with the same title, and the library
//! keeps them in the same album.
use super::{files, model::Row, worker::Session};
use chilpa_meta::identity::{Claim, Offer, Verdict};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::path::Path;

/// How many files of the library's album are read, at most.
const MOST: usize = 1000;

/// What makes files one album in the library: their folder and title.
fn album_key(path: &str, title: &str) -> Option<(String, String)> {
    let title = title.trim().to_lowercase();
    (!title.is_empty()).then(|| (chilpa_library::album_folder::album_folder(Path::new(path)), title))
}

/// What the files of a group are an album of.
#[derive(Default)]
pub(super) struct Album {
    keys: BTreeSet<(String, String)>,
    tracks: BTreeSet<i64>,
}

impl Album {
    pub(super) fn note(&mut self, row: &Row) {
        let proposed = row.proposed();
        let pending = proposed.get("album").and_then(Value::as_str).unwrap_or_default();
        self.keys.extend(album_key(&row.path, &row.text("album")));
        self.keys.extend(album_key(&row.path, pending));
        self.tracks.extend(row.track_id);
    }
}

impl Session {
    /// Whether a file of `album` outside `group` names another release than
    /// `offer`: one of this selection in its folder with its title, with
    /// what it would say once saved, or one of the library's album of its
    /// files the selection does not hold, as it is on disk.
    pub(super) fn album_names_another(
        &self,
        group: &str,
        album: &Album,
        offer: &Offer,
        claim: impl Fn(&Map<String, Value>) -> Claim,
    ) -> Result<bool, String> {
        let elsewhere = |values: &Map<String, Value>| offer.judge(&claim(values), None) == Verdict::OtherRelease;
        let mut after = 0;
        while let Some(entry) = self.manifest.next(after).map_err(|error| error.to_string())? {
            after = entry.id;
            if entry.group == group || album_key(&entry.path, &entry.album).is_none_or(|key| !album.keys.contains(&key)) {
                continue;
            }
            if elsewhere(&Row::read(&entry)?.proposed()) {
                return Ok(true);
            }
        }
        if album.tracks.is_empty() || !self.library_path.exists() {
            return Ok(false);
        }
        let library = chilpa_library::Library::open_read_only(&self.library_path).map_err(|error| error.to_string())?;
        let mut listed = BTreeSet::new();
        for track in &album.tracks {
            let paths = library.metadata_album_files(*track, MOST).map_err(|error| error.to_string())?;
            // The group's files are mostly of one album: it is read once.
            if paths.first().is_some_and(|first| listed.contains(first)) {
                continue;
            }
            for path in paths {
                if listed.len() >= MOST {
                    return Ok(false);
                }
                if !listed.insert(path.clone()) || self.manifest.contains_path(&path).map_err(|error| error.to_string())? {
                    continue;
                }
                // A file that cannot be read says nothing.
                if files::values_of(Path::new(&path)).is_ok_and(|values| elsewhere(&values)) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}
