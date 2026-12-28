//! The broker behind `NativeCollectionCopy`. It owns two threads: the walker
//! (`collection-copy-walk`) fills the copy, one walk at a time; the reader
//! (`collection-copy-read`) answers counts, rows, choices and actions. Each is
//! created the first time it has work, waits on its own `Condvar` when idle,
//! and ends when the broker drops. Each thread opens its own `CopyStore`.
//!
//! Lock order: the state lock is never held while the catalog lock is taken
//! (leases are dropped outside it), because the walk's permit wait asks
//! `alive()`, which takes the state lock, while it holds the catalog lock.
use super::super::worker::PageSource;
use super::store::{CopyStore, Filters};
use super::{reader, walk, walker};
use crate::source_catalog::{Catalog, collection_window::Lease};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicUsize, Ordering},
    },
};

pub(super) const OPEN: &str = "The collection copy could not be opened.";
pub const READ: &str = "The collection copy could not be read.";
pub(super) const FAILED: &str = "The collection could not be read.";
pub(super) const ADDRESS: &str = "The collection address is invalid.";
pub(super) const GONE: &str = "The selected item is no longer available.";
const LOADING: &str = "The source library is still loading. Please try again.";
/// Every message a copy can show. They are fixed, so that the window has a
/// text for each.
pub const SENTENCES: [&str; 10] = [walk::CHANGED, walk::STUCK, super::store::REMOVED, super::store::UNFILTERED, ADDRESS, GONE, LOADING, OPEN, READ, FAILED];
/// A code, not a message: a newer request took this one's place.
pub(super) const REPLACED: &str = "replaced";
/// `rows` windows a page may have waiting; past it the oldest is replaced.
const WINDOWS: usize = 4;

/// A message the window may show: one of a fixed set of sentences, so each
/// can be translated. Anything else (a plugin's own text, a database error)
/// is logged and shown as a plain failure.
pub(super) fn stable(message: String) -> String {
    if SENTENCES.contains(&message.as_str()) {
        message
    } else {
        eprintln!("collection copy: {}", chilpa_diagnostics::foreign(&message));
        FAILED.into()
    }
}

pub(super) enum Read {
    /// A count; with `window`, its answer carries the rows of the window
    /// that holds that row.
    Select { session: u64, request: u64, window: Option<usize> },
    Rows { session: u64, request: u64, first: usize, limit: usize },
    Column { session: u64, request: u64, field: String, search: String, cursor: String },
    Action { session: u64, request: u64, position: usize, reference: String, lease: u64 },
    Play { session: u64, request: u64, position: usize, reference: String, lease: u64 },
    /// Counts again for the pages on this route, after the walk stored rows.
    Recount(String),
    Forget(String),
    /// Marks a plugin's copies as changed here.
    Stale(String),
    /// Reclaims what a released lease adopted.
    Reap,
}

impl Read {
    pub(super) fn session(&self) -> u64 {
        match self {
            Read::Select { session, .. }
            | Read::Rows { session, .. }
            | Read::Column { session, .. }
            | Read::Action { session, .. }
            | Read::Play { session, .. } => *session,
            Read::Recount(_) | Read::Forget(_) | Read::Stale(_) | Read::Reap => 0,
        }
    }
    pub(super) fn request(&self) -> u64 {
        match self {
            Read::Select { request, .. }
            | Read::Rows { request, .. }
            | Read::Column { request, .. }
            | Read::Action { request, .. }
            | Read::Play { request, .. } => *request,
            Read::Recount(_) | Read::Forget(_) | Read::Stale(_) | Read::Reap => 0,
        }
    }
    /// A newer request of the same class replaces one still waiting; `rows`
    /// requests are told apart by their window.
    fn class(&self) -> (u8, usize) {
        match self {
            Read::Select { .. } => (0, 0),
            Read::Rows { first, .. } => (1, *first),
            Read::Column { .. } => (2, 0),
            Read::Action { .. } => (3, 0),
            Read::Play { .. } => (4, 0),
            Read::Recount(_) | Read::Forget(_) | Read::Stale(_) | Read::Reap => (5, 0),
        }
    }
    fn same(&self, other: &Read) -> bool {
        match (self, other) {
            (Read::Recount(a), Read::Recount(b)) | (Read::Forget(a), Read::Forget(b)) | (Read::Stale(a), Read::Stale(b)) => a == b,
            (Read::Reap, Read::Reap) => true,
            _ => self.session() != 0 && self.session() == other.session() && self.class() == other.class(),
        }
    }
}

