//! The library's half of a refresh, kept away from the window. It takes the
//! library's write lock and rewrites the hidden tables: a scan or a sync can
//! hold that lock for seconds, and the rewrite itself takes a few hundred
//! milliseconds on a big library. One thread per refresh, with a connection
//! of its own, opened as the grouping writer opens its own; it ends when the
//! refresh is written, so nothing stays open between refreshes.

use super::Blacklist;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

/// What a refresh left: whether the list has to watch the library (it is
/// active, or something is still hidden).
pub(super) type Landed = Result<bool, String>;

/// The refresh itself, on any connection: the list as the library holds it
/// now, the genre names it hides among all the library's names (hidden ones
/// included, or the next refresh would not find them), and the hidden tables
/// written, again while another writer holds the library.
pub(super) fn refresh(lib: &chilpa_library::Library) -> Landed {
    let photo = Blacklist::read(lib).map_err(|error| error.to_string())?;
    let hidden: Vec<String> = if photo.active() && photo.blocks_genres() {
        let names = lib.all_genre_names().map_err(|error| error.to_string())?;
        names
            .into_iter()
            .filter(|name| photo.hides_genre(name))
            .collect()
    } else {
        Vec::new()
    };
    let counts = crate::servers::background::retried(
        "refreshing what the blacklist hides",
        &crate::servers::background::WAITS,
        chilpa_library::is_busy,
        || lib.refresh_blacklist(&hidden),
    )
    .map_err(|error| error.to_string())?;
    Ok(photo.active() || counts.names + counts.tracks + counts.albums > 0)
}

/// Starts one refresh on a thread of its own; its answer arrives once, and
/// the thread ends. `None` when the thread could not start.
pub(super) fn start(path: PathBuf) -> Option<Receiver<Landed>> {
    let (outbox, landed) = channel();
    std::thread::Builder::new()
        .name("chilpa-blacklist".into())
        .spawn(move || {
            let opened = crate::servers::background::retried(
                "opening the library to refresh the blacklist",
                &crate::servers::background::WAITS,
                chilpa_library::is_busy,
                || chilpa_library::Library::open_existing(&path),
            );
            let result = match opened {
                Ok(lib) => refresh(&lib),
                Err(error) => Err(error.to_string()),
            };
            let _ = outbox.send(result);
        })
        .ok()?;
    Some(landed)
}
