//! What the window says of a collection and its items, in the listener's
//! language.

use crate::model::Kind;
use crate::refs::Why;
use crate::store::StoreError;
use chilpa_i18n as i18n;

pub fn store_error(error: &StoreError) -> String {
    match error {
        StoreError::NoName => i18n::t(i18n::mark("A collection needs a name.")),
        StoreError::NoLastingReference => i18n::t(i18n::mark("This source does not keep a lasting address for it, so it cannot be in a collection.")),
        StoreError::Gone => i18n::t(i18n::mark("That collection is gone.")),
        StoreError::ItemGone => i18n::t(i18n::mark("That item is no longer in the collection.")),
        StoreError::Library(error) => i18n::t_args(i18n::mark("The collection could not be saved: {}"), &[&error.to_string()]),
    }
}

pub fn unread(error: &rusqlite::Error) -> String { i18n::t_args(i18n::mark("The collection could not be read: {}"), &[&error.to_string()]) }
pub(crate) fn unlisted(error: &rusqlite::Error) -> String { i18n::t_args(i18n::mark("The collections could not be read: {}"), &[&error.to_string()]) }
pub(crate) fn in_the_way(name: &str) -> String { i18n::t_args(i18n::mark("There is a file called “{}” there already."), &[name]) }
pub fn no_library() -> String { i18n::t(i18n::mark("the library is not open")) }
pub fn not_understood() -> String { i18n::t(i18n::mark("That could not be done with this collection.")) }
pub(crate) fn not_opened_now() -> String { i18n::t(i18n::mark("It cannot be opened now.")) }
pub(crate) fn no_record() -> String { i18n::t(i18n::mark("The album of this track is not known.")) }
pub(crate) fn local_library() -> String { i18n::t(i18n::mark("Local library")) }

/// What an item is. `release` tells a record's: "ep", "single" or anything.
pub(crate) fn label(kind: Kind, release: &str) -> String {
    match (kind, release) {
        (Kind::Track, _) => i18n::t(i18n::mark("Track")),
        (Kind::Album, "ep") => "EP".into(),
        (Kind::Album, "single") => i18n::t(i18n::mark("Single")),
        (Kind::Album, _) => i18n::t(i18n::mark("Album")),
        (Kind::Playlist, _) => i18n::t(i18n::mark("Playlist")),
        (Kind::Smart, _) => i18n::t(i18n::mark("Smart playlist")),
    }
}

/// How much a collection holds. The tracks only when all of them are known.
pub(crate) fn counted(items: usize, tracks: Option<u64>) -> String {
    let items = i18n::tf("{} item", "{} items", items as i64, &[&items.to_string()]);
    match tracks {
        Some(tracks) => format!("{items} · {}", i18n::tf("{} track", "{} tracks", tracks as i64, &[&tracks.to_string()])),
        None => items,
    }
}

/// Why an item of `source` cannot be played.
pub(crate) fn why(why: &Why, source: &str) -> String {
    match why {
        Why::Off if source.is_empty() => i18n::t(i18n::mark("Its source is turned off.")),
        Why::Off => i18n::t_args(i18n::mark("{} is turned off."), &[source]),
        Why::Gone => i18n::t(i18n::mark("It is no longer in the library.")),
        Why::Empty | Why::Hidden | Why::TimedOut => i18n::t(i18n::mark("It cannot be played now.")),
        Why::Failed(error) => error.clone(),
    }
}

/// How many of the items that did not play are named.
const NAMED: usize = 3;

pub(crate) fn nothing_plays() -> String { i18n::t(i18n::mark("Nothing in this collection can be played now.")) }

/// `titles` are the items of `total` that did not play.
pub(crate) fn not_opened(titles: &[String], total: usize) -> String {
    let mut names = titles[..titles.len().min(NAMED)].join(", ");
    if titles.len() > NAMED { names.push('…'); }
    i18n::t_args(i18n::mark("{} of {} items could not be opened: {}"), &[&titles.len().to_string(), &total.to_string(), &names])
}
