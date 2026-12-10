//! A whole filtered track list adopted for playback. It goes the way a track
//! page goes in `collection_action`: one action shelf, one lease. The catalog
//! lock is taken for at most `CHUNK` items at a time, so a list of 20,000
//! never holds it for the whole adoption.
use super::{Catalog, collection_page, collection_window::Lease, store::Shelf};
use serde_json::{Value, json};
use std::sync::Arc;

/// Items adopted per lock section.
pub(crate) const CHUNK: usize = 500;
const GONE: &str = "The selected item is no longer available.";

#[cfg(test)]
thread_local! {
    static SECTIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Lock sections taken to adopt items on this thread.
#[cfg(test)]
pub(crate) fn sections() -> usize {
    SECTIONS.with(std::cell::Cell::get)
}

/// A list being adopted. Dropping it before `finish` drops its lease, which
/// removes the shelf and lets the catalog reclaim what was adopted.
pub(crate) struct ListAdoption {
    catalog: Arc<Catalog>,
    plugin: String,
    /// Taken by `finish`; still here when the list stops half way.
    lease: Option<Lease>,
    stamp: u64,
    /// The chosen track: its row in the shelf and its item.
    chosen: Option<(i64, Value)>,
}

impl Catalog {
    /// Starts a list: an empty action shelf, rooted by the lease's hold, so
    /// what one chunk adopts stays while the lock is free for the next.
    pub(crate) fn collection_list(self: &Arc<Self>, plugin: &str, lease: u64) -> Result<ListAdoption, String> {
        self.reap_collection_actions();
        let key = format!("{plugin} _collection-action:{lease}");
        let stamp = super::now();
        let mut inner = self.lock();
        if !inner.loaded {
            return Err("The source library is still loading. Please try again.".into());
        }
        inner.store.shelves.insert(key.clone(), Shelf { read_at: stamp, epoch: 1, ..Default::default() });
        let hold = self.hold_locked(&mut inner, [], []);
        inner.selections.get_mut(&hold.id).expect("new list roots").shelves.insert(key.clone());
        inner.dirty = true;
        drop(inner);
        Ok(ListAdoption {
            catalog: self.clone(),
            plugin: plugin.to_string(),
            lease: Some(Lease { id: lease, catalog: self.clone(), key, hold: Some(hold) }),
            stamp,
            chosen: None,
        })
    }

    /// Adopts `items` (tracks; anything else is left out) as one list that
    /// plays from `items[start]`.
    // The copy reader streams its chunks through `collection_list` instead, so
    // it never holds the whole list; only the tests call this slice form.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn collection_list_action(
        self: &Arc<Self>,
        plugin: &str,
        items: &[Value],
        start: usize,
        lease: u64,
    ) -> Result<(Lease, Value), String> {
        let mut list = self.collection_list(plugin, lease)?;
        for (at, chunk) in items.chunks(CHUNK).enumerate() {
            let chosen = start.checked_sub(at * CHUNK).filter(|local| *local < chunk.len());
            list.add(chunk, chosen)?;
        }
        list.finish()
    }
}

impl Drop for ListAdoption {
    /// A list stopped half way (its page closed, a read failed, it went stale)
    /// ends its lease and reclaims what it adopted now, not at the next action.
    fn drop(&mut self) {
        if let Some(lease) = self.lease.take() {
            drop(lease);
            self.catalog.reap_collection_actions();
        }
    }
}

impl ListAdoption {
    fn lease(&self) -> &Lease {
        self.lease.as_ref().expect("an unfinished list keeps its lease")
    }

