//! The walker thread: runs the walks the pages asked for, one at a time, so
//! one plugin never has two walks sharing its `walk` permit.
use super::super::worker::{self, PageSource};
use super::broker::{ADDRESS, FAILED, OPEN, Read, Shared, report, stable};
use super::store::CopyStore;
use super::walk::{self, Ended, Walk};
use crate::source_catalog::Catalog;
use serde_json::Value;
use std::{path::PathBuf, sync::Arc};

/// Clears the walker's flags however its thread ends, so the next `fill`
/// starts a new one. A panic drops the walk it was running and says so.
struct Watch<'a> {
    shared: &'a Shared,
    job: Option<(String, u64)>,
}

impl Drop for Watch<'_> {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        state.walker = false;
        state.running = None;
        if let Some((route, ticket)) = self.job.take().filter(|_| std::thread::panicking()) {
            state.walks.retain(|task| task.ticket != ticket);
            let failed = super::broker::progress(&route, None, 0, false, FAILED);
            for open in state.sessions.values_mut().filter(|open| open.route == route) {
                open.reply(failed.clone());
            }
        }
    }
}

pub(super) fn run(shared: Arc<Shared>, source: Arc<dyn PageSource>, catalog: Arc<Catalog>, path: PathBuf, boot: String) {
    let mut store: Option<CopyStore> = None;
    let mut watch = Watch { shared: &shared, job: None };
    loop {
        let (route, ticket) = {
            let mut state = shared.lock();
            loop {
                if state.shutdown {
                    return;
                }
                if let Some(task) = state.walks.front() {
                    let next = (task.route.clone(), task.ticket);
                    state.running = Some(next.1);
                    break next;
                }
                state = shared.wait(&shared.walk, state);
            }
        };
        watch.job = Some((route.clone(), ticket));
        #[cfg(test)]
        if shared.panic_walk.swap(false, std::sync::atomic::Ordering::SeqCst) {
            panic!("a walk panicked on purpose");
        }
        if store.is_none() {
            match CopyStore::open(&path) {
                Ok(opened) => store = Some(opened),
                Err(error) => eprintln!("collection copy: {error}"),
            }
        }
        // The epoch this walk starts from; its pages call again once it moves.
        let mut epoch = None;
        let last = match (&store, worker::route(&route)) {
            (None, _) => super::broker::progress(&route, None, 0, false, OPEN),
            (Some(_), Err(_)) => super::broker::progress(&route, None, 0, false, ADDRESS),
            (Some(store), Ok((plugin, params))) => {
                epoch = Some(catalog.collection_epochs(&plugin).0);
                // A mark still waiting is written now, before the walk counts
                // the marks it answers for: the change that made it is older
                // than this walk. One queued later is the reader's, and stays.
                if shared.lock().marks.remove(&plugin) {
                    if let Err(failure) = store.mark_stale(&plugin) {
                        eprintln!("collection copy: {failure}");
                    }
                }
                let plan = Walk { route: route.clone(), plugin, params };
                let alive = || {
                    let state = shared.lock();
                    !state.shutdown && state.walks.iter().any(|task| task.ticket == ticket)
                };
                let mut progress = |_: usize| deliver(&shared, &route, report(store, &route, false, ""));
                let ended = walk::walk(&plan, store, &*source, &catalog, &boot, &alive, &mut progress);
                match ended {
                    Ended::Updating => report(store, &route, true, ""),
                    Ended::Failed(message) => report(store, &route, false, &stable(message)),
                    Ended::Complete | Ended::Limited | Ended::Cancelled => report(store, &route, false, ""),
                }
            }
        };
        // The last progress is queued under the lock that ends the walk, so a
        // page that sees it no longer walking already holds that progress.
        let mut state = shared.lock();
        state.running = None;
        let owners = state.walks.iter().find(|task| task.ticket == ticket).map(|task| task.owners.clone()).unwrap_or_default();
        state.walks.retain(|task| task.ticket != ticket);
        if state.shutdown {
            return;
        }
        for session in owners {
            if let Some(open) = state.sessions.get_mut(&session) {
                open.walked = epoch;
            }
        }
        deliver_locked(&shared, &mut state, &route, last);
    }
}

/// Sends a progress to every page on the route, and has the reader count again.
fn deliver(shared: &Shared, route: &str, progress: Value) {
    let mut state = shared.lock();
    if state.shutdown {
        return;
    }
    deliver_locked(shared, &mut state, route, progress);
}

fn deliver_locked(shared: &Shared, state: &mut super::broker::State, route: &str, progress: Value) {
    for open in state.sessions.values_mut().filter(|open| open.route == route) {
        open.reply(progress.clone());
    }
    let recount = Read::Recount(route.to_string());
    if state.reader && !state.reads.iter().any(|read| matches!(read, Read::Recount(other) if other == route)) {
        state.reads.push_back(recount);
        shared.read.notify_all();
    }
}
