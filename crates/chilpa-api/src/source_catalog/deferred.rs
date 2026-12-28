//! What was asked of records whose tracks were not read yet: it waits for
//! them, asks for a few at a time, and is given up when nobody wants it.

use super::{residency, Catalog, Inner, Job, SelectionHold};
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// An action waiting for a record's tracks is dropped after this.
const ACTION_PATIENCE: Duration = Duration::from_secs(60);

pub(crate) type AlbumPaths = HashMap<i64, Vec<String>>;
type AlbumPathsReady = Box<dyn FnOnce(AlbumPaths) + Send>;

/// Something asked of records whose tracks were not read yet.
pub(crate) struct Deferred {
    pub albums: Vec<i64>,
    pub act: String,
    pub shuffled: bool,
    pub origin: Option<crate::queue_origin::QueueOrigin>,
    asked: Instant,
    pub paths_ready: Option<AlbumPathsReady>,
    unresolved: usize,
    /// Dead once whoever asked no longer wants it.
    wanted: Option<Weak<()>>,
}

impl Deferred {
    fn given_up(&self) -> bool { self.wanted.as_ref().is_some_and(|wanted| wanted.strong_count() == 0) }
}

impl Catalog {
    /// The bulk action waits while a card can still supply tracks.
    fn album_unresolved(inner: &Inner, id: i64) -> bool {
        if inner.card_errors.contains_key(&id) { return false; }
        match inner.store.cards.get(&id) {
            Some(card) => card.tracks.is_none() && !residency::source_inactive(inner, &card.plugin),
            None => inner.store.cold_sources.values().any(|source| source.cards.contains_key(&id)),
        }
    }

    /// Waits for records' tracks, then does what was asked with them.
    pub fn defer(&self, albums: Vec<i64>, act: &str, shuffled: bool, origin: Option<crate::queue_origin::QueueOrigin>) {
        self.defer_action(Deferred { albums, act: act.into(), shuffled, origin, asked: Instant::now(), paths_ready: None, unresolved: 0, wanted: None });
    }

    pub(crate) fn with_album_paths(&self, albums: Vec<i64>, ready: AlbumPathsReady) { self.with_album_paths_while(None, albums, ready); }

    /// The same, for as long as somebody holds what `wanted` points to. After
    /// that no more is asked for, and `ready` is dropped without a call.
    pub(crate) fn with_album_paths_while(&self, wanted: Option<Weak<()>>, albums: Vec<i64>, ready: AlbumPathsReady) {
        let pending = {
            let inner = self.lock();
            albums.iter().any(|id| Self::album_unresolved(&inner, *id))
        };
        if pending {
            self.defer_action(Deferred {
                unresolved: albums.len(), albums, act: String::new(), shuffled: false,
                origin: None, asked: Instant::now(), paths_ready: Some(ready), wanted,
            });
        } else {
            ready(self.playable_album_paths(&albums));
        }
    }

    fn defer_action(&self, deferred: Deferred) {
        let mut inner = self.lock();
        for id in &deferred.albums {
            let missing = inner.store.cards.get(id).is_some_and(|card| card.tracks.is_none());
            if missing || inner.store.cold_sources.values().any(|source| source.cards.contains_key(id)) {
                inner.card_errors.remove(id);
            }
            if missing && deferred.paths_ready.is_none() { self.queue(&mut inner, Job::Tracks(*id), true); }
        }
        if deferred.paths_ready.is_some() { self.request_album_tracks(&mut inner, &deferred.albums); }
        // An action asked for twice is done once. Who asked for the tracks
        // while they are wanted is answered each time, whoever else asked for
        // the same.
        inner.deferred.retain(|d| d.wanted.is_some() || deferred.wanted.is_some() || d.act != deferred.act || d.albums != deferred.albums);
        inner.deferred.push(deferred);
        inner.residency.changed();
        self.wake.notify_one();
    }

    fn request_album_tracks(&self, inner: &mut Inner, albums: &[i64]) {
        // One window of 16 missing albums per bulk action, owned by the
        // catalog until it resolves or the action's inactivity timeout elapses.
        let missing: Vec<_> = albums.iter().copied()
            .filter(|id| inner.store.cards.contains_key(id) && Self::album_unresolved(inner, *id))
            .take(16).collect();
        for id in missing { self.queue(inner, Job::Tracks(id), true); }
    }

    /// The deferred actions whose records are all read now. Those that
    /// waited too long, or whose records failed, are dropped.
    pub fn ready(self: &Arc<Self>) -> (Vec<Deferred>, Option<SelectionHold>) {
        // Dropped after the lock: one that is dropped may say so elsewhere.
        let mut unwanted = Vec::new();
        let mut inner = self.lock();
        let deferred = std::mem::take(&mut inner.deferred);
        let mut ready = Vec::new();
        for mut d in deferred {
            if d.given_up() { unwanted.push(d); continue; }
            if d.paths_ready.is_some() {
                let unresolved = d.albums.iter().filter(|id| Self::album_unresolved(&inner, **id)).count();
                if unresolved < d.unresolved {
                    d.unresolved = unresolved;
                    d.asked = Instant::now();
                }
                if unresolved == 0 || d.asked.elapsed() >= ACTION_PATIENCE {
                    ready.push(d);
                } else {
                    self.request_album_tracks(&mut inner, &d.albums);
                    inner.deferred.push(d);
                }
                continue;
            }
            let read = d.albums.iter().all(|id| *id >= 0 || inner.store.cards.get(id).is_some_and(|c| c.tracks.is_some()));
            let failed = d.albums.iter().any(|id| inner.card_errors.contains_key(id)
                || (*id < 0 && !inner.store.cards.contains_key(id) && !inner.store.cold_sources.values().any(|source| source.cards.contains_key(id))));
            if read {
                ready.push(d);
            } else if !failed && d.asked.elapsed() < ACTION_PATIENCE {
                inner.deferred.push(d);
            }
        }
        let hold = if ready.is_empty() { None } else {
            let cards: Vec<_> = ready.iter().flat_map(|action| action.albums.iter())
                .filter_map(|id| inner.store.cards.get(id)).map(|card| (card.plugin.clone(), card.identity.clone())).collect();
            Some(self.hold_locked(&mut inner, cards, []))
        };
        (ready, hold)
    }