    /// Adopts up to `CHUNK` items under one lock section. `chosen` is the
    /// index, inside `items`, of the track the list plays from.
    pub(crate) fn add(&mut self, items: &[Value], chosen: Option<usize>) -> Result<(), String> {
        let items = &items[..items.len().min(CHUNK)];
        let catalog = self.catalog.clone();
        let mut inner = catalog.lock();
        #[cfg(test)]
        SECTIONS.with(|sections| sections.set(sections.get() + 1));
        // A store replaced by a late bootstrap no longer holds the shelf.
        let key = self.lease().key.clone();
        let shelf = inner.store.shelves.shared(&key).ok_or(GONE)?;
        inner.store.shelves.remove(&key);
        let mut shelf = Arc::unwrap_or_clone(shelf);
        let before = inner.store.allocation_watermarks();
        let first = shelf.tracks.len();
        for (at, item) in items.iter().enumerate() {
            if item["kind"] != "track" {
                continue;
            }
            let (_, row) = collection_page::adopt(&mut inner.store, &self.plugin, &mut shelf, item, self.stamp);
            if chosen == Some(at) && row >= 0 {
                self.chosen = Some((row, item.clone()));
            }
        }
        let after = inner.store.allocation_watermarks();
        inner.collection_ephemeral.own_allocations(before, after);
        let paths: Vec<String> = shelf.tracks[first..]
            .iter()
            .filter_map(|id| inner.store.tracks.get(id))
            .map(|track| track.path.clone())
            .collect();
        if let Some(roots) = self.lease().hold.as_ref().and_then(|hold| inner.selections.get_mut(&hold.id)) {
            roots.tracks.extend(paths);
        }
        inner.store.shelves.insert(key, shelf);
        inner.dirty = true;
        Ok(())
    }

    /// Ends the list: it is published, and the reply says which track plays.
    pub(crate) fn finish(mut self) -> Result<(Lease, Value), String> {
        // Capped as the collection window caps a page action's names.
        use crate::native_collections::projection::label;
        let (row, item) = self.chosen.take().ok_or(GONE)?;
        if !self.catalog.lock().store.shelves.contains_key(&self.lease().key) {
            return Err(GONE.into());
        }
        self.catalog.publish(false);
        let lease = self.lease.take().expect("an unfinished list keeps its lease");
        let plugin = &self.plugin;
        let reference = item["ref"].as_str().unwrap_or_default();
        let response = json!({"lease":lease.id,"key":lease.key,"trackRow":row,"cardId":0,"kind":"track",
            "ref":reference,"navigationKey":format!("{plugin} native:{reference}"),
            "title":label(&item["title"], 256),"artist":label(&item["artist"], 256),"available":item["available"] != false});
        Ok((lease, response))
    }
}

#[cfg(test)]
mod tests {
    use super::super::collection_window::ready_test_catalog;
    use serde_json::json;

    #[test]
    fn a_list_play_adopts_in_chunks() {
        let catalog = ready_test_catalog();
        let items: Vec<_> = (0..1200)
            .map(|n| json!({"kind":"track","ref":format!("track:{n}"),"title":format!("Song {n}"),"artist":"A","available":true}))
            .collect();
        let before = super::sections();
        let (lease, reply) = catalog.collection_list_action("fixture", &items, 700, 1).unwrap();
        assert_eq!(super::sections() - before, 3, "1,200 tracks take the lock three times");
        assert_eq!(reply["trackRow"], 700);
        assert_eq!(reply["ref"], "track:700");
        assert_eq!(reply["key"], "fixture _collection-action:1");
        let tracks = catalog.shelf_tracks("fixture _collection-action:1");
        assert_eq!(tracks.len(), 1200);
        assert_eq!(tracks[700].0.path, crate::source_opener::entry_of("fixture", "track:700"));
        drop(lease);
        catalog.reap_collection_actions();
        assert!(catalog.stored_shelf("fixture _collection-action:1").is_none());
        assert!(catalog.lock().store.tracks.is_empty(), "a released list leaves no tracks behind");
    }

    #[test]
    fn a_list_play_caps_its_title_and_artist_like_a_page_action() {
        let catalog = ready_test_catalog();
        let long = "x".repeat(300);
        let items = vec![json!({"kind":"track","ref":"track:0","title":long,"artist":long,"available":true})];
        let (_lease, reply) = catalog.collection_list_action("fixture", &items, 0, 5).unwrap();
        for key in ["title", "artist"] {
            let text = reply[key].as_str().unwrap();
            assert_eq!(text.chars().count(), 256, "{key}");
            assert!(text.ends_with('…'), "{key}");
        }
    }

    #[test]
    fn a_list_stopped_half_way_leaves_nothing_behind() {
        let catalog = ready_test_catalog();
        let items: Vec<_> = (0..500).map(|n| json!({"kind":"track","ref":format!("track:{n}"),"title":"Song"})).collect();
        let mut list = catalog.collection_list("fixture", 4).unwrap();
        list.add(&items, Some(0)).unwrap();
        assert_eq!(catalog.lock().store.tracks.len(), 500);
        drop(list);
        assert!(catalog.stored_shelf("fixture _collection-action:4").is_none());
        assert!(catalog.lock().store.tracks.is_empty(), "the adopted tracks are reclaimed");
    }
}
