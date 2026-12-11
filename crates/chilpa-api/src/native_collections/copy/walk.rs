//! The walk: reads a plugin collection page by page into its copy, holding
//! one of the plugin's native jobs (slot `walk`) only while a page is asked for.
use super::super::{
    projection,
    worker::{Failure, PageSource},
};
use super::store::{CopyMeta, CopyStore, FULL, MAX_ROWS};
use crate::source_catalog::{Catalog, collection_window};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};

/// Longest walk; what was read by then is kept as a limited copy.
const TIME_LIMIT: Duration = Duration::from_secs(10 * 60);
pub(super) const CHANGED: &str = "The collection changed while it was being read.";
pub(super) const STUCK: &str = "The collection keeps returning the same pages.";

pub(super) struct Walk {
    pub route: String,
    pub plugin: String,
    pub params: Value,
}

#[derive(Debug)]
pub(super) enum Ended {
    Complete,
    Limited,
    Cancelled,
    Updating,
    Failed(String),
}

pub(super) fn walk(
    walk: &Walk,
    store: &CopyStore,
    source: &dyn PageSource,
    catalog: &Arc<Catalog>,
    boot: &str,
    alive: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize),
) -> Ended {
    walk_within(walk, store, source, catalog, boot, alive, progress, TIME_LIMIT)
}

/// The walk with its time limit given, so a test need not wait for it.
#[allow(clippy::too_many_arguments)]
pub(super) fn walk_within(
    walk: &Walk,
    store: &CopyStore,
    source: &dyn PageSource,
    catalog: &Arc<Catalog>,
    boot: &str,
    alive: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize),
    limit: Duration,
) -> Ended {
    match read(walk, store, source, catalog, boot, alive, progress, Instant::now() + limit) {
        Ok(ended) | Err(ended) => ended,
    }
}

/// One page, under the walk's permit. The permit goes as soon as the page
/// arrives; a walk waiting for one gives up when `alive` turns false.
fn page(walk: &Walk, source: &dyn PageSource, catalog: &Arc<Catalog>, alive: &dyn Fn() -> bool, params: Value) -> Result<Value, Ended> {
    let permit = catalog.collection_permit(&walk.plugin, "walk", alive).ok_or(Ended::Cancelled)?;
    let answer = source.page(&walk.plugin, params);
    drop(permit);
    if !alive() {
        return Err(Ended::Cancelled);
    }
    let value = answer.map_err(|failure| match failure {
        Failure::Cancelled => Ended::Cancelled,
        Failure::Other(message) | Failure::Offline(message) | Failure::Stale(message, _) | Failure::Moved(message) => Ended::Failed(message),
    })?;
    collection_window::validate(&value).map_err(Ended::Failed)?;
    if value["stale_cursor"] == true {
        return Err(Ended::Failed(CHANGED.into()));
    }
    if let Some(message) = value["error"].as_str().filter(|message| !message.is_empty()) {
        return Err(Ended::Failed(message.to_string()));
    }
    Ok(value)
}

#[allow(clippy::too_many_arguments)]
fn read(
    walk: &Walk,
    store: &CopyStore,
    source: &dyn PageSource,
    catalog: &Arc<Catalog>,
    boot: &str,
    alive: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize),
    deadline: Instant,
) -> Result<Ended, Ended> {
    // Stamps are taken before the first page: a change during the walk
    // leaves an older stamp on the copy, and the next walk reads it again.
    let generation = source.generation(&walk.plugin);
    let epoch = catalog.collection_epochs(&walk.plugin).0;
    // The marks this walk answers for; one set after this stays for the next.
    let marks = store.meta(&walk.route).map_err(Ended::Failed)?.map_or(0, |old| old.stale);
    let mut params = walk.params.clone();
    params["refresh"] = json!(false);
    // Hashes of every cursor asked for, so a source that loops is caught.
    let mut seen = HashSet::new();
    if let Some(reference) = params["ref"].as_str() {
        seen.insert(projection::hash(reference.as_bytes()));
    }
    let mut wire = page(walk, source, catalog, alive, params)?;
    if wire["updating"] == true {
        return Ok(Ended::Updating);
    }
    let revision = projection::revision(&wire);
    if let Some(old) = store.meta(&walk.route).map_err(Ended::Failed)? {
        let same = old.revision == revision && (revision.is_some() || (old.boot == boot && old.generation == generation));
        // Epochs count up from 1 in each process, so another boot's epoch
        // says nothing here; a change it made survives as a stale mark.
        let unchanged = old.stale == 0 && (old.boot != boot || old.epoch == epoch);
        if old.complete && unchanged && same {
            return Ok(if old.limited { Ended::Limited } else { Ended::Complete });
        }
    }
    let copy = store
        .begin(&CopyMeta {
            id: 0,
            plugin: walk.plugin.clone(),
            route: walk.route.clone(),
            revision: revision.clone(),
            boot: boot.to_string(),
            generation,
            epoch,
            stale: 0,
            complete: false,
            limited: false,
            skipped: 0,
        })
        .map_err(Ended::Failed)?;
    let finish = |rows: usize, limited: bool, skipped: usize| {
        store.finish(copy, rows, limited, skipped).map_err(Ended::Failed)?;
        store.clear_stale(copy, marks).map_err(Ended::Failed)?;
        Ok(if limited { Ended::Limited } else { Ended::Complete })
    };
    let (mut position, mut stored, mut skipped) = (0, 0, 0);
    loop {
        let items = wire["items"].as_array().map(Vec::as_slice).unwrap_or_default();
        // A copy evicted or forgotten meanwhile makes `put` fail. A file
        // full of this copy alone keeps what it holds, as a limited copy.
        let (kept, left) = match store.put(copy, position, items) {
            Ok(counts) => counts,
            Err(failure) if failure == FULL => return finish(position, true, skipped),
            Err(failure) => return Err(Ended::Failed(failure)),
        };
        stored += kept;
        skipped += left;
        position += items.len();
        progress(stored);
        if position >= MAX_ROWS {
            // Limited only when rows past the cap exist.
            let more = position > MAX_ROWS || projection::next(&wire).map_err(Ended::Failed)?.is_some();
            return finish(MAX_ROWS, more, skipped);
        }
        let Some(next) = projection::next(&wire).map_err(Ended::Failed)? else {
            return finish(position, false, skipped);
        };
        // An empty page that points further, or a cursor already asked for,
        // would keep the walk asking until its time limit.
        if items.is_empty() || !seen.insert(projection::hash(next.as_bytes())) {
            return Ok(Ended::Failed(STUCK.into()));
        }
        if !alive() {
            return Ok(Ended::Cancelled);
        }
        if Instant::now() >= deadline {
            return finish(position, true, skipped);
        }
        wire = page(walk, source, catalog, alive, json!({"ref": next, "refresh": false}))?;
        if projection::revision(&wire) != revision {
            return Ok(Ended::Failed(CHANGED.into()));
        }
        if wire["updating"] == true {
            return Ok(Ended::Updating);
        }
    }
}
