//! The covers and pictures the listener chooses: a record's, of the library
//! or of a plugin, an artist's, and a playlist's (`made`).
//!
//! The image picked is copied into Chilpa's own folder under a name made of
//! its bytes, so moving or deleting the one picked changes nothing, and the
//! library keeps which goes where. What is shown prefers it: the library's
//! queries, the catalog's cards, the artists' rows and what is playing. What
//! a scan finds never sees it, so taking it away brings the original back.

mod made;
pub(crate) mod moving;
pub(crate) use made::{let_go, with_covers_of};
pub use chilpa_cover_maker as cover_maker;
pub use chilpa_kept_art::{finished as finish_cover, Subject as CoverSubject};
pub(crate) use chilpa_kept_art::{keep, suggested_name};
pub use made::{cover_palettes, CoverOf};

use std::path::{Path, PathBuf};

pub(crate) fn folder() -> PathBuf {
    chilpa_dirs::data().join("artwork")
}

/// What is playing and the cover chosen for it.
#[derive(Default)]
pub(crate) struct State {
    /// Moves on every choice, so the window knows to read again.
    rev: i32,
    /// The record last looked up, at which revision, and its chosen cover.
    looked: Option<(i64, i32, Option<String>)>,
    /// The chosen cover put over what the player found, and what it found.
    dressed: Option<(String, String)>,
}

impl crate::Chilpa {
    /// Moves on every choice the listener makes.
    pub fn artwork_rev(&self) -> i32 {
        self.artwork.rev
    }

    /// Whatever shows a chosen picture reads again.
    pub(crate) fn artwork_changed(&mut self) { self.artwork.rev += 1; }

    pub(crate) fn genre_art_changed(&mut self) {
        self.artwork.rev += 1;
        self.mark_library_changed();
    }

    /// The cover chosen for a record, if one was: of the library when the
    /// id is positive, of a plugin when it is negative.
    pub(crate) fn chosen_album_art(&mut self, album_id: i64) -> Option<String> {
        match album_id {
            id if id > 0 => self.library()?.album_artwork(id).ok().flatten(),
            id if id < 0 => self.catalog.chosen_art(id),
            _ => None,
        }
    }

    /// Whether the record shows a cover the listener chose.
    pub fn album_art_chosen(&mut self, album_id: i64) -> bool {
        self.chosen_album_art(album_id).is_some()
    }

    /// Gives a record the image picked, or with `None` takes the chosen one
    /// away. Says whether it changed; why not goes to the toast.
    pub fn choose_album_art(&mut self, album_id: i64, picked: Option<&Path>) -> bool {
        let files = chilpa_kept_art::held();
        let path = match picked.map(|p| keep(p, &folder())).transpose() {
            Ok(path) => path,
            Err(why) => {
                self.now.error = why;
                return false;
            }
        };
        let before = self.chosen_album_art(album_id);
        let changed = if album_id > 0 {
            self.library().map(|lib| lib.set_album_artwork(album_id, path.as_deref()))
        } else {
            match self.catalog.identity_of(album_id) {
                Some((plugin, identity)) => self.library().map(|lib| lib.set_remote_artwork(&plugin, &identity, path.as_deref())),
                None => Some(Ok(false)),
            }
        };
        drop(files);
        let changed = self.settled(changed, before, path);
        // A plugin's playlist is kept as its records are, and the lists show it.
        if changed && album_id < 0 && self.catalog.card(album_id).is_some_and(|card| card.kind == crate::source_catalog::store::CardKind::Playlist) { self.mark_playlists_changed(); }
        changed
    }

    /// What follows a choice: whatever shows it reads again, or the copy of
    /// one that was not written goes.
    fn settled(&mut self, written: Option<rusqlite::Result<bool>>, before: Option<String>, path: Option<String>) -> bool {
        let changed = self.chosen(written);
        if changed {
            self.chosen_art_changed(before);
        } else if let (Some(path), Some(lib)) = (path, self.library()) {
            let_go(lib, &path);
        }
        changed
    }

    /// The picture chosen for an artist, or empty.
    pub fn artist_art(&mut self, name: &str) -> String {
        self.library().and_then(|lib| lib.artist_artwork(name).ok().flatten()).unwrap_or_default()
    }

    /// Whether a choice was written. One the library refused is said, never
    /// taken for the same picture again.
    fn chosen(&mut self, written: Option<rusqlite::Result<bool>>) -> bool {
        match written {
            Some(Ok(changed)) => changed,
            _ => {
                self.now.error = chilpa_i18n::t("the library could not be written");
                false
            }
        }
    }