    pub fn actions_pending(&self) -> bool { self.lock().deferred.iter().any(|d| !d.given_up()) }
}

#[cfg(test)]
mod tests {
    use super::super::store;
    use super::*;

    #[test]
    fn queue_activity_ends_on_delivery_failure_or_timeout() {
        let catalog = Catalog::new();
        catalog.lock().store.cards.insert(-1, store::Card { id:-1, ..Default::default() });
        catalog.defer(vec![-1], "queue", false, None);
        assert!(catalog.actions_pending());
        assert!(catalog.ready().0.is_empty());
        assert!(catalog.actions_pending());
        catalog.lock().store.cards.get_mut(&-1).unwrap().tracks = Some(Vec::new());
        assert_eq!(catalog.ready().0.len(), 1);
        assert!(!catalog.actions_pending());
        catalog.lock().store.cards.get_mut(&-1).unwrap().tracks = None;
        catalog.defer(vec![-1], "queue", false, None);
        catalog.lock().card_errors.insert(-1, "Unavailable".into());
        assert!(catalog.ready().0.is_empty());
        assert!(!catalog.actions_pending());
        catalog.defer(vec![-1], "queue", false, None);
        catalog.lock().deferred[0].asked = Instant::now() - ACTION_PATIENCE;
        assert!(catalog.ready().0.is_empty());
        assert!(!catalog.actions_pending());
        catalog.defer(vec![-99], "queue", false, None);
        assert!(catalog.ready().0.is_empty());
        assert!(!catalog.actions_pending(), "a disabled source cannot perpetually defer its missing card");
    }

    /// Two that wait for the same records, and one of them is given up.
    #[test]
    fn what_nobody_wants_any_more_is_not_asked_for() {
        let catalog = Catalog::new();
        for id in 1..=20 { catalog.lock().store.cards.insert(-id, store::Card { id: -id, ..Default::default() }); }
        let queued = || { let inner = catalog.lock(); (1..=20i64).filter(|id| inner.queue.queued.contains(&Job::Tracks(-*id))).count() };
        let (given_up, wanted) = (Arc::new(()), Arc::new(()));
        let waits = |held: &Arc<()>, albums: Vec<i64>| {
            let (said, heard) = std::sync::mpsc::channel();
            catalog.with_album_paths_while(Some(Arc::downgrade(held)), albums, Box::new(move |paths| said.send(paths.len()).unwrap()));
            heard
        };
        let dropped = waits(&given_up, (1..=20).map(|id| -id).collect());
        let answered = waits(&wanted, vec![-1]);
        assert!(catalog.ready().0.is_empty());
        assert_eq!(queued(), 16);
        drop(given_up);
        // The first record comes, which makes room to ask for another.
        catalog.lock().store.cards.get_mut(&-1).unwrap().tracks = Some(Vec::new());
        let (mut ready, _) = catalog.ready();
        assert_eq!((ready.len(), queued()), (1, 16), "only the other goes on, and no more is asked for");
        assert_eq!(dropped.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected), "it is dropped without a call");
        (ready.pop().unwrap().paths_ready.unwrap())(catalog.playable_album_paths(&[-1]));
        assert_eq!(answered.try_recv(), Ok(1));
        assert!(!catalog.actions_pending());
    }

    /// The same records asked for twice are one action done once. A collection
    /// is answered each time, and neither takes the place of the other.
    #[test]
    fn a_bulk_action_pressed_twice_is_done_once() {
        let catalog = Catalog::new();
        catalog.lock().store.cards.insert(-1, store::Card { id: -1, ..Default::default() });
        let wanted = Arc::new(());
        let press = |held: Option<&Arc<()>>| {
            let (said, heard) = std::sync::mpsc::channel();
            catalog.with_album_paths_while(held.map(Arc::downgrade), vec![-1], Box::new(move |_| said.send(()).unwrap()));
            heard
        };
        let presses = [press(None), press(Some(&wanted)), press(Some(&wanted)), press(None)];
        catalog.lock().store.cards.get_mut(&-1).unwrap().tracks = Some(Vec::new());
        for deferred in catalog.ready().0 { (deferred.paths_ready.unwrap())(AlbumPaths::new()); }
        assert_eq!(presses.map(|heard| heard.try_recv().is_ok()), [false, true, true, true]);
    }

    #[test]
    fn what_nobody_wants_any_more_is_not_pending() {
        let catalog = Catalog::new();
        catalog.lock().store.cards.insert(-1, store::Card { id: -1, ..Default::default() });
        let wanted = Arc::new(());
        catalog.with_album_paths_while(Some(Arc::downgrade(&wanted)), vec![-1], Box::new(|_| ()));
        assert!(catalog.ready().0.is_empty() && catalog.actions_pending());
        drop(wanted);
        assert!(!catalog.actions_pending(), "before anything else is read");
    }
}
