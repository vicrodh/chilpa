//! A bounded on-disk copy of a plugin collection's rows, filled by a walk and
//! read by column filters, actions and whole-list play (ADR-018).
mod broker;
#[cfg(test)]
mod broker_tests;
mod reader;
mod store;
#[cfg(test)]
mod tests;
mod walk;
#[cfg(test)]
mod walk_tests;
mod walker;

use broker::{ADDRESS, Read, Session};
pub(crate) use broker::CopyBroker;
/// The sentence shown when the copy cannot be read, and all there are.
pub use broker::{READ as COPY_UNREAD, SENTENCES as COPY_SENTENCES};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::SystemTime,
};

/// Keys accepted per filtered column.
const KEYS: usize = 500;
/// Longest route, as the collection window allows.
const ROUTE: usize = 32768;
/// Lease ids name catalog shelves (`<plugin> _collection-action:<id>`), and
/// the collection window numbers its own from 1; copy leases start far above.
static LEASES: AtomicU64 = AtomicU64::new(1 << 62);

fn copies_path() -> PathBuf {
    chilpa_dirs::cache().join("collection-copies.sqlite")
}

impl CopyBroker {
    fn new(natives: Arc<crate::natives::Natives>, catalog: Arc<crate::source_catalog::Catalog>) -> Arc<Self> {
        // A copy without a revision is reused only by the process that walked it.
        let boot = format!(
            "{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos()
        );
        Self::with_source(Arc::new(super::worker::NativeSource(natives)), catalog, copies_path(), boot)
    }
}

/// Filters as QML's Tracks sheet sends them, in the store's shape: a field
/// maps to an array of string keys, and `favorite` to a boolean, which may
/// come as the keys `"true"`/`"false"` its column lists. Unknown fields go.
pub(super) fn normalize(filters: &Value) -> store::Filters {
    let mut normal = store::Filters::new();
    let Some(fields) = filters.as_object() else { return normal };
    for (field, wanted) in fields {
        if field == "favorite" {
            let has = |flag: bool| wanted.as_array().is_some_and(|keys| keys.iter().any(|key| *key == flag || *key == flag.to_string()));
            let flag = match wanted {
                Value::Bool(flag) => Some(*flag),
                _ => match (has(true), has(false)) {
                    (true, false) => Some(true),
                    (false, true) => Some(false),
                    _ => None,
                },
            };
            if let Some(flag) = flag {
                normal.insert(field.clone(), json!(flag));
            }
        } else if store::FIELDS.contains(&field.as_str()) {
            let keys: Vec<Value> = wanted.as_array().into_iter().flatten().filter(|key| key.is_string()).take(KEYS).cloned().collect();
            if !keys.is_empty() {
                normal.insert(field.clone(), Value::Array(keys));
            }
        }
    }
    normal
}

/// A page's handle on the copies. Every method is memory-only and returns at
/// once; answers arrive through `poll`, tagged with their request.
pub struct NativeCollectionCopy {
    broker: Arc<CopyBroker>,
    session: u64,
}

impl crate::Chilpa {
    fn copy_broker(&mut self) -> Arc<CopyBroker> {
        self.native_copies.get_or_insert_with(|| CopyBroker::new(self.natives.clone(), self.catalog.clone())).clone()
    }

    pub fn native_collection_copy(&mut self) -> NativeCollectionCopy {
        NativeCollectionCopy::new(self.copy_broker())
    }

    /// A removed plugin's copies go with it. With no broker and no file there
    /// is nothing to forget, and no thread is started for it.
    pub(crate) fn forget_collection_copies(&mut self, plugin: &str) {
        self.forget_collection_copies_at(plugin, &copies_path());
    }

    /// A plugin's collection changed here (a heart, expired pages): its
    /// copies on disk are walked again on their next visit, in any process.
    pub(crate) fn stale_collection_copies(&mut self, plugin: &str) {
        self.stale_collection_copies_at(plugin, &copies_path());
    }

    /// `stale_collection_copies` with the copy file at `path`.
    fn stale_collection_copies_at(&mut self, plugin: &str, path: &std::path::Path) {
        if self.native_copies.is_none() && !path.exists() {
            return;
        }
        self.copy_broker().stale(plugin);
    }

    /// `forget_collection_copies` with the copy file at `path`.
    fn forget_collection_copies_at(&mut self, plugin: &str, path: &std::path::Path) {
        if self.native_copies.is_none() && !path.exists() {
            return;
        }
        self.copy_broker().forget(plugin);
    }
}

impl NativeCollectionCopy {
    pub(super) fn new(broker: Arc<CopyBroker>) -> Self {
        Self { broker, session: 0 }
    }

    /// Runs `change` on this page's state, opening the page if it was closed.
    fn with<T>(&mut self, change: impl FnOnce(&CopyBroker, &mut broker::State, u64) -> T) -> T {
        let broker = self.broker.clone();
        let mut state = broker.shared.lock();
        if self.session == 0 || !state.sessions.contains_key(&self.session) {
            state.serial += 1;
            self.session = state.serial;
            state.sessions.insert(self.session, Session::default());
        }
        change(&broker, &mut state, self.session)
    }

    fn ask(&mut self, read: impl FnOnce(u64) -> Read) {
        self.with(|broker, state, session| broker.queue(state, read(session)));
    }

