//! The covers of playlists and records, chosen and made, through the facade
//! and its real database in a profile of its own.
use chilpa_api::cover_maker::{fallback, first, Layout, Place};
use chilpa_api::{finish_cover, Chilpa, CoverOf};
use chilpa_library::Library;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// The profile is the process's: one test at a time has it.
static PROFILE: Mutex<()> = Mutex::new(());

struct Fixture { api: Chilpa, lib: Library, dir: tempfile::TempDir, _profile: MutexGuard<'static, ()> }

impl Fixture {
    /// Two records, each with its picture and one track.
    fn new() -> Self {
        let profile = PROFILE.lock().unwrap_or_else(|error| error.into_inner());
        let dir = tempfile::tempdir().unwrap();
        for kind in ["DATA", "CONFIG", "CACHE", "STATE"] { std::env::set_var(format!("XDG_{kind}_HOME"), dir.path().join(kind)); }
        let lib = Library::open(&Library::default_path()).unwrap();
        let local = lib.source_id("local", "default").unwrap();
        for id in 1..=2 {
            let cover = picture(dir.path(), &format!("cover-{id}.png"), id as u8 * 60);
            lib.connection().execute("INSERT INTO albums(id, title, album_artist, artwork_path) VALUES (?1, ?2, 'Band', ?3)",
                rusqlite::params![id, format!("Record {id}"), cover.to_str()]).unwrap();
            lib.connection().execute("INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, duration_ms, added_at) VALUES (?1, ?2, ?3, 'Song', 'Band', ?1, 1000, 1)",
                rusqlite::params![id, local, format!("/track-{id}.flac")]).unwrap();
        }
        Self { api: Chilpa::new(), lib, dir, _profile: profile }
    }

    fn picture(&self, name: &str, shade: u8) -> PathBuf { picture(self.dir.path(), name, shade) }

    fn playlist(&mut self, name: &str) -> i64 {
        let id = self.api.create_playlist(name).unwrap();
        assert_eq!(self.api.add_track_ids_to_playlist(id, &[1, 2]).added, 2);
        id
    }

