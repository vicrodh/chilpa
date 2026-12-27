//! Collections, composed: `chilpa-mixtapes` keeps them and decides what
//! plays, and here they meet the library's readers, the queue and the
//! plugins, which answer when they can.

use crate::navigation::{Route, Screen};
use crate::source_catalog::{AlbumPaths, Remembered};
use crate::source_opener::entry_of;
use crate::{chosen_artwork, Chilpa, FoundRow, QueuePlacement, QueueWork, Reader};
use chilpa_mixtapes::{chosen, command, document, on, refs, store, words, Action, Found, Host, ItemRef, Kind, NewItem, Origin, Player, Playing, Sifted, Standing, Step, Why};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Goes back to the window's thread; the bridge gives it. It never runs what
/// it is given before it returns: an answer can come while the facade is
/// borrowed.
pub type Post = Arc<dyn Fn(Box<dyn FnOnce(&mut Chilpa) + Send>) + Send + Sync>;

type Answer = Result<Vec<String>, Why>;

impl Reader {
    /// A collection's page, as `chilpa_mixtapes::document` writes it.
    pub fn mixtape_page(&self, id: i64) -> String {
        match &self.catalog {
            Some(catalog) if on() => document::page(&self.lib, id, &Remembered(catalog)),
            _ => document::no_page(""),
        }.to_string()
    }

    /// A collection's items as they are today, or only these of them, in its
    /// order. What only a plugin can answer for is left to be asked.
    pub fn mixtape_steps(&self, id: i64, items: &[i64]) -> Vec<Step> {
        if !on() { return Vec::new(); }
        let kept = store::items(&self.lib, id).unwrap_or_else(|error| {
            eprintln!("collections: the items could not be read: {error}");
            Vec::new()
        });
        kept.into_iter().filter(|item| items.is_empty() || items.contains(&item.id)).map(|item| {
            let found = match refs::find(&self.lib, &item.item) {
                Ok(Found::Ask(target)) => self.read_here(target),
                Ok(found) => found,
                Err(error) => Found::Missing(Why::Failed(error.to_string())),
            };
            Step { title: item.item.title, found }
        }).collect()
    }

    /// What the library leaves to others and nobody has to be asked for.
    fn read_here(&self, target: ItemRef) -> Found {
        match (target.kind, target.origin) {
            (Kind::Track, Origin::Plugin) => Found::Tracks(vec![entry_of(&target.instance, &target.reference)]),
            (Kind::Smart, _) => {
                let (page, rows) = self.smart_list_page(target.reference.parse().unwrap_or_default());
                let page: serde_json::Value = serde_json::from_str(&page).unwrap_or_default();
                match page["error"].as_str().filter(|error| !error.is_empty()) {
                    Some(error) => Found::Missing(Why::Failed(error.into())),
                    None if page["id"] == 0 => Found::Missing(Why::Gone),
                    None if rows.is_empty() => Found::Missing(Why::Empty),
                    None => Found::Tracks(rows.into_iter().map(|row| row.path).collect()),
                }
            }
            _ => Found::Ask(target),
        }
    }
}

/// A use of a collection while its items are asked for. The busy cursor goes
/// with it.
struct InUse {
    playing: Playing,
    origin: Option<crate::queue_origin::QueueOrigin>,
    _work: QueueWork,
}

/// Where the answers to one question go. Dropped without them, as when the
/// plugin goes away meanwhile, it says that nobody answered.
struct Asked {
    places: Vec<usize>,
    using: Arc<Mutex<Option<InUse>>>,
    post: Post,
}

impl Asked {
    fn answer(&mut self, answers: Vec<(usize, Answer)>) {
        self.places.clear();
        let using = self.using.clone();
        (self.post)(Box::new(move |api| {
            let mut using = using.lock().unwrap_or_else(|e| e.into_inner());
            let Some(InUse { playing, origin, .. }) = using.as_mut() else { return };
            api.with_queue_origin(origin.clone(), |api| {
                for (at, answer) in answers { playing.answered(at, answer, api); }
            });
            if playing.over() { *using = None; }
        }));
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        let left = std::mem::take(&mut self.places);
        if !left.is_empty() { self.answer(left.into_iter().map(|at| (at, Err(Why::TimedOut))).collect()); }
    }
}

