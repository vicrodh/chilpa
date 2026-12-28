//! The covers of playlists and the ones made here: which pictures a playlist,
//! a record or a collection has to make one of, and what shows it. The files
//! and the recipes are `chilpa-kept-art`'s. A cover made for a record or a
//! collection is kept as one picked for it.

use super::{folder, held, keep};
use crate::source_catalog::Remembered;
use chilpa_kept_art::{collection_cover, collection_subject, made_here, record_pictures, CoverOf, Subject, READ};
use chilpa_library::Library;
use std::path::Path;

/// The side of a cover as it is read for its colors.
const SAMPLE: u32 = 128;

impl crate::Reader {
    /// `Chilpa::cover_subject` of a collection, off the window's thread:
    /// thousands of items take long enough to be felt. An error is what the
    /// listener reads.
    pub fn collection_cover_subject(&self, id: i64) -> Result<Subject, String> {
        let catalog = self.catalog.as_ref().ok_or_else(chilpa_mixtapes::words::no_library)?;
        collection_subject(&self.lib, id, &Remembered(catalog))
    }
}

pub(crate) fn let_go(lib: &Library, path: &str) { chilpa_kept_art::let_go(lib, &folder(), path) }

pub(crate) fn with_covers_of<T>(lib: &Library, source: i64, work: impl FnOnce() -> T) -> T {
    chilpa_kept_art::with_covers_of(lib, &folder(), source, work)
}

/// The palettes the pictures lend, read off the window's thread.
pub fn cover_palettes(covers: &[String]) -> Vec<chilpa_cover_maker::Palette> {
    chilpa_kept_art::palettes(covers, |path| crate::covers::cover_derivative(path, SAMPLE))
}

impl crate::Chilpa {
    /// The cover the listener chose for a playlist: of the library, or of a
    /// plugin when the id is negative.
    pub(crate) fn chosen_playlist_art(&mut self, id: i64) -> Option<String> {
        if id < 0 { return self.chosen_album_art(id); }
        self.library()?.playlist_artwork(id).ok().flatten()
    }

    fn chosen_art_of(&mut self, of: CoverOf) -> Option<String> {
        match of {
            CoverOf::Playlist(id) => self.chosen_playlist_art(id),
            CoverOf::Album(id) => self.chosen_album_art(id),
            CoverOf::Collection(id) => collection_cover(self.library()?, id),
        }
    }

    /// Whether the playlist shows a cover the listener chose. One of ours
    /// has no other: an earlier version kept it with the playlist itself.
    pub fn playlist_art_chosen(&mut self, id: i64) -> bool {
        self.chosen_playlist_art(id).is_some() || self.playlist(id).is_some_and(|playlist| playlist.mixed && !playlist.artwork_path.is_empty())
    }

    /// Gives a playlist the image picked, or with `None` takes the chosen
    /// one away. Says whether it changed; why not goes to the toast.
    pub fn choose_playlist_art(&mut self, id: i64, picked: Option<&Path>) -> bool {
        if id < 0 { return self.choose_album_art(id, picked); }
        let before = self.chosen_playlist_art(id);
        let files = held();
        let path = match picked.map(|p| keep(p, &folder())).transpose() {
            Ok(path) => path,
            Err(why) => {
                self.now.error = why;
                return false;
            }
        };
        let changed = self.library().map(|lib| {
            let chosen = lib.set_playlist_artwork(id, path.as_deref())?;
            // The one an earlier version kept goes too: none is left to come back.
            let own = path.is_none() && lib.clear_own_playlist_artwork(id)?;
            Ok(chosen || own)
        });
        drop(files);
        let changed = self.settled(changed, before, path);
        if changed { self.mark_playlists_changed(); }
        changed
    }

    /// Gives a collection the image picked. Says whether it has it; why not
    /// goes to the toast.
    fn choose_collection_art(&mut self, id: i64, picked: &Path) -> bool {
        let command = serde_json::json!({ "do": "cover", "id": id, "path": picked });
        let answer: serde_json::Value = serde_json::from_str(&self.write_mixtape(&command.to_string())).unwrap_or_default();
        let error = answer["error"].as_str().unwrap_or_default();
        if !error.is_empty() { self.now.error = error.to_string(); }
        answer["id"] == id
    }