    /// Starts or joins the walk of `route`; `false` leaves it. A walk ends
    /// once no open page wants it, after the page in flight.
    pub fn fill(&mut self, route: &str, on: bool) {
        self.with(|broker, state, session| {
            if route.len() > ROUTE {
                state.answer(session, broker::progress(route, None, 0, false, ADDRESS));
            } else if on {
                if let Some(open) = state.sessions.get_mut(&session) {
                    open.route = route.to_string();
                    open.fill = true;
                }
                broker.walk(state, session, route);
            } else {
                if let Some(open) = state.sessions.get_mut(&session) {
                    open.fill = false;
                }
                state.leave(session, |other| other == route);
            }
        });
    }

    /// Filters the copy of `route` and counts what passes.
    pub fn select(&mut self, route: &str, filters: &Value, request: u64) {
        self.ask_select(route, filters, None, request);
    }

    /// `select`, whose answer also carries the rows of the window that
    /// holds row `first` (the last window when the count ends before it), so
    /// a page can show the new count and its rows together.
    pub fn select_at(&mut self, route: &str, filters: &Value, first: usize, request: u64) {
        self.ask_select(route, filters, Some(first), request);
    }

    fn ask_select(&mut self, route: &str, filters: &Value, window: Option<usize>, request: u64) {
        let filters = normalize(filters);
        self.with(|broker, state, session| {
            if let Some(open) = state.sessions.get_mut(&session) {
                open.route = route.chars().take(ROUTE).collect();
                open.filters = filters;
                open.selected = true;
            }
            broker.queue(state, Read::Select { session, request, window });
        });
    }

    pub fn rows(&mut self, first: usize, limit: usize, request: u64) {
        self.ask(|session| Read::Rows { session, request, first, limit });
    }

    pub fn column(&mut self, field: &str, search: &str, cursor: &str, request: u64) {
        let (field, search, cursor) = (field.to_string(), search.chars().take(256).collect(), cursor.chars().take(32).collect());
        self.ask(|session| Read::Column { session, request, field, search, cursor });
    }

    /// Adopts the item at `position`, if it is still `reference`; else
    /// the answer is the code "stale".
    pub fn action(&mut self, position: usize, reference: &str, lease: u64, request: u64) {
        let reference = reference.chars().take(4096).collect();
        self.ask(|session| Read::Action { session, request, position, reference, lease });
    }

    pub fn list_play(&mut self, position: usize, reference: &str, lease: u64, request: u64) {
        let reference = reference.chars().take(4096).collect();
        self.ask(|session| Read::Play { session, request, position, reference, lease });
    }

    /// A lease id no other page or window uses, for `action` and `list_play`.
    pub fn lease_id() -> u64 {
        LEASES.fetch_add(1, Ordering::Relaxed)
    }

    /// Whether a walk this page asked for is waiting or running. Once it is
    /// false, the walk's last progress is already waiting in `poll`. A page
    /// that fills, and whose collection changed (a heart, an expired page)
    /// since its last walk ended, starts the walk again here.
    pub fn walking(&self) -> bool {
        if self.session == 0 {
            return false;
        }
        self.broker.refill(self.session);
        self.broker.shared.lock().walks.iter().any(|task| task.owners.contains(&self.session))
    }

    /// Ends the lease taken from the page's state by `take`, outside the lock.
    fn end(&mut self, take: impl FnOnce(&mut Session) -> Option<crate::source_catalog::collection_window::Lease>) {
        if self.session == 0 {
            return;
        }
        let session = self.session;
        let broker = self.broker.clone();
        let lease = broker.shared.lock().sessions.get_mut(&session).and_then(take);
        if lease.is_some() {
            drop(lease);
            broker.queue(&mut broker.shared.lock(), Read::Reap);
        }
    }

    pub fn release_action(&mut self) {
        self.end(|open| open.action.take());
    }

    /// Keeps the action's lease `lease` for an open preview: the next action
    /// leaves it, and the preview it replaces ends.
    pub fn pin_action(&mut self, lease: u64) -> bool {
        let mut pinned = false;
        self.end(|open| {
            if !open.action.as_ref().is_some_and(|action| action.id == lease) {
                return None;
            }
            pinned = true;
            std::mem::replace(&mut open.preview, open.action.take())
        });
        pinned
    }

    pub fn release_preview(&mut self) {
        self.end(|open| open.preview.take());
    }

    pub fn poll(&mut self) -> Vec<Value> {
        if self.session == 0 {
            return Vec::new();
        }
        let mut state = self.broker.shared.lock();
        state.sessions.get_mut(&self.session).map(|open| open.replies.drain(..).collect()).unwrap_or_default()
    }

    /// Leaves the page: its walk stops unless another page wants it, its
    /// waiting reads go, and its lease ends.
    pub fn close(&mut self) {
        if self.session == 0 {
            return;
        }
        let session = std::mem::take(&mut self.session);
        let broker = self.broker.clone();
        let leases = broker.shared.lock().remove(session);
        if !leases.is_empty() {
            drop(leases);
            broker.queue(&mut broker.shared.lock(), Read::Reap);
        }
    }
}

impl Drop for NativeCollectionCopy {
    fn drop(&mut self) {
        self.close();
    }
}
