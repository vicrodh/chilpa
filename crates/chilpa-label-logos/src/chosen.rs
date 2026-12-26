//! The logos the listener chose, and the labels whose logo they took away.
//! They are theirs, so they live with their data and never with the caches,
//! and what is found by itself never touches them.
use crate::ground;
use rusqlite::{params, Connection, OptionalExtension as _};
use std::{hash::{Hash, Hasher}, io::Read as _, path::{Path, PathBuf}, sync::Mutex, time::Duration};

/// A logo is a small picture; past this it is something else.
const LARGEST: u64 = 32 * 1024 * 1024;

/// What the listener decided about a label's logo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// This picture, on a ground of its own.
    Logo(PathBuf),
    /// None, until they look for one again.
    Removed,
}

/// Why a choice was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused { Unreadable, TooLarge, NotAPicture, NotKept }

/// The pictures and the small database that says whose each one is, in one
/// folder. Nothing is created before the first choice.
pub struct Chosen { folder: PathBuf, db: Mutex<Option<Connection>> }

impl Chosen {
    pub fn new(folder: PathBuf) -> Self { Self { folder, db: Mutex::new(None) } }

    /// What the listener decided about the label, if anything.
    pub fn get(&self, name: &str) -> Option<Choice> {
        match self.said(name)? {
            file if file.is_empty() => Some(Choice::Removed),
            // One deleted behind Chilpa's back is as none chosen.
            file => Some(self.folder.join(file)).filter(|path| path.is_file()).map(Choice::Logo),
        }
    }

    /// Gives the label the picture at `picked`, set on a ground and copied.
    /// Whether it changed.
    pub fn choose(&self, name: &str, picked: &Path) -> Result<bool, Refused> {
        if key(name).is_empty() { return Ok(false); }
        let logo = ground::grounded_large(&read(picked)?).ok_or(Refused::Unreadable)?;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        logo.hash(&mut hasher);
        let file = format!("{:016x}.jpg", hasher.finish());
        let path = self.folder.join(&file);
        if path.is_file() { return self.say(name, Some(&file)); }
        let part = path.with_extension("part");
        let written = std::fs::create_dir_all(&self.folder).and_then(|()| std::fs::write(&part, &logo)).and_then(|()| std::fs::rename(&part, &path));
        if written.is_err() {
            let _ = std::fs::remove_file(&part);
            return Err(Refused::NotKept);
        }
        // The file is new, so the label shows something else even if its name was already written.
        self.say(name, Some(&file)).map(|_| true).inspect_err(|_| self.drop_unused(&file))
    }

    /// Shows none for the label. Whether it changed.
    pub fn remove(&self, name: &str) -> Result<bool, Refused> {
        if key(name).is_empty() { return Ok(false); }
        self.say(name, Some(""))
    }

    /// Leaves the label as one never decided about: its logo may be looked
    /// for. Whether it changed.
    pub fn forget(&self, name: &str) -> Result<bool, Refused> {
        if !self.index().exists() { return Ok(false); }
        self.say(name, None)
    }

    fn index(&self) -> PathBuf { self.folder.join("logos.db") }

    fn with<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> rusqlite::Result<T> {
        let mut db = self.db.lock().unwrap_or_else(|error| error.into_inner());
        if db.is_none() {
            let _ = std::fs::create_dir_all(&self.folder);
            let opened = Connection::open(self.index())?;
            opened.busy_timeout(Duration::from_millis(250))?;
            opened.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA cache_size = -512;
                CREATE TABLE IF NOT EXISTS logos(name TEXT PRIMARY KEY, file TEXT NOT NULL) WITHOUT ROWID;")?;
            *db = Some(opened);
        }
        work(db.as_ref().expect("it was just opened"))
    }

    /// The file written for the label, empty when its logo was taken away.
    fn said(&self, name: &str) -> Option<String> {
        // Nothing is created for who never chose one.
        if !self.index().exists() { return None; }
        self.with(|db| db.prepare_cached("SELECT file FROM logos WHERE name = ?1")?.query_row([key(name)], |row| row.get(0)).optional()).ok()?
    }

    /// Writes the label's file, or takes its row away; the picture it had goes
    /// when no label shows it any more. Whether it changed.
    fn say(&self, name: &str, file: Option<&str>) -> Result<bool, Refused> {
        let before = self.said(name);
        if before.as_deref() == file { return Ok(false); }
        self.with(|db| match file {
            Some(file) => db.execute("INSERT OR REPLACE INTO logos(name, file) VALUES (?1, ?2)", params![key(name), file]),
            None => db.execute("DELETE FROM logos WHERE name = ?1", [key(name)]),
        }).map_err(|_| Refused::NotKept)?;
        if let Some(before) = before { self.drop_unused(&before); }
        Ok(true)
    }

    fn drop_unused(&self, file: &str) {
        if file.is_empty() { return; }
        let used = self.with(|db| db.query_row("SELECT EXISTS(SELECT 1 FROM logos WHERE file = ?1)", [file], |row| row.get::<_, bool>(0)));
        if matches!(used, Ok(false)) { let _ = std::fs::remove_file(self.folder.join(file)); }
    }
}

/// Two spellings of a label that differ in capitals are one, as in the list.
fn key(name: &str) -> String { name.trim().to_lowercase() }

