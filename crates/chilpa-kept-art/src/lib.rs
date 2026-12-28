//! The pictures the listener gives a record, an artist or a playlist, as
//! files of ours: the copy that is kept (`files`), when it goes, and what a
//! cover made here is made of (`made`). Whose picture it is and what shows
//! it are the facade's; which choice names which file is the library's.
mod files;
mod made;

pub use files::{keep, suggested_name};
pub use chilpa_library::store::kept_files::{held, let_go};
pub use made::{finished, made_here, palettes, subject, Subject, OFFERED};

use chilpa_library::Library;
use std::path::Path;

/// Does what takes playlists of that source out of the library, and lets go
/// the covers the listener had chosen for the ones that went.
pub fn with_covers_of<T>(lib: &Library, folder: &Path, source: i64, work: impl FnOnce() -> T) -> T {
    let chosen = lib.playlist_artworks_of(source).unwrap_or_default();
    let done = work();
    for path in chosen { let_go(lib, folder, &path); }
    done
}