    fn make(&mut self, of: CoverOf, shade: u8) -> String {
        let subject = self.api.cover_subject(of);
        let recipe = first(&subject.title, &subject.covers, &fallback());
        let drawn = self.picture(&format!("drawn-{shade}.png"), shade);
        assert!(self.api.keep_made_cover(of, &recipe, &drawn));
        match of {
            CoverOf::Playlist(id) => self.api.playlist(id).unwrap().artwork_path,
            CoverOf::Album(id) => self.api.album(id).unwrap().artwork_path,
            CoverOf::Collection(_) => unreachable!("in collection_covers.rs"),
        }
    }
}

fn picture(dir: &Path, name: &str, shade: u8) -> PathBuf {
    let path = dir.join(name);
    image::RgbImage::from_pixel(4, 4, image::Rgb([shade, 30, 200])).save(&path).unwrap();
    path
}

#[test]
fn a_cover_is_made_of_the_records_of_a_playlist_and_opens_again_as_it_was_left() {
    let mut f = Fixture::new();
    let id = f.playlist("Night Drive");
    let subject = f.api.cover_subject(CoverOf::Playlist(id));
    assert_eq!((subject.title.as_str(), subject.covers.len(), &subject.recipe), ("Night Drive", 2, &None));
    assert!(!f.api.cover_editable(CoverOf::Playlist(id)) && !f.api.playlist_art_chosen(id));

    let mut recipe = first("Night Drive", &subject.covers, &fallback());
    recipe.place = Place::Top;
    let drawn = f.picture("drawn.png", 9);
    assert!(f.api.keep_made_cover(CoverOf::Playlist(id), &recipe, &drawn));
    std::fs::remove_file(&drawn).unwrap();
    let shown = f.api.playlist_display_covers(id);
    assert!(shown.len() == 1 && Path::new(&shown[0]).is_file(), "{shown:?}");
    assert!(f.api.cover_editable(CoverOf::Playlist(id)) && f.api.playlist_art_chosen(id));
    let again = f.api.cover_subject(CoverOf::Playlist(id));
    assert_eq!((again.recipe, again.covers), (Some(recipe), subject.covers), "and the cover made is none of its pictures");
}

#[test]
fn a_record_offers_its_own_cover_and_not_the_one_made_of_it() {
    let mut f = Fixture::new();
    let own = f.api.album(1).unwrap().artwork_path;
    assert!(!f.api.album_art_chosen(1));
    let made = f.make(CoverOf::Album(1), 80);
    assert_ne!(made, own);
    assert!(f.api.album_art_chosen(1), "one made here is one the listener chose");
    let subject = f.api.cover_subject(CoverOf::Album(1));
    assert_eq!((subject.covers, subject.title.as_str(), subject.artist.as_str()), (vec![own.clone()], "Record 1", "Band"));
    assert_eq!(subject.recipe.unwrap().layout, Layout::Full);
    let id = f.playlist("Mine");
    let offered = f.api.cover_subject(CoverOf::Playlist(id)).covers;
    assert!(offered.len() == 2 && offered.contains(&own), "a playlist that holds the record is offered the one it was made of: {offered:?}");
    assert!(f.api.choose_album_art(1, None));
    assert!(!f.api.album_art_chosen(1));
    assert_eq!(f.api.album(1).unwrap().artwork_path, own);
    assert!(!Path::new(&made).exists(), "the file goes");
}

/// The last thing done is what is seen: a cover made over one that moves
/// takes its place, and the moving one is back when it is taken off.
#[test]
fn a_cover_made_for_a_record_stands_over_its_moving_one_until_it_is_taken_off() {
    let mut f = Fixture::new();
    f.lib.connection().execute("UPDATE tracks SET external_id = '/one/track-1.flac' WHERE id = 1", []).unwrap();
    assert!(f.api.adjust("appearance.movingCovers", "true"));
    assert!(f.api.moving_cover(1).is_some(), "its own folder is looked in");
    let rev = f.api.artwork_rev();
    f.make(CoverOf::Album(1), 80);
    assert!(f.api.moving_cover(1).is_none());
    assert!(f.api.artwork_rev() > rev, "and whatever shows it asks again");
    let rev = f.api.artwork_rev();
    assert!(f.api.choose_album_art(1, None));
    assert!(f.api.moving_cover(1).is_some() && f.api.artwork_rev() > rev);
}

#[test]
fn editing_a_playlist_leaves_its_cover_and_does_not_write_it_as_its_own() {
    let mut f = Fixture::new();
    let id = f.playlist("Mine");
    let made = f.make(CoverOf::Playlist(id), 120);
    assert!(f.api.update_playlist(id, "Ours", "Longer", &["night".into()], None));
    let playlist = f.api.playlist(id).unwrap();
    assert_eq!((playlist.name.as_str(), &playlist.artwork_path), ("Ours", &made));
    let stored = f.lib.playlists().unwrap();
    assert_eq!(stored.iter().find(|p| p.id == id).unwrap().artwork_path, None);
    assert!(f.api.choose_playlist_art(id, None));
    assert_eq!(f.api.playlist_display_covers(id).len(), 2, "its records' again");
    assert!(!f.api.choose_playlist_art(id, None), "nothing left to take away");
}

#[test]
fn a_file_goes_only_when_nobody_shows_it_and_its_recipe_with_it() {
    let mut f = Fixture::new();
    let (a, b) = (f.playlist("One"), f.playlist("Two"));
    let made = f.make(CoverOf::Playlist(a), 140);
    assert_eq!(f.make(CoverOf::Playlist(b), 140), made, "the same drawing is the same file");
    f.api.delete_playlist(a);
    assert!(Path::new(&made).is_file() && f.api.cover_editable(CoverOf::Playlist(b)));
    let next = f.make(CoverOf::Playlist(b), 160);
    assert!(!Path::new(&made).exists() && Path::new(&next).is_file(), "the one it replaced goes");
    assert_eq!(f.lib.cover_recipe(&made).unwrap(), None);
    f.api.delete_playlist(b);
    assert!(!Path::new(&next).exists());
}

#[test]
fn a_picture_kept_by_an_earlier_version_can_be_taken_away() {
    let mut f = Fixture::new();
    let old = f.picture("old.png", 200);
    let lib = &f.lib;
    let edit = chilpa_library::PlaylistEdit { name: "Old".into(), artwork_path: old.to_str().map(str::to_string), ..Default::default() };
    let id = lib.create_playlist_with(lib.source_id("local", "default").unwrap(), &edit).unwrap();
    assert!(f.api.playlist_art_chosen(id));
    assert!(f.api.choose_playlist_art(id, None));
    assert_eq!(f.api.playlist(id).unwrap().artwork_path, "");
    assert!(old.is_file(), "the listener's own file is not ours to delete");
}

#[test]
fn a_drawing_that_is_not_there_changes_nothing() {
    let mut f = Fixture::new();
    let id = f.playlist("Mine");
    let recipe = first("Mine", &[], &fallback());
    assert!(!f.api.keep_made_cover(CoverOf::Playlist(id), &recipe, &f.dir.path().join("missing.png")));
    assert!(!f.api.playlist_art_chosen(id));
    assert_eq!(finish_cover(&f.dir.path().join("missing.png")), None);
    let done = finish_cover(&f.picture("drawn.png", 20)).unwrap();
    assert_eq!(done.extension().unwrap(), "jpg");
    assert_eq!(image::open(done).unwrap().width(), 4);
}

#[test]
fn a_cover_for_a_playlist_that_is_gone_leaves_no_file() {
    let mut f = Fixture::new();
    let drawn = f.picture("drawn.png", 9);
    let recipe = first("Gone", &[], &fallback());
    assert!(!f.api.keep_made_cover(CoverOf::Playlist(9_999), &recipe, &drawn));
    let kept = f.dir.path().join("DATA/chilpa/artwork");
    assert_eq!(std::fs::read_dir(kept).map_or(0, |files| files.count()), 0);
}

/// Made of a picture the listener chose, a cover takes the place of that
/// choice, and the picture is still what it is made of.
#[test]
fn a_chosen_picture_stays_while_a_cover_made_of_it_is_kept() {
    let mut f = Fixture::new();
    let picked = f.picture("picked.png", 33);
    assert!(f.api.choose_album_art(1, Some(&picked)));
    let copy = f.api.album(1).unwrap().artwork_path;
    let subject = f.api.cover_subject(CoverOf::Album(1));
    assert!(subject.covers.contains(&copy));
    let mut recipe = first("Record 1", std::slice::from_ref(&copy), &fallback());
    recipe.place = Place::Top;
    let drawn = f.picture("drawn.png", 80);
    assert!(f.api.keep_made_cover(CoverOf::Album(1), &recipe, &drawn));
    let made = f.api.album(1).unwrap().artwork_path;
    assert!(Path::new(&copy).is_file(), "what it is made of stays");
    let again = f.api.cover_subject(CoverOf::Album(1));
    assert!(again.covers.contains(&copy) && again.recipe == Some(recipe));
    assert!(f.api.choose_album_art(1, None));
    assert!(!Path::new(&made).exists() && !Path::new(&copy).exists(), "and goes with the last cover made of it");
}

/// The same when it is the cover of a playlist that is made of it.
#[test]
fn a_picture_chosen_for_a_record_stays_while_a_playlist_has_a_cover_made_of_it() {
    let mut f = Fixture::new();
    let picked = f.picture("picked.png", 33);
    assert!(f.api.choose_album_art(1, Some(&picked)));
    let copy = f.api.album(1).unwrap().artwork_path;
    let id = f.playlist("Mine");
    assert!(f.api.cover_subject(CoverOf::Playlist(id)).covers.contains(&copy));
    f.make(CoverOf::Playlist(id), 90);
    assert!(f.api.choose_album_art(1, None));
    assert!(Path::new(&copy).is_file(), "the playlist's cover is made of it");
    f.api.delete_playlist(id);
    assert!(!Path::new(&copy).exists());
}