/// The bytes of a picture of a kind the window draws.
fn read(picked: &Path) -> Result<Vec<u8>, Refused> {
    let file = std::fs::File::open(picked).map_err(|_| Refused::Unreadable)?;
    let mut bytes = Vec::new();
    file.take(LARGEST + 1).read_to_end(&mut bytes).map_err(|_| Refused::Unreadable)?;
    if bytes.len() as u64 > LARGEST { return Err(Refused::TooLarge); }
    match image::guess_format(&bytes) {
        Ok(image::ImageFormat::Jpeg | image::ImageFormat::Png | image::ImageFormat::WebP) => Ok(bytes),
        _ => Err(Refused::NotAPicture),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};

    fn picture(folder: &Path, name: &str, width: u32, height: u32, ink: [u8; 4]) -> PathBuf {
        let path = folder.join(name);
        // Clear edges around the ink, as a logo comes.
        let logo = RgbaImage::from_fn(width, height, |x, y| Rgba(if x > 0 && y > 0 && x + 1 < width && y + 1 < height { ink } else { [0; 4] }));
        logo.save_with_format(&path, ImageFormat::Png).unwrap();
        path
    }
    fn shown(chosen: &Chosen, name: &str) -> PathBuf {
        match chosen.get(name) { Some(Choice::Logo(path)) => path, other => panic!("{other:?}") }
    }
    fn pictures(folder: &Path) -> usize {
        std::fs::read_dir(folder).unwrap().filter(|entry| entry.as_ref().unwrap().path().extension().is_some_and(|extension| extension == "jpg")).count()
    }

    #[test]
    fn a_chosen_logo_is_a_copy_that_the_next_run_has_whatever_the_capitals() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("logos");
        let chosen = Chosen::new(folder.clone());
        assert_eq!(chosen.get("Édition"), None);
        assert_eq!(chosen.forget("Édition"), Ok(false));
        assert!(!folder.exists(), "reading creates nothing");
        let picked = picture(temp.path(), "picked.png", 60, 20, [200, 0, 0, 255]);
        assert_eq!(chosen.choose("Édition", &picked), Ok(true));
        assert_eq!(chosen.choose(" ÉDITION ", &picked), Ok(false), "the same picture changes nothing");
        std::fs::remove_file(&picked).unwrap();
        let kept = shown(&Chosen::new(folder), "éDITION");
        assert!(kept.is_file(), "the copy does not depend on the one picked");
    }

    #[test]
    fn a_removed_logo_stays_away_until_it_is_looked_for_again() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("logos");
        let chosen = Chosen::new(folder.clone());
        assert_eq!(chosen.remove("Blue Note"), Ok(true), "one found by itself is taken away too");
        assert_eq!(chosen.remove("Blue Note"), Ok(false));
        assert_eq!(Chosen::new(folder.clone()).get("blue note"), Some(Choice::Removed));
        assert_eq!(chosen.get("ECM"), None);
        assert_eq!(chosen.forget("Blue Note"), Ok(true));
        assert_eq!(Chosen::new(folder).get("Blue Note"), None);
    }

    #[test]
    fn a_picture_no_label_shows_any_more_goes() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("logos");
        let chosen = Chosen::new(folder.clone());
        let red = picture(temp.path(), "red.png", 60, 20, [200, 0, 0, 255]);
        let blue = picture(temp.path(), "blue.png", 60, 20, [0, 0, 200, 255]);
        chosen.choose("One", &red).unwrap();
        chosen.choose("Two", &red).unwrap();
        assert_eq!(pictures(&folder), 1);
        chosen.choose("One", &blue).unwrap();
        assert_eq!(pictures(&folder), 2, "the other label still shows it");
        chosen.remove("Two").unwrap();
        assert_eq!(pictures(&folder), 1);
        assert!(shown(&chosen, "One").is_file());
    }

    #[test]
    fn what_is_not_a_picture_is_refused_and_the_choice_stays() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("logos");
        let chosen = Chosen::new(folder);
        chosen.choose("One", &picture(temp.path(), "red.png", 60, 20, [200, 0, 0, 255])).unwrap();
        let before = chosen.get("One");
        let file = |name: &str, bytes: &[u8]| { let path = temp.path().join(name); std::fs::write(&path, bytes).unwrap(); path };
        let cut = std::fs::read(picture(temp.path(), "cut.png", 60, 20, [0, 0, 0, 255])).unwrap();
        assert_eq!(chosen.choose("One", &file("notes.png", b"not a picture")), Err(Refused::NotAPicture));
        assert_eq!(chosen.choose("One", &file("cut.png", &cut[..40])), Err(Refused::Unreadable));
        assert_eq!(chosen.choose("One", &temp.path().join("missing.png")), Err(Refused::Unreadable));
        let large = temp.path().join("large.png");
        std::fs::File::create(&large).unwrap().set_len(LARGEST + 1).unwrap();
        assert_eq!(chosen.choose("One", &large), Err(Refused::TooLarge));
        assert_eq!(chosen.choose("  ", &large), Ok(false), "no label, nothing to keep");
        assert_eq!(chosen.get("One"), before);
    }

    #[test]
    fn a_large_picture_is_kept_large_enough_to_be_seen_whole_and_a_small_one_is_not_blown_up() {
        let temp = tempfile::tempdir().unwrap();
        let chosen = Chosen::new(temp.path().join("logos"));
        for (width, height, expected) in [(60, 20, (480, 320)), (832, 100, (960, 640)), (4000, 400, (1440, 960))] {
            chosen.choose("One", &picture(temp.path(), "one.png", width, height, [255, 255, 255, 255])).unwrap();
            let kept = image::open(shown(&chosen, "One")).unwrap().into_rgb8();
            assert_eq!(kept.dimensions(), expected, "{width} x {height}");
            let dark = kept.get_pixel(2, 2).0;
            assert!(dark.iter().all(|channel| *channel < 60), "white ink is set on a dark ground: {dark:?}");
        }
    }
}
