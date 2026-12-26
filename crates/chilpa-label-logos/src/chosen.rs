//! The logos the listener chose, and the labels whose logo they took away.
//! They are theirs, so they live with their data and never with the caches,
//! and what is found by itself never touches them.
use crate::ground;
use rusqlite::{params, Connection, OptionalExtension as _};
use std::{fs::File, hash::{Hash, Hasher}, io::{Read as _, Seek as _, SeekFrom, Write as _}, path::{Path, PathBuf}, sync::Mutex, time::Duration};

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
pub struct Chosen { folder: PathBuf, store: Mutex<Store> }

/// The database once it is open, and whether its last use failed.
#[derive(Default)]
struct Store { db: Option<Connection>, failing: bool }

impl Chosen {
    pub fn new(folder: PathBuf) -> Self { Self { folder, store: Mutex::default() } }

    /// What the listener decided about the label, if anything.
    pub fn get(&self, name: &str) -> Option<Choice> {
        match self.said(name) {
            // They may have taken it away: none is shown, rather than one they did not want.
            Err(_) => Some(Choice::Removed),
            Ok(file) if file.as_deref() == Some("") => Some(Choice::Removed),
            // One deleted or cut short behind Chilpa's back is as none chosen.
            Ok(file) => file.map(|file| self.folder.join(file)).filter(|path| whole(path)).map(Choice::Logo),
        }
    }

    /// Gives the label the picture at `picked`, set on a ground and copied.
    /// Whether it changed.
    pub fn choose(&self, name: &str, picked: &Path) -> Result<bool, Refused> {
        if key(name).is_empty() { return Ok(false); }
        let logo = ground::grounded_large(&read(picked)?)?;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        logo.hash(&mut hasher);
        let file = format!("{:016x}.jpg", hasher.finish());
        let path = self.folder.join(&file);
        // Compared, and not only looked for: a damaged one is written again.
        if std::fs::read(&path).is_ok_and(|kept| kept == logo) { return self.say(name, Some(&file)); }
        self.write(&path, &logo).map_err(|_| Refused::NotKept)?;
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
    pub fn forget(&self, name: &str) -> Result<bool, Refused> { self.say(name, None) }

    /// The picture is on the disk before it has its name, and the name before
    /// a row says it: a power cut leaves the one before or this one, whole.
    fn write(&self, path: &Path, logo: &[u8]) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.folder)?;
        let part = path.with_extension("part");
        let synced = File::create(&part).and_then(|mut file| file.write_all(logo).and_then(|()| file.sync_all()));
        #[cfg(test)]
        step("picture synced");
        synced.and_then(|()| std::fs::rename(&part, path)).inspect_err(|_| { let _ = std::fs::remove_file(&part); })?;
        #[cfg(test)]
        step("picture named");
        // Not every system syncs a folder; without it, the worst is a row whose picture is missing.
        let _ = File::open(&self.folder).and_then(|folder| folder.sync_all());
        #[cfg(test)]
        step("folder synced");
        Ok(())
    }

    fn index(&self) -> PathBuf { self.folder.join("logos.db") }

    fn with<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> rusqlite::Result<T> {
        let mut store = self.store.lock().unwrap_or_else(|error| error.into_inner());
        let done = self.opened(&mut store.db).and_then(work);
        if let Err(error) = &done {
            // Every card in sight reads it: told once, until it answers again.
            if !store.failing {
                eprintln!("chilpa-label-logos: the logos the listener chose could not be read or written: {error}");
                #[cfg(test)]
                step("failure logged");
            }
        }
        store.failing = done.is_err();
        done
    }

    fn opened<'a>(&self, db: &'a mut Option<Connection>) -> rusqlite::Result<&'a Connection> {
        if db.is_none() {
            let _ = std::fs::create_dir_all(&self.folder);
            let opened = Connection::open(self.index())?;
            opened.busy_timeout(Duration::from_millis(250))?;
            // FULL: a row lasts from the moment it is written, for the picture it replaces is deleted next.
            opened.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL; PRAGMA cache_size = -512;
                CREATE TABLE IF NOT EXISTS logos(name TEXT PRIMARY KEY, file TEXT NOT NULL) WITHOUT ROWID;")?;
            *db = Some(opened);
        }
        Ok(db.as_ref().expect("it was just opened"))
    }

    /// The file written for the label, empty when its logo was taken away.
    fn said(&self, name: &str) -> rusqlite::Result<Option<String>> {
        // Nothing is created for who never chose one.
        if matches!(self.index().try_exists(), Ok(false)) { return Ok(None); }
        self.with(|db| db.prepare_cached("SELECT file FROM logos WHERE name = ?1")?.query_row([key(name)], |row| row.get(0)).optional())
    }

    /// Writes the label's file, or takes its row away; the picture it had goes
    /// when no label shows it any more. Whether it changed.
    fn say(&self, name: &str, file: Option<&str>) -> Result<bool, Refused> {
        let before = self.said(name).map_err(|_| Refused::NotKept)?;
        if before.as_deref() == file { return Ok(false); }
        self.with(|db| match file {
            Some(file) => db.execute("INSERT OR REPLACE INTO logos(name, file) VALUES (?1, ?2)", params![key(name), file]),
            None => db.execute("DELETE FROM logos WHERE name = ?1", [key(name)]),
        }).map_err(|_| Refused::NotKept)?;
        #[cfg(test)]
        step("row written");
        if let Some(before) = before { self.drop_unused(&before); }
        Ok(true)
    }

    fn drop_unused(&self, file: &str) {
        if file.is_empty() { return; }
        let used = self.with(|db| db.query_row("SELECT EXISTS(SELECT 1 FROM logos WHERE file = ?1)", [file], |row| row.get::<_, bool>(0)));
        if !matches!(used, Ok(false)) { return; }
        let _ = std::fs::remove_file(self.folder.join(file));
        #[cfg(test)]
        step("old picture deleted");
    }
}

