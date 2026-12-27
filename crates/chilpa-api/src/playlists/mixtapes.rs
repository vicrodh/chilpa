//! Collections, composed: `chilpa-mixtapes` keeps them and decides what
//! plays, and here they meet the library's readers, the queue and the
//! plugins, which answer when they can.

use crate::navigation::{Route, Screen};
use crate::source_catalog::{AlbumPaths, Remembered};
use crate::source_opener::entry_of;
use crate::{chosen_artwork, Chilpa, FoundRow, QueuePlacement, QueueWork, Reader};
use chilpa_mixtapes::{chosen, command, document, on, refs, store, words, Action, Found, Host, ItemRef, Kind, NewItem, Origin, Place, Player, Playing, Sifted, Sound, Standing, Step, Why};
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
            api.with_queue_origin(origin.clone(), |api| playing.answered(answers, api));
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
    fn release_cover(&mut self, path: &str) { if let Some(lib) = self.library() { chosen_artwork::let_go(lib, path); } }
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
        let (playing, questions) = self.with_queue_origin(origin.clone(), |api| Playing::begin(id, name, action, steps, &mut rand::rng(), api));
        if playing.over() { return; }
        let using = Arc::new(Mutex::new(Some(InUse { playing, origin, _work: work })));
        for asks in questions {
            let asked = Asked { places: asks.iter().map(|(at, _)| *at).collect(), using: using.clone(), post: post.clone() };
            self.ask_plugins(asks, asked);
        }
    }

    fn ask_plugins(&mut self, asks: Vec<(usize, ItemRef)>, mut asked: Asked) {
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

    fn standing(&self) -> Standing {
        // Another queue chosen, and not yet in front, is already the one.
        let chosen = self.listen.pending.filter(|pending| pending.0 != self.listen.active);
        // A play that waits for a receiver or for the output is on its way.
        // A queue shuffled after its end shows the track it waits at.
        let sound = if self.listen.pending.is_some() || self.casting.local_start.is_some() { Sound::On }
            else if self.rows.ran_out { Sound::RanOut }
            else if self.now.playing { Sound::On }
            else { Sound::Off };
        Standing { queue: chosen.is_none().then_some(self.rows.line), wishes: self.rows.wishes, begun: self.rows.begun, sound }
    }

    fn wish(&mut self) { self.rows.wishes += 1; }

    fn start(&mut self, paths: &[String], more: bool) -> u64 {
        let first = self.replace_queue_from(tracks_of(paths).iter().map(|path| path.display().to_string()).collect(), Some(0));
        let queue = self.rows.line;
        if more { self.await_more(queue); }
        let (device, exact) = self.chosen_output();
        self.spawn(first, &device, exact);
        queue
    }

    fn queue(&mut self, paths: &[String], place: Place) {
        match place {
            Place::End => { self.enqueue_here(paths); }
            Place::Next => { self.play_next_here(paths); }
            Place::Later(name) => { self.play_later_here(paths, name); }
        }
    }

    fn add(&mut self, paths: &[String], place: Place) {
        let tracks = tracks_of(paths);
        // The queue chosen and not yet in front, or with none in front the
        // one in view, which is not the player's yet.
        let kept = match self.listen.pending {
            Some((id, ..)) if id != self.listen.active => Some(id),
            _ => (self.listen.active == 0).then_some(self.listen.selected),
        };
        if let Some(id) = kept {
            let paths: Vec<String> = tracks.iter().map(|path| path.display().to_string()).collect();
            return self.listen_add(id, &paths);
        }
        match place {
            Place::End => self.insert_queued(&tracks, QueuePlacement::Original),
            Place::Next => self.insert_queued(&tracks, QueuePlacement::Next),
            Place::Later(name) => { self.insert_later(&tracks, name); }
        }
    }

    fn go_on(&mut self, paths: &[String]) {
        let at = self.now.index;
        // It ended at a track that was heard, unless it was shuffled since
        // and waits at another, or its tracks were all taken away.
        let heard = !self.now.playing && !self.queue.is_empty();
        self.add(paths, Place::End);
        let order = self.full_queue_order();
        let after = order.iter().position(|&i| i == at).and_then(|at| order.get(at + 1)).copied();
        let (device, exact) = self.chosen_output();
        self.spawn(if heard { after.unwrap_or_default() } else { at }, &device, exact);
    }

    fn await_more(&mut self, queue: u64) { self.rows.awaited.push(queue); }

    fn no_more(&mut self, queue: u64) {
        if let Some(at) = self.rows.awaited.iter().position(|awaited| *awaited == queue) { self.rows.awaited.swap_remove(at); }
        // The timer outlived the end of the queue for what was to come.
        let ended = self.rows.line == queue && self.rows.ran_out && !self.more_to_come();
        if ended && self.sleep_until == self.rows.timer_left { self.set_sleep_timer(None); }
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
        let (playing, questions) = Playing::begin(1, String::new(), Action::Play, steps, &mut rand::rng(), &mut api);
        let using = Arc::new(Mutex::new(Some(InUse { playing, origin: None, _work: work })));
        let (sent, jobs) = std::sync::mpsc::channel();
        let sent = Mutex::new(sent);
        let post: Post = Arc::new(move |job| { let _ = sent.lock().unwrap().send(job); });
        drop(Asked { places: questions[0].iter().map(|(at, _)| *at).collect(), using: using.clone(), post });
        assert!(api.queue_busy() && api.now.error.is_empty(), "nothing is done where it was dropped");
        jobs.try_recv().expect("an answer is sent")(&mut api);
        assert!(using.lock().unwrap().is_none() && !api.queue_busy());
        assert_eq!(api.now.error, "Nothing in this collection can be played now.");
    }

    /// Infinite play is asked for more near the end of the queue, which is
    /// where a collection stands until the rest of it comes.
    #[test]
    fn infinite_play_adds_nothing_while_the_rest_is_still_to_come() {
        if !crate::test_support::in_own_profile("playlists::mixtapes::tests::infinite_play_adds_nothing_while_the_rest_is_still_to_come") { return; }
        // A server which has one song like its `seed`, and is asked for it.
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let address = format!("http://{}", server.server_addr().to_ip().unwrap());
        let (said, asked) = std::sync::mpsc::channel();
        std::thread::spawn(move || for request in server.incoming_requests() {
            said.send(request.url().to_string()).unwrap();
            let songs = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","similarSongs":{"song":[{"id":"alike","title":"Alike"}]}}}"#;
            request.respond(tiny_http::Response::from_string(songs)).unwrap();
        });
        let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
        let instance = crate::servers::keys::mint();
        let keys = crate::servers::keys::Keys::derived(chilpa_dirs::data().join("servers"));
        assert!(keys.put(&instance, &chilpa_servers::Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false }));
        api.servers.keys = Some(Arc::new(keys));
        let entry = |id: &str| format!("remote:subsonic/{instance}/{id}");
        let lib = api.library().unwrap();
        let source = lib.add_server(&chilpa_library::NewServer { provider: "subsonic".into(), instance: instance.clone(), address, libraries: "[]".into(), details: "{}".into(), ..Default::default() }).unwrap();
        for (id, name) in [(1, "seed"), (2, "alike")] {
            lib.connection().execute("INSERT INTO albums(id, title, album_artist, version_key) VALUES (?1, ?2, '', ?2)", rusqlite::params![id, name]).unwrap();
            // Of nobody, so that nobody else is asked for songs like it.
            lib.connection().execute("INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, track_number, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, '', ?1, 1, 1000, 1)",
                rusqlite::params![id, source, entry(name), name]).unwrap();
        }
        api.set_infinite(true);

        let queue = Player::start(&mut api, &[entry("seed")], true);
        // As while it plays, whatever the output there is did with it.
        api.now.playing = true;
        let wait = std::time::Duration::from_millis(500);
        let polled = |api: &mut Chilpa, until: &dyn Fn(&Chilpa) -> bool| {
            let limit = std::time::Instant::now() + 20 * wait;
            while !until(api) && std::time::Instant::now() < limit {
                api.poll();
                std::thread::sleep(wait / 20);
            }
        };
        let started = std::time::Instant::now();
        polled(&mut api, &|_| started.elapsed() > wait);
        assert!(asked.try_recv().is_err() && api.queue.len() == 1, "the rest of it comes next");

        // Another queue in front is any queue, whatever that one awaits.
        api.replace_queue_from(vec![entry("seed")], Some(0));
        api.now.playing = true;
        polled(&mut api, &|api| api.queue.len() == 2);
        assert_eq!(api.queue, [entry("seed"), entry("alike")]);
        assert!(asked.recv().unwrap().contains("getSimilarSongs"));

        // And so is that one, once nothing more comes.
        let queue = { api.no_more(queue); Player::start(&mut api, &[entry("seed")], true) };
        api.now.playing = true;
        api.no_more(queue);
        polled(&mut api, &|api| api.queue.len() == 2);
        assert_eq!(api.queue, [entry("seed"), entry("alike")]);
    }
}