    /// Gives an artist the image picked, or with `None` takes it away.
    pub fn choose_artist_art(&mut self, name: &str, picked: Option<&Path>) -> bool {
        let files = chilpa_kept_art::held();
        let path = match picked.map(|p| keep(p, &folder())).transpose() {
            Ok(path) => path,
            Err(why) => {
                self.now.error = why;
                return false;
            }
        };
        let before = self.library().and_then(|lib| lib.artist_artwork(name).ok().flatten());
        let changed = self.library().map(|lib| lib.set_artist_artwork(name, path.as_deref()));
        drop(files);
        let changed = self.settled(changed, before, path);
        if changed { self.invalidate_artist_collections(); }
        changed
    }

    /// The address a record's cover came from, for "Open in browser":
    /// a record of a plugin has one, a file on disk does not.
    pub fn album_art_address(&mut self, album_id: i64) -> String {
        if album_id < 0 { self.catalog.image_of(album_id) } else { String::new() }
    }

    /// What "Save as…" copies for a record: the cover it shows and the name
    /// to suggest.
    pub fn album_art_to_save(&mut self, album_id: i64, title: &str) -> Option<(PathBuf, String)> {
        let shown = PathBuf::from(self.album(album_id)?.artwork_path);
        if !shown.is_file() {
            return None;
        }
        let stem = if title.trim().is_empty() { "album".to_string() } else { format!("{} - Cover", title.trim()) };
        let name = suggested_name(&stem, &shown);
        Some((shown, name))
    }

    /// What "Save as…" copies for an artist: the picture shown on its page,
    /// which the window passes, and the name to suggest.
    pub fn artist_art_to_save(&mut self, name: &str, shown: &Path) -> Option<(PathBuf, String)> {
        if !shown.is_file() {
            return None;
        }
        let stem = if name.trim().is_empty() { "artist" } else { name.trim() };
        Some((shown.to_path_buf(), suggested_name(stem, shown)))
    }

    /// Copies a picture where "Save as…" was told.
    pub fn save_art(&mut self, from: &Path, to: &Path) -> bool {
        let saved = std::fs::copy(from, to).is_ok();
        if !saved {
            self.now.error = chilpa_i18n::t("The image could not be saved");
        }
        saved
    }

    /// The covers chosen for records of plugins, read again into the
    /// catalog, which shows them.
    pub(crate) fn load_chosen_remote_art(&mut self) {
        let chosen = self.library().and_then(|lib| lib.remote_artworks().ok()).unwrap_or_default();
        self.catalog.choose_art(chosen);
    }

    /// Whatever shows a cover reads again, and the file it had goes.
    fn chosen_art_changed(&mut self, before: Option<String>) {
        self.artwork.rev += 1;
        self.mark_library_changed();
        self.load_chosen_remote_art();
        if let (Some(before), Some(lib)) = (before, self.library()) { let_go(lib, &before); }
    }

    /// The last of a tick, after the player's events: the listen's own
    /// bookkeeping, then the cover chosen for the record that sounds put
    /// over the one the player found, or the found one back when the
    /// choice went away.
    pub(crate) fn finish_tick(&mut self, started: bool) {
        self.finish_buffer_switch();
        self.persist_progress(started);
        self.dress_now_art();
    }

    fn dress_now_art(&mut self) {
        let album = self.now.album_id;
        let rev = self.artwork.rev;
        if self.artwork.looked.as_ref().is_none_or(|(id, at, _)| *id != album || *at != rev) {
            let chosen = self.chosen_album_art(album);
            self.artwork.looked = Some((album, rev, chosen));
        }
        let chosen = self.artwork.looked.as_ref().and_then(|(_, _, chosen)| chosen.clone());
        // Something else set the cover since: that one is what was found.
        if self.artwork.dressed.as_ref().is_some_and(|(shown, _)| *shown != self.now.artwork_path) {
            self.artwork.dressed = None;
        }
        match chosen {
            Some(chosen) if chosen != self.now.artwork_path => {
                let found = std::mem::replace(&mut self.now.artwork_path, chosen.clone());
                let found = self.artwork.dressed.take().map_or(found, |(_, found)| found);
                self.artwork.dressed = Some((chosen, found));
            }
            None => {
                if let Some((_, found)) = self.artwork.dressed.take() {
                    self.now.artwork_path = found;
                }
            }
            _ => {}
        }
    }
}
