//! The walker thread: runs the walks the pages asked for, one at a time, so
//! one plugin never has two walks sharing its `walk` permit.
use super::super::worker::{self, PageSource};
use super::broker::{ADDRESS, OPEN, Read, Shared, report, stable};
use super::store::CopyStore;
use super::walk::{self, Ended, Walk};
use crate::source_catalog::Catalog;
use serde_json::Value;
use std::{path::PathBuf, sync::Arc};

pub(super) fn run(shared: Arc<Shared>, source: Arc<dyn PageSource>, catalog: Arc<Catalog>, path: PathBuf, boot: String) {
    let mut store: Option<CopyStore> = None;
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
        if store.is_none() {
            match CopyStore::open(&path) {
                Ok(opened) => store = Some(opened),
                Err(error) => eprintln!("collection copy: {error}"),
            }
        }
        let last = match (&store, worker::route(&route)) {
            (None, _) => super::broker::progress(&route, None, 0, false, OPEN),
            (Some(_), Err(_)) => super::broker::progress(&route, None, 0, false, ADDRESS),
            (Some(store), Ok((plugin, params))) => {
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
        let mut state = shared.lock();
        state.running = None;
        state.walks.retain(|task| task.ticket != ticket);
        if state.shutdown {
            return;
        }
        drop(state);
        deliver(&shared, &route, last);
    }
}

/// Sends a progress to every page on the route, and has the reader count again.
fn deliver(shared: &Shared, route: &str, progress: Value) {
    let mut state = shared.lock();
    if state.shutdown {
        return;
    }
    for open in state.sessions.values_mut().filter(|open| open.route == route) {
        open.reply(progress.clone());
    }
    let recount = Read::Recount(route.to_string());
    if state.reader && !state.reads.iter().any(|read| matches!(read, Read::Recount(other) if other == route)) {
        state.reads.push_back(recount);
        shared.read.notify_all();
    }
}
