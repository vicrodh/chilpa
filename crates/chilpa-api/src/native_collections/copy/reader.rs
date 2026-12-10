//! The reader thread: counts, rows, column choices, actions and whole-list
//! play, read from the copy. Every read looks the route's copy up again, so a
//! copy evicted or forgotten meanwhile reads as empty, never as another copy.
use super::super::projection;
use super::broker::{FAILED, GONE, OPEN, READ, REPLACED, Read, Shared, report, stable};
use super::store::{CopyMeta, CopyStore, Filters, MAX_ROWS};
use crate::source_catalog::{Catalog, collection_list::CHUNK, collection_window::Lease};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};

/// Rows per `rows` answer.
const ROWS: usize = 100;
const STALE: &str = "stale";

/// Clears the reader's flags however its thread ends, so the next request
/// starts a new one; a panic answers the request it was handling.
struct Watch<'a> {
    shared: &'a Shared,
    job: (u64, u64),
}

impl Drop for Watch<'_> {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        state.reader = false;
        state.reading = false;
        if std::thread::panicking() {
            let (session, request) = self.job;
            state.answer(session, json!({"request":request,"kind":"error","message":FAILED}));
        }
    }
}

pub(super) fn run(shared: Arc<Shared>, catalog: Arc<Catalog>, path: PathBuf) {
    let mut store: Option<CopyStore> = None;
    let mut watch = Watch { shared: &shared, job: (0, 0) };
    loop {
        let read = {
            let mut state = shared.lock();
            loop {
                if state.shutdown {
                    return;
                }
                if let Some(read) = state.reads.pop_front() {
                    state.reading = true;
                    break read;
                }
                state = shared.wait(&shared.read, state);
            }
        };
        watch.job = (read.session(), read.request());
        #[cfg(test)]
        if shared.panic_read.swap(false, std::sync::atomic::Ordering::SeqCst) {
            panic!("a read panicked on purpose");
        }
        if matches!(read, Read::Reap) {
            catalog.reap_collection_actions();
        } else {
            if store.is_none() {
                match CopyStore::open(&path) {
                    Ok(opened) => store = Some(opened),
                    Err(error) => eprintln!("collection copy: {error}"),
                }
            }
            match &store {
                Some(store) => Reader { shared: &shared, catalog: &catalog, store }.handle(read),
                None => error(&shared, read.session(), read.request(), OPEN),
            }
        }
        shared.lock().reading = false;
    }
}

fn error(shared: &Shared, session: u64, request: u64, message: &str) {
    shared.lock().answer(session, json!({"request":request,"kind":"error","message":message}));
}

struct Reader<'a> {
    shared: &'a Shared,
    catalog: &'a Arc<Catalog>,
    store: &'a CopyStore,
}

