//! One edition catalog per library file in the process.
//!
//! Each connection used to build and keep its own copy, several megabytes on a
//! large library, and the process keeps several connections to one library
//! open. Connections to the same file now share a slot, and the catalog in it
//! answers any of them whose committed revision it was built from.
//!
//! Bound: one catalog per library file, plus the older ones a caller still
//! holds. Publishing a newer revision lets the older one go, and the slot goes
//! with the last connection that asked for it. Two connections that miss the
//! same new revision at once both build it; the first to publish is kept and
//! the other copy is dropped, so nobody waits for another's build.

use super::versions::VersionCatalog;
use rusqlite::Connection;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, Weak};

/// The slots of the library files some connection still reads, by canonical
/// path. An entry whose slot is gone leaves the next time a connection looks.
static SLOTS: LazyLock<Mutex<HashMap<PathBuf, Weak<Slot>>>> = LazyLock::new(Default::default);

/// The newest catalog a connection to this file published, with the revision
/// it was built from.
#[derive(Default)]
struct Slot(Mutex<Option<(i64, Arc<VersionCatalog>)>>);

impl Slot {
    fn current(&self) -> MutexGuard<'_, Option<(i64, Arc<VersionCatalog>)>> {
        // Nothing panics while holding it; a poisoned slot still holds a
        // catalog that was whole when it was put there.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A connection's way to its library file's slot, found the first time it
/// asks. A library in memory has a slot of its own.
#[derive(Default)]
pub(crate) struct SharedVersions(OnceCell<Arc<Slot>>);

impl SharedVersions {
    fn slot(&self, db: &Connection) -> &Slot {
        self.0.get_or_init(|| {
            let Some(path) = db.path().filter(|path| !path.is_empty()) else { return Arc::default() };
            let path = std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
            let mut slots = SLOTS.lock().unwrap_or_else(PoisonError::into_inner);
            slots.retain(|_, slot| slot.strong_count() > 0);
            if let Some(slot) = slots.get(&path).and_then(Weak::upgrade) { return slot; }
            let slot = Arc::<Slot>::default();
            slots.insert(path, Arc::downgrade(&slot));
            slot
        })
    }

    /// The catalog of this committed revision, when a connection built it.
    pub(crate) fn get(&self, db: &Connection, revision: i64) -> Option<Arc<VersionCatalog>> {
        let current = self.slot(db).current();
        current.as_ref().filter(|(kept, _)| *kept == revision).map(|(_, catalog)| Arc::clone(catalog))
    }

    /// Offers a catalog built on one committed snapshot of `revision` and
    /// returns the one to use: the one already there for the same revision,
    /// or this one. An older revision's catalog never replaces a newer one.
    pub(crate) fn publish(&self, db: &Connection, revision: i64, built: Arc<VersionCatalog>) -> Arc<VersionCatalog> {
        let mut current = self.slot(db).current();
        if let Some((kept, catalog)) = current.as_ref() {
            // Another connection built the same revision first. Ours is a
            // parameter, so it is freed after the lock is let go.
            if *kept == revision { return Arc::clone(catalog); }
            if *kept > revision { return built; }
        }
        let released = current.replace((revision, Arc::clone(&built)));
        drop(current);
        // Freeing a whole catalog takes a while: never under the lock.
        drop(released);
        built
    }
}