/// Two spellings of a label that differ in capitals are one, as in the list.
fn key(name: &str) -> String { name.trim().to_lowercase() }

/// Whether a kept picture is there to its last byte: a JPEG ends with a mark.
fn whole(path: &Path) -> bool {
    let mut end = [0; 2];
    File::open(path).and_then(|mut file| { file.seek(SeekFrom::End(-2))?; file.read_exact(&mut end) }).is_ok() && end == [0xff, 0xd9]
}

/// The bytes of a picture of a kind the window draws.
fn read(picked: &Path) -> Result<Vec<u8>, Refused> {
    let file = File::open(picked).map_err(|_| Refused::Unreadable)?;
    let mut bytes = Vec::new();
    file.take(LARGEST + 1).read_to_end(&mut bytes).map_err(|_| Refused::Unreadable)?;
    if bytes.len() as u64 > LARGEST { return Err(Refused::TooLarge); }
    match image::guess_format(&bytes) {
        Ok(image::ImageFormat::Jpeg | image::ImageFormat::Png | image::ImageFormat::WebP) => Ok(bytes),
        _ => Err(Refused::NotAPicture),
    }
}

// What was done, in its order: no test sees what a power cut would leave.
#[cfg(test)]
thread_local!(static STEPS: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) });
#[cfg(test)]
fn step(done: &'static str) { STEPS.with_borrow_mut(|steps| steps.push(done)); }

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
    fn a_picture_over_the_limits_is_said_to_be_too_large() {
        let temp = tempfile::tempdir().unwrap();
        let chosen = Chosen::new(temp.path().join("logos"));
        for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
            let wide = temp.path().join("wide");
            image::RgbImage::new(8193, 1).save_with_format(&wide, format).unwrap();
            assert_eq!(chosen.choose("One", &wide), Err(Refused::TooLarge), "{format:?}");
        }
        // Within the sides, and more pixels than are read at once.
        let heavy = temp.path().join("heavy");
        image::RgbImage::new(16, 16).save_with_format(&heavy, ImageFormat::Jpeg).unwrap();
        let mut bytes = std::fs::read(&heavy).unwrap();
        let frame = bytes.windows(2).position(|pair| pair == [0xff, 0xc0]).unwrap();
        bytes[frame + 5..frame + 9].copy_from_slice(&[0x1f, 0x40, 0x1f, 0x40]);
        std::fs::write(&heavy, bytes).unwrap();
        assert_eq!(chosen.choose("One", &heavy), Err(Refused::TooLarge));
    }

    #[test]
    fn a_damaged_copy_is_not_shown_and_choosing_the_picture_again_repairs_it() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("logos");
        let chosen = Chosen::new(folder.clone());
        let picked = picture(temp.path(), "picked.png", 60, 20, [200, 0, 0, 255]);
        chosen.choose("One", &picked).unwrap();
        chosen.choose("Two", &picked).unwrap();
        let kept = shown(&chosen, "One");
        let whole = std::fs::read(&kept).unwrap();
        for damaged in [&whole[..whole.len() / 2], &[], &vec![0; whole.len()]] {
            std::fs::write(&kept, damaged).unwrap();
            assert_eq!(chosen.get("One"), None, "{} bytes", damaged.len());
            assert_eq!(chosen.choose("One", &picked), Ok(true), "the page has to read it again");
            assert_eq!(std::fs::read(shown(&chosen, "One")).unwrap(), whole);
            assert_eq!(shown(&chosen, "Two"), kept, "whoever shares it has it back too");
            assert_eq!(chosen.choose("One", &picked), Ok(false));
        }
        // Damage that its ends do not tell.
        let mut spoiled = whole.clone();
        spoiled[whole.len() / 2] ^= 0xff;
        std::fs::write(&kept, &spoiled).unwrap();
        assert_eq!(chosen.choose("One", &picked), Ok(true));
        assert_eq!(std::fs::read(&kept).unwrap(), whole);
        assert_eq!(pictures(&folder), 1);
    }

    #[test]
    fn a_picture_is_on_the_disk_before_its_row_and_the_one_it_replaces_goes_last() {
        let temp = tempfile::tempdir().unwrap();
        let chosen = Chosen::new(temp.path().join("logos"));
        chosen.choose("One", &picture(temp.path(), "red.png", 60, 20, [200, 0, 0, 255])).unwrap();
        STEPS.take();
        chosen.choose("One", &picture(temp.path(), "blue.png", 60, 20, [0, 0, 200, 255])).unwrap();
        assert_eq!(STEPS.take(), ["picture synced", "picture named", "folder synced", "row written", "old picture deleted"]);
        // FULL: a row is on the disk when it is written, and not only at the next checkpoint.
        assert_eq!(chosen.with(|db| db.query_row("PRAGMA synchronous", [], |row| row.get::<_, i64>(0))), Ok(2));
    }

    #[test]
    fn a_store_that_cannot_be_read_brings_no_logo_back() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("logos");
        Chosen::new(folder.clone()).remove("Blue Note").unwrap();
        for entry in std::fs::read_dir(&folder).unwrap() { std::fs::remove_file(entry.unwrap().path()).unwrap(); }
        std::fs::write(folder.join("logos.db"), b"not a database, and long enough to be read as one".repeat(20)).unwrap();
        let chosen = Chosen::new(folder);
        assert_eq!(chosen.get("Blue Note"), Some(Choice::Removed));
        assert_eq!(chosen.forget("Blue Note"), Err(Refused::NotKept));
        assert_eq!(chosen.remove("Blue Note"), Err(Refused::NotKept));
        assert_eq!(chosen.choose("Blue Note", &picture(temp.path(), "red.png", 60, 20, [200, 0, 0, 255])), Err(Refused::NotKept));
        assert_eq!(chosen.get("Blue Note"), Some(Choice::Removed));
        assert_eq!(STEPS.take().into_iter().filter(|step| *step == "failure logged").count(), 1, "once, and not for every card");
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