/// One open page.
#[derive(Default)]
pub(super) struct Session {
    pub route: String,
    pub filters: Filters,
    /// A count was asked for: the reader sends it again when it changes.
    pub selected: bool,
    pub count: Option<usize>,
    pub revision: u64,
    /// The page wants its route walked: a walk run again when the
    /// collection changes after the last one it saw end.
    pub fill: bool,
    /// The collection epoch read when that walk started.
    pub walked: Option<u64>,
    pub replies: VecDeque<Value>,
    pub action: Option<Lease>,
    /// A lease the page pinned for an open preview; the next action leaves it.
    pub preview: Option<Lease>,
}

impl Session {
    pub(super) fn reply(&mut self, value: Value) {
        // An unrequested progress or count replaces the one still unread.
        if value["request"] == 0 {
            if let Some(at) = self.replies.iter().position(|old| old["request"] == 0 && old["kind"] == value["kind"]) {
                self.replies.remove(at);
            }
        }
        self.replies.push_back(value);
    }
    /// The count changed: a new revision, and a reply that says so, with
    /// the rows of one window (`first`, rows) when there is one.
    pub(super) fn recount(&mut self, request: u64, count: usize, window: Option<(usize, Vec<Value>)>) {
        self.count = Some(count);
        self.revision += 1;
        let revision = self.revision;
        let mut reply = json!({"request":request,"kind":"select","count":count,"revision":revision});
        if let Some((first, rows)) = window {
            reply["first"] = json!(first);
            reply["rows"] = Value::Array(rows);
        }
        self.reply(reply);
    }
}

/// A walk asked for by the pages in `owners`; it ends when none is left.
pub(super) struct Task {
    pub route: String,
    pub owners: BTreeSet<u64>,
    pub ticket: u64,
}

#[derive(Default)]
pub(super) struct State {
    pub serial: u64,
    pub ticket: u64,
    pub sessions: HashMap<u64, Session>,
    /// Walks in the order asked; the first is the one running.
    pub walks: VecDeque<Task>,
    pub running: Option<u64>,
    pub reads: VecDeque<Read>,
    /// Plugins whose copies are to be marked stale, until a thread writes it:
    /// the reader for its `Stale`, or the walker before a walk of that plugin,
    /// so a walk started by the change answers for its mark.
    pub marks: BTreeSet<String>,
    pub reading: bool,
    pub walker: bool,
    pub reader: bool,
    pub shutdown: bool,
}

impl State {
    /// Takes a page out; its leases are returned to be dropped outside the lock.
    pub(super) fn remove(&mut self, session: u64) -> Vec<Lease> {
        let leases = self.sessions.remove(&session).map(|open| open.action.into_iter().chain(open.preview).collect()).unwrap_or_default();
        self.reads.retain(|read| read.session() != session);
        self.leave(session, |_| true);
        leases
    }
    /// Takes `session` off the walks whose route passes `which`; a walk left
    /// without owners is dropped, which cancels it if it runs.
    pub(super) fn leave(&mut self, session: u64, which: impl Fn(&str) -> bool) {
        for task in self.walks.iter_mut().filter(|task| which(&task.route)) {
            task.owners.remove(&session);
        }
        self.walks.retain(|task| !task.owners.is_empty());
    }
    pub(super) fn answer(&mut self, session: u64, value: Value) {
        if let Some(open) = self.sessions.get_mut(&session) {
            open.reply(value);
        }
    }
}