impl Host for Chilpa {
    fn library(&mut self) -> Option<&chilpa_library::Library> { Chilpa::library(self) }
    fn keep_cover(&mut self, picked: &Path) -> Result<String, String> { chosen_artwork::keep(picked, &chosen_artwork::folder()) }
    fn release_cover(&mut self, path: &str) { self.release_art(path); }
}

impl Chilpa {
    /// Every collection, as `chilpa_mixtapes::document` writes them.
    pub fn mixtapes_json(&mut self) -> String {
        if !on() { return document::no_list("").to_string(); }
        self.library().map_or_else(|| document::no_list(&words::no_library()), |lib| document::list(lib)).to_string()
    }

    /// How these of the window's are kept: see `chilpa_mixtapes::chosen`.
    pub fn mixtape_items_of(&mut self, kind: &str, ids: &[i64]) -> Result<Vec<NewItem>, String> {
        if !on() { return Ok(Vec::new()); }
        let catalog = self.catalog.clone();
        chosen(self.library().ok_or_else(words::no_library)?, &Remembered(&catalog), kind, ids)
    }

    /// The same for a row of what a search found.
    pub fn mixtape_item_found(&mut self, row: &FoundRow) -> Result<NewItem, String> {
        if !on() { return Err(String::new()); }
        let (kind, id) = match row {
            FoundRow::Album(album) => ("album", album.id),
            FoundRow::Playlist(playlist) => ("playlist", playlist.id),
            FoundRow::Track(track) => ("tracks", track.id),
            FoundRow::Remote(found) if found.entity != "artist" => {
                let epoch = self.plugins.as_ref().and_then(|p| p.try_lock().ok().map(|p| p.epoch(&found.source)));
                (if found.collection { "album" } else { "tracks" }, self.catalog.adopt(&found.source, epoch, found))
            }
            _ => return Err(words::not_understood()),
        };
        self.mixtape_items_of(kind, &[id])?.pop().ok_or_else(words::not_understood)
    }

    /// Does what the window says: `chilpa_mixtapes::command` tells how.
    pub fn write_mixtape(&mut self, command: &str) -> String {
        if !on() { return command::nothing(); }
        let catalog = self.catalog.clone();
        command::run(self, &Remembered(&catalog), command, crate::now_unix())
    }

    /// Where an item opens: `{screen, id, key, error}`.
    pub fn mixtape_open(&mut self, item: i64) -> String {
        if !on() { return document::nowhere("").to_string(); }
        let catalog = self.catalog.clone();
        self.library().map_or_else(|| document::nowhere(&words::no_library()), |lib| document::open(lib, item, &Remembered(&catalog))).to_string()
    }

    /// Puts a collection's items where `action` says: "play", "shuffle",
    /// "queue", "next" or "later". What is known starts now, and the rest
    /// comes through `post`.
    pub fn use_mixtape(&mut self, id: i64, action: &str, steps: Vec<Step>, post: Post) {
        let Some(action) = Action::from_name(action).filter(|_| on()) else { return };
        let name = self.library().and_then(|lib| store::get(lib, id).ok().flatten()).map(|mixtape| mixtape.name).unwrap_or_default();
        let origin = self.origin_for_route(&Route { screen: Screen::Mixtape, id, key: String::new() });
        let work = self.begin_queue_work();
        let (playing, mut first) = self.with_queue_origin(origin.clone(), |api| Playing::begin(id, name, action, steps, &mut rand::rng(), api));
        if playing.over() { return; }
        let using = Arc::new(Mutex::new(Some(InUse { playing, origin, _work: work })));
        // The one that keeps the sound waiting goes ahead of the others.
        let others = first.split_off(first.len().min(1));
        for asks in [first, others] {
            let asked = Asked { places: asks.iter().map(|(at, _)| *at).collect(), using: using.clone(), post: post.clone() };
            self.ask_plugins(asks, asked);
        }
    }

