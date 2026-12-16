//! The library's half of the blacklist, kept away from the window: the
//! changes of the list, written in the order they were made, then what the
//! list hides written out again. A scan or a sync can hold the library's
//! write lock for seconds, and the rewrite itself takes a few hundred
//! milliseconds on a big library. One thread per flight, with a connection
//! of its own, opened as the grouping writer opens its own; it ends when the
//! flight is written, so nothing stays open between flights.

use super::change::Change;
use super::Blacklist;
use crate::servers::background::{retried, WAITS};
use chilpa_library::Library;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

/// How a flight's changes went: all written, or the first one the library
/// did not take and why. The ones after it were not tried.
pub(super) type Written = Result<(), (usize, String)>;

/// What a rewrite of the hidden tables left.
pub(super) struct Refreshed {
    /// The list is active or something is still hidden: a change of the
    /// library has to be looked at.
    pub(super) watching: bool,
    /// What the library hides is not what it hid before: the window reads
    /// again.
    pub(super) changed: bool,
}

/// What a flight says, in this order: its changes, then its rewrite.
pub(super) enum News {
    Written(Written),
    Refreshed(Result<Refreshed, String>),
}

/// The changes, in order, each waiting out another writer as the rewrite
/// does.
fn write(lib: &Library, changes: &[Change]) -> Written {
    for (at, change) in changes.iter().enumerate() {
        retried(
            "writing a change of the blacklist",
            &WAITS,
            chilpa_library::is_busy,
            || change.write(lib),
        )
        .map_err(|error| (at, error.to_string()))?;
    }
    Ok(())
}

/// The rewrite, on any connection: the list as the library holds it now,
/// the genre names it hides among all the library's names (hidden ones
/// included, or the next rewrite would not find them), and the hidden
/// tables written, again while another writer holds the library. What they
/// held before and after is compared, so a rewrite that changed nothing has
/// the window read nothing.
fn refresh(lib: &Library) -> Result<Refreshed, String> {
    let before = lib.blacklist_hidden_digest();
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
    let counts = retried(
        "refreshing what the blacklist hides",
        &WAITS,
        chilpa_library::is_busy,
        || lib.refresh_blacklist(&hidden),
    )
    .map_err(|error| error.to_string())?;
    let after = lib.blacklist_hidden_digest();
    let changed = match (before, after) {
        (Ok(before), Ok(after)) => before != after,
        _ => true,
    };
    Ok(Refreshed {
        watching: photo.active() || counts.names + counts.tracks + counts.albums > 0,
        changed,
    })
}

/// A flight on that connection: the changes, then the rewrite when asked,
/// each told as it ends.
pub(super) fn run(lib: &Library, changes: &[Change], rewrite: bool, tell: &mut dyn FnMut(News)) {
    tell(News::Written(write(lib, changes)));
    if rewrite {
        tell(News::Refreshed(refresh(lib)));
    }
}

/// Starts a flight on a thread of its own; what it says arrives in order,
/// and the thread ends. `None` when the thread could not start.
pub(super) fn start(path: PathBuf, changes: Vec<Change>, rewrite: bool) -> Option<Receiver<News>> {
    let (outbox, news) = channel();
    std::thread::Builder::new()
        .name("chilpa-blacklist".into())
        .spawn(move || {
            let opened = retried(
                "opening the library to write the blacklist",
                &WAITS,
                chilpa_library::is_busy,
                || Library::open_existing(&path),
            );
            match opened {
                Ok(lib) => run(&lib, &changes, rewrite, &mut |said| {
                    let _ = outbox.send(said);
                }),
                Err(error) => {
                    let error = error.to_string();
                    let written = if changes.is_empty() {
                        Ok(())
                    } else {
                        Err((0, error.clone()))
                    };
                    let _ = outbox.send(News::Written(written));
                    if rewrite {
                        let _ = outbox.send(News::Refreshed(Err(error)));
                    }
                }
            }
        })
        .ok()?;
    Some(news)
}