impl Reader<'_> {
    fn handle(&self, read: Read) {
        let (session, request) = (read.session(), read.request());
        let result = match read {
            Read::Select { session, request, window } => self.select(session, request, window),
            Read::Rows { session, request, first, limit } => self.rows(session, request, first, limit),
            Read::Column { session, request, field, search, cursor } => self.column(session, request, &field, &search, &cursor),
            Read::Action { session, request, position, reference, lease } => self.action(session, request, position, &reference, lease),
            Read::Play { session, request, position, reference, lease } => self.play(session, request, position, &reference, lease),
            Read::Recount(route) => self.recount(&route),
            Read::Forget(plugin) => self.forget(&plugin),
            Read::Stale(plugin) => {
                // A walk of the plugin may have written it first.
                let waiting = self.shared.lock().marks.remove(&plugin);
                if waiting {
                    if let Err(failure) = self.store.mark_stale(&plugin) {
                        eprintln!("collection copy: {failure}");
                    }
                }
                Ok(())
            }
            Read::Reap => Ok(()),
        };
        if let Err(failure) = result {
            if session != 0 {
                error(self.shared, session, request, &failure);
            }
        }
    }

    /// The page's route and filters as they are now; `None` once it closed.
    fn view(&self, session: u64) -> Option<(String, Filters)> {
        let state = self.shared.lock();
        state.sessions.get(&session).map(|open| (open.route.clone(), open.filters.clone()))
    }

    /// The route's copy now. A database error is a read failure, not a
    /// missing copy; it says so with a fixed message.
    fn copy(&self, route: &str) -> Result<Option<CopyMeta>, String> {
        self.store.meta(route).map_err(|failure| {
            eprintln!("collection copy: {failure}");
            READ.to_string()
        })
    }

    fn count(&self, meta: Option<&CopyMeta>, filters: &Filters) -> Result<usize, String> {
        match meta {
            Some(meta) => self.store.count(meta.id, filters).map_err(|failure| {
                eprintln!("collection copy: {failure}");
                READ.to_string()
            }),
            None => Ok(0),
        }
    }

    fn select(&self, session: u64, request: u64, window: Option<usize>) -> Result<(), String> {
        let Some((route, filters)) = self.view(session) else { return Ok(()) };
        let meta = self.copy(&route)?;
        let count = self.count(meta.as_ref(), &filters)?;
        // Windows start at multiples of `ROWS`, as the page asks for them.
        let window = match (window, &meta) {
            (Some(first), Some(meta)) if count > 0 => {
                let first = first.min(count - 1) / ROWS * ROWS;
                Some((first, self.window(meta, &filters, first, ROWS)?))
            }
            (Some(_), _) => Some((0, Vec::new())),
            (None, _) => None,
        };
        let progress = report(self.store, &route, false, "");
        #[cfg(test)]
        if let Some(hook) = self.shared.hook.lock().unwrap_or_else(|error| error.into_inner()).clone() {
            hook(self.shared);
        }
        let mut state = self.shared.lock();
        if let Some(open) = state.sessions.get_mut(&session) {
            // A page that moved to another route or filters meanwhile has a
            // newer count coming; this one would be wrong for it.
            if open.route == route && open.filters == filters {
                open.recount(request, count, window);
                open.reply(progress);
            } else {
                open.reply(json!({"request":request,"kind":"error","message":REPLACED}));
            }
        }
        Ok(())
    }

    /// The copy of a page's route is gone: its count drops to 0, once.
    fn gone(&self, session: u64, route: &str) {
        let progress = report(self.store, route, false, "");
        let mut state = self.shared.lock();
        if let Some(open) = state.sessions.get_mut(&session).filter(|open| open.count.is_some_and(|count| count > 0)) {
            open.recount(0, 0, None);
            open.reply(progress);
        }
    }

    /// Up to `limit` filtered rows from `first`, as the page shows them.
    fn window(&self, meta: &CopyMeta, filters: &Filters, first: usize, limit: usize) -> Result<Vec<Value>, String> {
        let rows = self.store.rows(meta.id, filters, first, limit.min(ROWS)).map_err(|failure| {
            eprintln!("collection copy: {failure}");
            READ.to_string()
        })?;
        Ok(rows
            .into_iter()
            .map(|(position, item)| {
                let mut row = projection::row(&item, format!("copy:{position}"), &meta.plugin);
                row["position"] = json!(position);
                row
            })
            .collect())
    }

    fn rows(&self, session: u64, request: u64, first: usize, limit: usize) -> Result<(), String> {
        let Some((route, filters)) = self.view(session) else { return Ok(()) };
        let rows = match self.copy(&route)? {
            Some(meta) => self.window(&meta, &filters, first, limit)?,
            None => {
                self.gone(session, &route);
                Vec::new()
            }
        };
        self.shared.lock().answer(session, json!({"request":request,"kind":"rows","first":first,"rows":rows}));
        Ok(())
    }

    fn column(&self, session: u64, request: u64, field: &str, search: &str, cursor: &str) -> Result<(), String> {
        let Some((route, filters)) = self.view(session) else { return Ok(()) };
        let mut answer = match self.copy(&route)? {
            Some(meta) => self.store.column(meta.id, &filters, field, search, cursor).map_err(|failure| {
                eprintln!("collection copy: {failure}");
                READ.to_string()
            })?,
            None => json!({"field":field,"search":search,"cursor":cursor,"items":[],"next":"","more":false,"error":""}),
        };
        answer["request"] = json!(request);
        answer["kind"] = json!("column");
        self.shared.lock().answer(session, answer);
        Ok(())
    }

    /// Drops the page's last lease (the next action replaces it).
    fn release(&self, session: u64) {
        let old = self.shared.lock().sessions.get_mut(&session).and_then(|open| open.action.take());
        if old.is_some() {
            drop(old);
            self.catalog.reap_collection_actions();
        }
    }

    /// Hands the lease to the page with its reply; a page that closed
    /// meanwhile gets neither, and the lease ends here.
    fn keep(&self, session: u64, lease: Lease, reply: Value) {
        let mut state = self.shared.lock();
        let unused = match state.sessions.get_mut(&session) {
            Some(open) => {
                open.reply(reply);
                open.action.replace(lease)
            }
            None => Some(lease),
        };
        drop(state);
        if unused.is_some() {
            drop(unused);
            self.catalog.reap_collection_actions();
        }
    }

    fn action(&self, session: u64, request: u64, position: usize, reference: &str, lease: u64) -> Result<(), String> {
        self.release(session);
        let Some((route, _)) = self.view(session) else { return Ok(()) };
        let meta = self.copy(&route)?.ok_or(GONE)?;
        // A walk run again may have put another item at this position.
        let item = self.store.item(meta.id, position).map_err(|_| READ.to_string())?;
        let Some(item) = item.filter(|item| item["ref"] == reference) else { return Err(STALE.into()) };
        let page = json!({"layout":"collection","items":[item]});
        let (lease, mut response) = self.catalog.collection_action(&meta.plugin, &page, 0, lease).map_err(stable)?;
        // The keys the collection window adds to its own actions.
        response["title"] = json!(projection::label(&page["items"][0]["title"], 256));
        response["artist"] = json!(projection::label(&page["items"][0]["artist"], 256));
        response["available"] = json!(page["items"][0]["available"] != false);
        self.keep(session, lease, json!({"request":request,"kind":"action","action":response}));
        Ok(())
    }

    /// Adopts the page's filtered tracks, read from the copy 500 at a time,
    /// as one list that plays from `position`. Only one chunk of items is
    /// held at once; the catalog keeps what it adopted.
    fn play(&self, session: u64, request: u64, position: usize, reference: &str, lease: u64) -> Result<(), String> {
        self.release(session);
        let Some((route, filters)) = self.view(session) else { return Ok(()) };
        let Some(meta) = self.copy(&route)? else { return Err(STALE.into()) };
        // The chosen row must be in the filtered list before any of it is adopted.
        let chosen = self.store.passing(meta.id, &filters, position).map_err(|_| READ.to_string())?;
        if !chosen.is_some_and(|item| item["kind"] == "track" && item["ref"] == reference) {
            return Err(STALE.into());
        }
        let mut list = self.catalog.collection_list(&meta.plugin, lease).map_err(stable)?;
        #[cfg(test)]
        self.shared.lists.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (mut after, mut taken, mut found) = (None, 0, false);
        while taken < MAX_ROWS {
            if self.view(session).is_none() {
                return Ok(());
            }
            let chunk = self
                .store
                .tracks_after(meta.id, &filters, after, CHUNK.min(MAX_ROWS - taken))
                .map_err(|_| READ.to_string())?;
            let Some(last) = chunk.last().map(|(at, _)| *at) else { break };
            let here = chunk.iter().position(|(at, _)| *at == position);
            if let Some(local) = here {
                // A re-walk may have put another item at this position.
                if chunk[local].1["ref"] != reference {
                    return Err(STALE.into());
                }
                found = true;
            }
            taken += chunk.len();
            after = Some(last);
            let items: Vec<Value> = chunk.into_iter().map(|(_, item)| item).collect();
            list.add(&items, here).map_err(stable)?;
        }
        if !found {
            return Err(STALE.into());
        }
        let (lease, mut response) = list.finish().map_err(stable)?;
        response["listed"] = json!(true);
        self.keep(session, lease, json!({"request":request,"kind":"play","action":response}));
        Ok(())
    }

    /// After the walk stored a page: each page on the route that asked for a
    /// count gets it again, with a new revision, even when it is the same,
    /// since a walk run again writes over rows in place. At most one per
    /// walked page and selected page.
    fn recount(&self, route: &str) -> Result<(), String> {
        let pages: Vec<(u64, Filters)> = {
            let state = self.shared.lock();
            state
                .sessions
                .iter()
                .filter(|(_, open)| open.selected && open.route == route)
                .map(|(id, open)| (*id, open.filters.clone()))
                .collect()
        };
        if pages.is_empty() {
            return Ok(());
        }
        let meta = self.copy(route)?;
        for (session, filters) in pages {
            let count = self.count(meta.as_ref(), &filters)?;
            #[cfg(test)]
            if let Some(hook) = self.shared.recount_hook.lock().unwrap_or_else(|error| error.into_inner()).clone() {
                hook(self.shared);
            }
            let mut state = self.shared.lock();
            // A page that changed filters meanwhile has its own count coming.
            if let Some(open) = state.sessions.get_mut(&session).filter(|open| open.route == route && open.filters == filters) {
                open.recount(0, count, None);
            }
        }
        Ok(())
    }

    fn forget(&self, plugin: &str) -> Result<(), String> {
        if let Err(failure) = self.store.forget(plugin) {
            eprintln!("collection copy: {failure}");
        }
        let routes: Vec<String> = {
            let state = self.shared.lock();
            let mut routes: Vec<String> = state
                .sessions
                .values()
                .filter(|open| crate::source_catalog::split(&open.route).0 == plugin)
                .map(|open| open.route.clone())
                .collect();
            routes.sort();
            routes.dedup();
            routes
        };
        for route in routes {
            self.recount(&route)?;
            let progress = report(self.store, &route, false, "");
            let mut state = self.shared.lock();
            for open in state.sessions.values_mut().filter(|open| open.route == route) {
                open.reply(progress.clone());
            }
        }
        Ok(())
    }
}