    fn ask_plugins(&mut self, asks: Vec<(usize, ItemRef)>, mut asked: Asked) {
        if asks.is_empty() { return; }
        let cards: Vec<(usize, i64, String)> = asks.into_iter().map(|(at, target)| {
            let card = self.native_reference_card(&target.instance, &target.reference);
            // Why it failed another time is no answer to this one.
            if self.catalog.card_error(card).is_some() {
                self.catalog.invalidate_native_cards(&target.instance, &[target.reference.into()]);
            }
            (at, card, target.instance)
        }).collect();
        let catalog = self.catalog.clone();
        let ids = cards.iter().map(|(_, card, _)| *card).filter(|card| *card != 0).collect();
        self.catalog.with_album_paths(ids, Box::new(move |mut found: AlbumPaths| {
            asked.answer(cards.into_iter().map(|(at, card, plugin)| (at, match found.remove(&card) {
                Some(paths) => Ok(paths),
                None if card == 0 || catalog.turned_off(&plugin) => Err(Why::Off),
                None => Err(catalog.card_error(card).map_or(Why::TimedOut, Why::Failed)),
            })).collect());
        }));
    }
}

/// The files and entries behind some paths: a disc image goes in as its
/// tracks.
fn tracks_of(paths: &[String]) -> Vec<PathBuf> {
    chilpa_core::track_containers::expand(&paths.iter().map(PathBuf::from).collect::<Vec<_>>())
}

impl Player for Chilpa {
    fn sift(&mut self, paths: &[String]) -> Sifted {
        let (refused, hidden) = self.kept_out(paths);
        Sifted { refused, hidden }
    }

    fn shuffles(&self) -> bool { self.shuffle() }
    fn stop_shuffling(&mut self) { self.set_shuffle(false); }

    fn start(&mut self, paths: &[String]) {
        let first = self.replace_queue_from(tracks_of(paths).iter().map(|path| path.display().to_string()).collect(), Some(0));
        let (device, exact) = self.chosen_output();
        self.spawn(first, &device, exact);
    }

    fn queue(&mut self, paths: &[String]) { self.enqueue_here(paths); }
    fn next(&mut self, paths: &[String]) { self.play_next_here(paths); }
    fn later(&mut self, paths: &[String], name: &str) { self.play_later_here(paths, name); }

    fn mark(&self) -> u64 { self.rows.line }

    fn standing(&self, mark: u64) -> Standing {
        // Another queue chosen, and not yet in front, is already the one.
        if self.rows.line != mark || self.listen.pending.is_some() { return Standing::Left; }
        // A play that waits for a receiver to let go is on its way.
        if self.now.playing || self.casting.local_start.is_some() { return Standing::Plays; }
        if self.queue_ran_out() { Standing::RanOut } else { Standing::Left }
    }

    fn append(&mut self, paths: &[String]) { self.insert_queued(&tracks_of(paths), QueuePlacement::Original); }

    fn go_on(&mut self, paths: &[String]) {
        self.append(paths);
        let order = self.full_queue_order();
        let next = order.iter().position(|&i| i == self.now.index).and_then(|at| order.get(at + 1));
        let (device, exact) = self.chosen_output();
        self.spawn(next.copied().unwrap_or_default(), &device, exact);
    }

    fn error(&self) -> String { self.now.error.clone() }
    fn say(&mut self, notice: &str) { self.now.error = notice.into(); }

    fn count_play(&mut self, mixtape: i64) {
        if let Some(Err(error)) = self.library().map(|lib| store::record_play(lib, mixtape, crate::now_unix())) {
            eprintln!("collections: the play was not counted: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plugin that goes away takes with it whatever waited for its records.
    #[test]
    fn a_question_dropped_without_an_answer_ends_the_wait() {
        let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
        let target = ItemRef { kind: Kind::Album, origin: Origin::Plugin, provider: "plugin".into(), instance: "one".into(), reference: "album:1".into(), members: Vec::new() };
        let steps = vec![Step { title: "Gone".into(), found: Found::Ask(target) }];
        let work = api.begin_queue_work();
        let (playing, asks) = Playing::begin(1, String::new(), Action::Play, steps, &mut rand::rng(), &mut api);
        let using = Arc::new(Mutex::new(Some(InUse { playing, origin: None, _work: work })));
        let (sent, jobs) = std::sync::mpsc::channel();
        let sent = Mutex::new(sent);
        let post: Post = Arc::new(move |job| { let _ = sent.lock().unwrap().send(job); });
        drop(Asked { places: asks.iter().map(|(at, _)| *at).collect(), using: using.clone(), post });
        assert!(api.queue_busy() && api.now.error.is_empty(), "nothing is done where it was dropped");
        jobs.try_recv().expect("an answer is sent")(&mut api);
        assert!(using.lock().unwrap().is_none() && !api.queue_busy());
        assert_eq!(api.now.error, "Nothing in this collection can be played now.");
    }
}
