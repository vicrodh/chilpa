//! The pictures the listener gives a record, an artist or a playlist, as
//! files of ours: the copy that is kept (`files`), when it goes, and what a
//! cover made here is made of (`made`). Whose picture it is and what shows
//! it are the facade's; which choice names which file is the library's.
mod collection;
mod files;
mod made;

pub use collection::{collection_cover, collection_subject};
pub use files::{keep, suggested_name};
pub use made::{finished, made_here, palettes, record_pictures, subject, CoverOf, Subject, OFFERED, READ};

use chilpa_library::Library;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

/// Held while a file is kept and named, and while one nobody names goes: a
/// server's playlists are let go off the window's thread.
static FILES: Mutex<()> = Mutex::new(());

pub fn held() -> MutexGuard<'static, ()> { FILES.lock().unwrap_or_else(|error| error.into_inner()) }

/// Lets a file of `folder` go, with its recipe, once no choice names it. One
/// the listener keeps elsewhere is never touched.
pub fn let_go(lib: &Library, folder: &Path, path: &str) {
    let _held = held();
    if Path::new(path).starts_with(folder) && !lib.artwork_in_use(path).unwrap_or(true) {
        let _ = std::fs::remove_file(path);
        let _ = lib.forget_cover_recipe(path);
    }
}

/// Does what takes playlists of that source out of the library, and lets go
/// the covers the listener had chosen for the ones that went.
pub fn with_covers_of<T>(lib: &Library, folder: &Path, source: i64, work: impl FnOnce() -> T) -> T {
    let chosen = lib.playlist_artworks_of(source).unwrap_or_default();
    let done = work();
    for path in chosen { let_go(lib, folder, &path); }
    done
}