#[derive(Default)]
pub(super) struct Shared {
    state: Mutex<State>,
    pub walk: Condvar,
    pub read: Condvar,
    /// Threads alive, for the tests that see them end.
    pub live: Arc<AtomicUsize>,
    /// Runs inside a `select`, between its count and its reply.
    #[cfg(test)]
    pub hook: Mutex<Option<Arc<dyn Fn(&Shared) + Send + Sync>>>,
    /// The next read, or the next walk, panics.
    #[cfg(test)]
    pub panic_read: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    pub panic_walk: std::sync::atomic::AtomicBool,
    /// Runs inside a recount, between its counts and its replies.
    #[cfg(test)]
    pub recount_hook: Mutex<Option<Arc<dyn Fn(&Shared) + Send + Sync>>>,
    /// Whole lists started for a list play.
    #[cfg(test)]
    pub lists: AtomicUsize,
}

impl Shared {
    pub(super) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }
    pub(super) fn wait<'a>(&self, wake: &Condvar, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        wake.wait(state).unwrap_or_else(|error| error.into_inner())
    }
}

struct Ended(Arc<AtomicUsize>);
impl Drop for Ended {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(crate) struct CopyBroker {
    pub(super) shared: Arc<Shared>,
    source: Arc<dyn PageSource>,
    catalog: Arc<Catalog>,
    path: PathBuf,
    boot: String,
}

impl CopyBroker {
    pub(super) fn with_source(source: Arc<dyn PageSource>, catalog: Arc<Catalog>, path: PathBuf, boot: String) -> Arc<Self> {
        Arc::new(Self { shared: Arc::default(), source, catalog, path, boot })
    }

    fn spawn(&self, name: &str, body: impl FnOnce() + Send + 'static) -> bool {
        let live = self.shared.live.clone();
        live.fetch_add(1, Ordering::SeqCst);
        let guard = Ended(live.clone());
        match std::thread::Builder::new().name(name.into()).spawn(move || {
            let _ended = guard;
            body()
        }) {
            Ok(_) => true,
            // The closure, and its guard, were dropped with the error.
            Err(error) => {
                eprintln!("collection copy: {error}");
                false
            }
        }
    }

    /// Queues a read, starting the reader the first time.
    pub(super) fn queue(&self, state: &mut State, read: Read) {
        if !state.reader {
            let (shared, catalog, path) = (self.shared.clone(), self.catalog.clone(), self.path.clone());
            state.reader = self.spawn("collection-copy-read", move || reader::run(shared, catalog, path));
            if !state.reader {
                let (session, request) = (read.session(), read.request());
                state.answer(session, json!({"request":request,"kind":"error","message":OPEN}));
                return;
            }
        }
        // Every request is answered: one that loses its place says so.
        let session = read.session();
        let mut replaced = Vec::new();
        state.reads.retain(|old| {
            let same = old.same(&read);
            if same {
                replaced.push(old.request());
            }
            !same
        });
        let window = matches!(read, Read::Rows { .. });
        state.reads.push_back(read);
        if window {
            let waiting = |read: &Read| read.session() == session && matches!(read, Read::Rows { .. });
            if state.reads.iter().filter(|read| waiting(read)).count() > WINDOWS {
                if let Some(at) = state.reads.iter().position(waiting) {
                    replaced.extend(state.reads.remove(at).map(|old| old.request()));
                }
            }
        }
        if session != 0 {
            for request in replaced {
                state.answer(session, json!({"request":request,"kind":"error","message":REPLACED}));
            }
        }
        self.shared.read.notify_all();
    }

    /// Starts or joins the walk of `route` for `session`.
    pub(super) fn walk(&self, state: &mut State, session: u64, route: &str) {
        if !state.walker {
            let (shared, source, catalog, path, boot) =
                (self.shared.clone(), self.source.clone(), self.catalog.clone(), self.path.clone(), self.boot.clone());
            state.walker = self.spawn("collection-copy-walk", move || walker::run(shared, source, catalog, path, boot));
            if !state.walker {
                state.answer(session, progress(route, None, 0, false, OPEN));
                return;
            }
        }
        state.leave(session, |other| other != route);
        if let Some(task) = state.walks.iter_mut().find(|task| task.route == route) {
            task.owners.insert(session);
        } else {
            state.ticket += 1;
            let ticket = state.ticket;
            state.walks.push_back(Task { route: route.to_string(), owners: BTreeSet::from([session]), ticket });
        }
        self.shared.walk.notify_all();
    }

