//! A change of the list: made on the window's copy at once, written to the
//! library by the worker, in the order it was made.

use chilpa_library::store::blacklist::{BlacklistEntry, BlacklistKind};
use chilpa_library::Library;

/// One change of the list. Its key is the one the library keeps, so the
/// window's copy and the library answer the same to it.
#[derive(Clone, Debug)]
pub(super) enum Change {
    /// Puts an entry on its list; nothing when its key is already there.
    Add(BlacklistEntry),
    /// Takes the entry with that key off its list.
    Remove(BlacklistKind, String),
    /// Empties one list.
    Clear(BlacklistKind),
    /// Turns the lists on or off.
    Enable(bool),
}

impl Change {
    /// An entry to put on its list, with its key as the library keeps it.
    pub(super) fn add(mut entry: BlacklistEntry) -> Self {
        entry.key = entry.kind.stored(&entry.key);
        Change::Add(entry)
    }

    /// An entry to take off its list, by its key as the library keeps it.
    pub(super) fn remove(kind: BlacklistKind, key: &str) -> Self {
        Change::Remove(kind, kind.stored(key))
    }

    /// Writes it on that connection: the worker's, never the window's.
    pub(super) fn write(&self, lib: &Library) -> rusqlite::Result<()> {
        match self {
            Change::Add(entry) => lib.blacklist_add(entry).map(drop),
            Change::Remove(kind, key) => lib.blacklist_remove(*kind, key).map(drop),
            Change::Clear(kind) => lib.blacklist_clear(*kind).map(drop),
            Change::Enable(on) => lib.set_blacklist_enabled(*on),
        }
    }
}

/// A change on its way to the library, with what the window says if the
/// library does not take it.
pub(super) struct Queued {
    pub(super) change: Change,
    pub(super) failed: String,
}
