//! What a record's moving cover borrows from the application: the folders of
//! its files, the cover a server gave for it, the toggle and a place on disk.
//! A cover the listener chose wins over it: that is the one they want to see.
//! A folder that other records share says nothing of this one.
use crate::Chilpa;
use chilpa_library::album_folder::album_folder;
pub use chilpa_motion_covers::{Film, FilmCover, Frame, MovingCover, Reel};
use chilpa_motion_covers::{places, Kept};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

/// The toggle under Appearance. Off until it is turned on.
pub(crate) const MOVES: &str = "appearance.movingCovers";
/// The one of the videos in the immersive view, which cost more.
pub(crate) const FILMS: &str = "appearance.movingCoversImmersive";
/// What the converted covers may take on disk.
const ROOM: u64 = 512 * 1024 * 1024;
/// Where they are, beside the covers of the files.
pub(crate) const FOLDER: &str = "moving-covers";
static KEPT: LazyLock<Arc<Kept>> = LazyLock::new(|| Arc::new(Kept::new(chilpa_core::artwork_cache().join(FOLDER), ROOM)));

/// Lets go of the converted covers of the cache at `root`.
pub(crate) fn clear(root: &Path) {
    Kept::new(root.join("artwork").join(FOLDER), ROOM).clear();
}

impl Chilpa {
    /// Where to look for the moving cover of a record; `None` when covers do
    /// not move, or when this one shows a cover the listener chose.
    pub fn moving_cover(&mut self, album_id: i64) -> Option<MovingCover> {
        let (folders, shown) = self.moving_places(album_id, MOVES)?;
        MovingCover::new(KEPT.clone(), folders, &shown)
    }

    /// The same for its video, in the immersive view.
    pub fn moving_film(&mut self, album_id: i64) -> Option<FilmCover> {
        FilmCover::new(FilmCover::program()?, self.moving_places(album_id, FILMS)?.0)
    }

    /// The folders that are only this record's, and the cover it shows.
    fn moving_places(&mut self, album_id: i64, toggle: &str) -> Option<(Vec<PathBuf>, String)> {
        if album_id <= 0 || self.preference(toggle).as_deref() != Some("true") || self.album_art_chosen(album_id) {
            return None;
        }
        let shown = self.album(album_id)?.artwork_path;
        let files = self.album_paths(&[album_id]);
        let library = self.library()?;
        // A track inside a sheet or a disc image is where that file is.
        let on_disk = |path: &'_ String| PathBuf::from(chilpa_models::inside::container_of(path).unwrap_or(path));
        let own = |folder: &Path| folder.to_str().is_some_and(|dir| library.folder_is_of(dir, album_id).unwrap_or(false));
        Some(places(files.iter().map(on_disk), |file| album_folder(file).into(), own, shown))
    }

    pub(crate) fn moving_covers_setting(&mut self, key: &str, value: &str) -> bool {
        if ![MOVES, FILMS].contains(&key) || !matches!(value, "true" | "false") {
            return false;
        }
        self.remember_preference(key, value);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cover the listener chose or made is the one they want to see: what
    /// was found beside the files comes back when they take it away.
    #[test]
    fn a_chosen_cover_keeps_the_moving_one_away_until_it_is_taken_off() {
        let dir = tempfile::tempdir().unwrap();
        let library = chilpa_library::Library::open(&dir.path().join("library.db")).unwrap();
        let source = library.source_id("local", "default").unwrap();
        let album = library.source_edition(source, "record", "Record", "Artist", Some(2000)).unwrap();
        let file = dir.path().join("Record").join("1.flac");
        library.connection().execute("INSERT INTO tracks(source_id, external_id, title, artist, album_id, duration_ms, added_at)
            VALUES (?1, ?2, 'Track', 'Artist', ?3, 1000, 1)", rusqlite::params![source, file.to_str().unwrap(), album]).unwrap();
        let mut api = Chilpa::new();
        api.library = Some(library);
        let choose = |api: &mut Chilpa, path: Option<&str>| assert!(api.library().unwrap().set_album_artwork(album, path).unwrap());

        assert!(!api.moving_covers_setting(MOVES, "yes") && !api.moving_covers_setting("appearance.density", "true"));
        assert!(api.moving_covers_setting(MOVES, "false"));
        assert!(api.moving_cover(album).is_none(), "turned off");
        assert!(api.moving_covers_setting(MOVES, "true"));
        assert!(api.moving_places(album, FILMS).is_none(), "the videos have a toggle of their own");
        assert!(api.moving_covers_setting(FILMS, "true") && api.moving_covers_setting(MOVES, "false"));
        assert_eq!(api.moving_places(album, FILMS).unwrap().0, [dir.path().join("Record")]);
        assert!(api.moving_cover(album).is_none(), "nor does it turn the others on");
        assert!(api.moving_covers_setting(MOVES, "true"));
        let folders = |cover: Option<MovingCover>| cover.map(|cover| cover.folders().to_vec());
        let found = Some(vec![dir.path().join("Record")]);
        assert_eq!(folders(api.moving_cover(album)), found);
        choose(&mut api, Some("/chosen/cover.png"));
        assert!(api.moving_cover(album).is_none(), "the chosen one is what is seen");
        choose(&mut api, None);
        assert_eq!(folders(api.moving_cover(album)), found, "taking it away brings it back");
        assert!(api.moving_cover(-7).is_none(), "a record of a plugin has no folder");

        // The same record inside a disc image, in the same folder.
        let library = api.library().unwrap();
        let image = dir.path().join("Record").join("disc.iso").display().to_string();
        library.connection().execute("UPDATE tracks SET external_id = 'sacd:' || ?1 || '#1'", [&image]).unwrap();
        library.connection().execute("INSERT INTO roots(id, source_id, path) VALUES (1, ?1, 'root')", [source]).unwrap();
        library.connection().execute("INSERT INTO scanned_files(root_id, path, mtime, size, track_id, scanned_at, container)
            SELECT 1, external_id, 1, 1, id, 1, ?1 FROM tracks", [&image]).unwrap();
        assert_eq!(folders(api.moving_cover(album)), found, "the folder of the image");

        let library = api.library().unwrap();
        let other = library.source_edition(source, "other", "Other", "Artist", Some(2001)).unwrap();
        let beside = dir.path().join("Record").join("2.flac");
        library.connection().execute("INSERT INTO tracks(source_id, external_id, title, artist, album_id, duration_ms, added_at)
            VALUES (?1, ?2, 'Track', 'Artist', ?3, 1000, 1)", rusqlite::params![source, beside.to_str().unwrap(), other]).unwrap();
        assert!(api.moving_cover(album).is_none() && api.moving_cover(other).is_none(), "a folder two records share is of neither");
        for shared in ["cover.webp", "Covers/front.gif"] {
            let shared = dir.path().join("Record").join(shared);
            api.library().unwrap().connection().execute("UPDATE albums SET artwork_path = ?1", [shared.to_str().unwrap()]).unwrap();
            assert!(api.moving_cover(album).is_none(), "nor is the cover it was given from there");
        }
    }
}
