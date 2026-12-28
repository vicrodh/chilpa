//! The files of the pictures the listener chose, once nothing names them any
//! more. Whoever keeps one makes the copy; `artwork_in_use` says who names it.
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

/// Held while a file is kept and named, and while one nobody names goes:
/// some are let go off the window's thread, and the image picked may be one
/// of those.
static FILES: Mutex<()> = Mutex::new(());

pub fn held() -> MutexGuard<'static, ()> { FILES.lock().unwrap_or_else(|error| error.into_inner()) }

/// Removes a file of `folder`, with its recipe, once nothing names it. One the listener keeps
/// elsewhere is never touched, nor waited for. The pictures only that recipe used go too.
pub fn let_go(lib: &crate::Library, folder: &Path, path: &str) {
    if !Path::new(path).starts_with(folder) { return; }
    let _held = held();
    unused_go(lib, folder, vec![path.to_string()]);
}

/// Keeps what the cover at `path` is made of, and lets go the pictures that
/// only the recipe it had used. The guard is the one its file was kept under.
pub fn keep_recipe(_held: &MutexGuard<'static, ()>, lib: &crate::Library, folder: &Path, path: &str, recipe: &str) -> rusqlite::Result<()> {
    let before = lib.keep_cover_recipe(path, recipe)?;
    unused_go(lib, folder, before);
    Ok(())
}

/// Its caller holds the files.
fn unused_go(lib: &crate::Library, folder: &Path, mut paths: Vec<String>) {
    while let Some(path) = paths.pop() {
        if !Path::new(&path).starts_with(folder) || lib.artwork_in_use(&path).unwrap_or(true) { continue; }
        let _ = std::fs::remove_file(&path);
        paths.extend(lib.forget_cover_recipe(&path).unwrap_or_default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A folder of kept pictures and a library, with one picture kept in it
    /// that nothing names.
    fn one_unnamed() -> (tempfile::TempDir, PathBuf, String) {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("kept");
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("cover.png");
        std::fs::write(&path, b"a picture").unwrap();
        (dir, folder, path.display().to_string())
    }

    /// The listener picks the picture at the worst moment: when the library
    /// is being asked whether anything names it, and has not answered.
    #[test]
    fn a_file_picked_again_is_not_let_go_after_it_is_named() {
        const LONG: std::time::Duration = std::time::Duration::from_secs(20);
        let (dir, folder, path) = one_unnamed();
        let database = dir.path().join("library.db");
        let lib = crate::Library::open(&database).unwrap();
        let (asked, asking) = std::sync::mpsc::channel();
        let (named, naming) = std::sync::mpsc::channel();
        let window = std::thread::spawn({
            let (database, path) = (database.clone(), path.clone());
            move || {
                let lib = crate::Library::open_existing(&database).unwrap();
                asking.recv_timeout(LONG).expect("the library was asked");
                let _files = held();
                std::fs::write(&path, b"a picture").unwrap();
                assert!(lib.set_artist_artwork("Ana", Some(&path)).unwrap());
                let _ = named.send(());
            }
        });
        // The question reads this in place of the table, so the moment is
        // known. Without the lock the window is through before the answer.
        let naming = Mutex::new(naming);
        lib.db.create_scalar_function("asked", 0, rusqlite::functions::FunctionFlags::SQLITE_UTF8, move |_| {
            let free = FILES.try_lock().is_ok();
            asked.send(()).unwrap();
            if free { naming.lock().unwrap().recv_timeout(LONG).unwrap(); }
            Ok(false)
        }).unwrap();
        lib.db.execute_batch("CREATE TEMP VIEW artist_artwork AS SELECT NULL AS path WHERE asked()").unwrap();
        let_go(&lib, &folder, &path);
        window.join().unwrap();
        assert!(Path::new(&path).is_file());
    }

    #[test]
    fn a_kept_file_goes_when_nothing_names_it_and_no_other_does() {
        let (dir, folder, path) = one_unnamed();
        let lib = crate::Library::open(&dir.path().join("library.db")).unwrap();
        assert!(lib.set_artist_artwork("Ana", Some(&path)).unwrap());
        let_go(&lib, &folder, &path);
        assert!(Path::new(&path).is_file());
        assert!(lib.set_artist_artwork("Ana", None).unwrap());
        let_go(&lib, &dir.path().join("elsewhere"), &path);
        assert!(Path::new(&path).is_file(), "only a file of the folder");
        let_go(&lib, &folder, &path);
        assert!(!Path::new(&path).exists());
    }

    #[test]
    fn a_picture_two_covers_are_made_of_goes_with_the_second() {
        let (dir, folder, picture) = one_unnamed();
        let lib = crate::Library::open(&dir.path().join("library.db")).unwrap();
        let outside = dir.path().join("own.png");
        std::fs::write(&outside, b"the listener's").unwrap();
        let recipe = serde_json::json!({ "covers": [picture, outside] }).to_string();
        let made = ["one.jpg", "two.jpg"].map(|name| folder.join(name).display().to_string());
        for path in &made {
            std::fs::write(path, b"made").unwrap();
            keep_recipe(&held(), &lib, &folder, path, &recipe).unwrap();
        }
        let_go(&lib, &folder, &picture);
        let_go(&lib, &folder, &made[0]);
        assert!(!Path::new(&made[0]).exists() && Path::new(&picture).is_file(), "the other is made of it");
        let_go(&lib, &folder, &made[1]);
        assert!(!Path::new(&made[1]).exists() && !Path::new(&picture).exists());
        assert!(outside.is_file(), "only a file of the folder");
    }

    #[test]
    fn a_picture_left_out_of_a_recipe_goes_unless_something_names_it() {
        let (dir, folder, picture) = one_unnamed();
        let lib = crate::Library::open(&dir.path().join("library.db")).unwrap();
        let recipe = serde_json::json!({ "covers": [picture] }).to_string();
        keep_recipe(&held(), &lib, &folder, "/made.jpg", &recipe).unwrap();
        keep_recipe(&held(), &lib, &folder, "/made.jpg", &recipe).unwrap();
        assert!(Path::new(&picture).is_file(), "the same recipe again");
        assert!(lib.set_artist_artwork("Ana", Some(&picture)).unwrap());
        keep_recipe(&held(), &lib, &folder, "/made.jpg", "{}").unwrap();
        assert!(Path::new(&picture).is_file(), "it is an artist's");
        keep_recipe(&held(), &lib, &folder, "/made.jpg", &recipe).unwrap();
        lib.set_artist_artwork("Ana", None).unwrap();
        keep_recipe(&held(), &lib, &folder, "/made.jpg", "{}").unwrap();
        assert!(!Path::new(&picture).exists());
    }

    /// A server that went hands over thousands of these, while the listener
    /// may be choosing a cover.
    #[test]
    fn a_file_that_is_not_ours_does_not_wait_for_a_choice() {
        let (dir, folder, path) = one_unnamed();
        let _files = held();
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let lib = crate::Library::open(&dir.path().join("library.db")).unwrap();
            let_go(&lib, &folder.join("elsewhere"), &path);
            done.send(Path::new(&path).is_file()).unwrap();
        });
        assert_eq!(finished.recv_timeout(std::time::Duration::from_secs(20)), Ok(true));
    }
}