    /// The title and the pictures a cover is made of. Those of a collection
    /// are better read by `Reader::collection_cover_subject`.
    pub fn cover_subject(&mut self, of: CoverOf) -> Subject {
        let shown = self.chosen_art_of(of);
        let (title, artist, found) = match of {
            CoverOf::Collection(id) => {
                let catalog = self.catalog.clone();
                return self.library().and_then(|lib| collection_subject(lib, id, &Remembered(&catalog)).ok()).unwrap_or_default();
            }
            CoverOf::Playlist(id) if id > 0 => {
                let title = self.playlist(id).map(|playlist| playlist.name).unwrap_or_default();
                (title, String::new(), self.library().and_then(|lib| lib.playlist_covers(id, READ).ok()).unwrap_or_default())
            }
            CoverOf::Playlist(id) | CoverOf::Album(id) => {
                let (title, artist) = self.album(id).map(|album| (album.title, album.artist)).unwrap_or_default();
                let artist = if matches!(of, CoverOf::Playlist(_)) { String::new() } else { artist };
                let mut found = if id > 0 { self.library().map(|lib| record_pictures(lib, id)).unwrap_or_default() } else { self.catalog.pictures_of(id) };
                if !artist.is_empty() { found.push(self.artist_art(&artist)); }
                (title, artist, found)
            }
        };
        let Some(lib) = self.library() else { return Subject::default() };
        chilpa_kept_art::subject(lib, title, artist, found, shown.as_deref())
    }

    /// Whether the cover it shows was made here, and can be edited.
    pub fn cover_editable(&mut self, of: CoverOf) -> bool {
        let shown = self.chosen_art_of(of);
        shown.is_some_and(|path| self.library().is_some_and(|lib| made_here(lib, &path)))
    }

    /// Copies a picture the listener brings to make a cover of. It stays when
    /// a cover kept uses it; `let_go_cover_picture` says none will.
    pub fn keep_cover_picture(&mut self, picked: &Path) -> Result<String, String> {
        let _files = held();
        keep(picked, &folder())
    }

    pub fn let_go_cover_picture(&mut self, path: &str) {
        if let Some(lib) = self.library() { let_go(lib, path); }
    }

    /// Gives it the cover drawn at `drawn`, and keeps what it is made of.
    pub fn keep_made_cover(&mut self, of: CoverOf, recipe: &chilpa_cover_maker::Recipe, drawn: &Path) -> bool {
        let kept = match self.library().map(|lib| chilpa_kept_art::keep_made(lib, &folder(), drawn, recipe)) {
            Some(Ok(kept)) => kept,
            refused => {
                self.now.error = refused.and_then(Result::err).unwrap_or_else(|| chilpa_i18n::t("the library could not be written"));
                return false;
            }
        };
        let before = std::mem::take(&mut self.now.error);
        match of {
            CoverOf::Playlist(id) => self.choose_playlist_art(id, Some(drawn)),
            CoverOf::Album(id) => self.choose_album_art(id, Some(drawn)),
            CoverOf::Collection(id) => self.choose_collection_art(id, drawn),
        };
        // The same drawing twice is the same file: nothing changed, and it is kept.
        let has_it = self.now.error.is_empty() && self.chosen_art_of(of).as_deref() == Some(kept.as_str());
        if self.now.error.is_empty() { self.now.error = before; }
        if !has_it { if let Some(lib) = self.library() { let_go(lib, &kept); } }
        has_it
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_a_plugin_keeps_its_cover_as_its_records_do() {
        let dir = tempfile::tempdir().unwrap();
        let drawn = dir.path().join("drawn.png");
        image::RgbImage::new(3, 3).save(&drawn).unwrap();
        let mut api = crate::Chilpa::new();
        api.library = Some(Library::in_memory().unwrap());
        let (id, _) = api.catalog.seed_playlist_card("native", "mix", false, &[]);
        assert!(api.choose_playlist_art(id, Some(&drawn)));
        assert!(api.server_playlist_covers_changed(), "its page reads its cover again");
        assert!(api.playlist_art_chosen(id) && api.album_art_chosen(id));
        assert_eq!(api.cover_subject(CoverOf::Playlist(id)).title, "Mix");
        assert!(api.choose_album_art(id, None) && !api.playlist_art_chosen(id));
        assert!(api.server_playlist_covers_changed(), "also when its page takes it away, which knows it as a record");
    }

    #[test]
    fn the_tracks_of_one_record_ask_for_its_cover_once() {
        let api = crate::Chilpa::new();
        let track = |index: usize, album: &str| serde_json::json!({"kind": "track", "ref": format!("track:{index}"), "title": "Track", "album_ref": album, "album": album});
        let (id, _) = api.catalog.seed_playlist_card("native", "mix", false, &[track(1, "a"), track(2, "a"), track(3, "b"), track(4, "a")]);
        let chosen = |album: &str| (("native".to_string(), album.to_string()), format!("/covers/{album}.jpg"));
        api.catalog.choose_art([chosen("a"), chosen("b")].into());
        let found: Vec<_> = api.catalog.pictures_of(id).into_iter().filter(|path| !path.is_empty()).collect();
        assert_eq!(found, ["/covers/a.jpg", "/covers/b.jpg"], "in the order of the list");
    }
}