    /// Walks `session`'s route again when its collection changed after the
    /// walk it last saw end. Memory only: the catalog lock is taken alone,
    /// never under the state lock.
    pub(super) fn refill(&self, session: u64) {
        let (route, walked) = {
            let state = self.shared.lock();
            let Some(open) = state.sessions.get(&session) else { return };
            let Some(walked) = open.walked.filter(|_| open.fill) else { return };
            if state.walks.iter().any(|task| task.owners.contains(&session)) {
                return;
            }
            (open.route.clone(), walked)
        };
        let plugin = crate::source_catalog::split(&route).0;
        if self.catalog.collection_epochs(plugin).0 == walked {
            return;
        }
        let mut state = self.shared.lock();
        let Some(open) = state.sessions.get_mut(&session) else { return };
        if open.fill && open.route == route && open.walked == Some(walked) {
            open.walked = None;
            self.walk(&mut state, session, &route);
        }
    }

    /// Marks a plugin's copies on disk as changed, on the reader thread;
    /// a mark already waiting takes the new one's place.
    pub(crate) fn stale(&self, plugin: &str) {
        let mut state = self.shared.lock();
        state.marks.insert(plugin.to_string());
        self.queue(&mut state, Read::Stale(plugin.to_string()));
    }

    /// Drops every copy of a plugin, after cancelling its walks.
    pub(crate) fn forget(&self, plugin: &str) {
        let mut state = self.shared.lock();
        state.walks.retain(|task| crate::source_catalog::split(&task.route).0 != plugin);
        self.queue(&mut state, Read::Forget(plugin.to_string()));
    }

    #[cfg(test)]
    pub(super) fn idle(&self) -> bool {
        let state = self.shared.lock();
        state.walks.is_empty() && state.running.is_none() && state.reads.is_empty() && !state.reading
    }
    #[cfg(test)]
    pub(super) fn threads(&self) -> usize {
        self.shared.live.load(Ordering::SeqCst)
    }
    #[cfg(test)]
    pub(super) fn live(&self) -> Arc<AtomicUsize> {
        self.shared.live.clone()
    }
}

impl Drop for CopyBroker {
    fn drop(&mut self) {
        let leases: Vec<Lease> = {
            let mut state = self.shared.lock();
            state.shutdown = true;
            state.walks.clear();
            state.reads.clear();
            let leases = state.sessions.values_mut().flat_map(|open| open.action.take().into_iter().chain(open.preview.take())).collect();
            state.sessions.clear();
            leases
        };
        drop(leases);
        self.shared.walk.notify_all();
        self.shared.read.notify_all();
    }
}

/// A `progress` reply from a copy's stored state.
pub(super) fn progress(route: &str, meta: Option<&super::store::CopyMeta>, loaded: usize, updating: bool, error: &str) -> Value {
    json!({"request":0,"kind":"progress","route":route,"loaded":loaded,
        "complete":meta.is_some_and(|meta| meta.complete),"limited":meta.is_some_and(|meta| meta.limited),
        "skipped":meta.map_or(0, |meta| meta.skipped),"updating":updating,"error":error})
}

/// The progress of a route as the copy holds it now: `loaded` is the rows it has.
pub(super) fn report(store: &CopyStore, route: &str, updating: bool, error: &str) -> Value {
    let meta = store.meta(route).ok().flatten();
    let loaded = meta.as_ref().and_then(|meta| store.count(meta.id, &Filters::new()).ok()).unwrap_or(0);
    progress(route, meta.as_ref(), loaded, updating, error)
}
