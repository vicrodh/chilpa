//! Collections, composed: `chilpa-mixtapes` keeps them and decides what
//! plays, and here they meet the library's readers, the queue and the
//! plugins, which answer when they can.

mod covers;

use crate::navigation::{Route, Screen};
use crate::queue_origin::QueueOrigin;
use crate::source_catalog::{AlbumPaths, Remembered};
use crate::source_opener::entry_of;
use crate::{chosen_artwork, Chilpa, FoundRow, QueuePlacement, QueueWork, Reader};
use chilpa_mixtapes::{chosen, command, document, on, refs, store, use_items, words, Action, Asked, Asker, Found, Host, ItemRef, Kind, Mixer, NewItem, Offer, OpenMix, Origin, Place, Player, Sifted, Song, Sound, Standing, Step, Why};
use std::path::{Path, PathBuf};
use std::sync::Weak;

/// Goes back to the window's thread; the bridge gives it.
pub type Post = chilpa_mixtapes::Post<Chilpa>;

impl Reader {
    /// A collection's page, as `chilpa_mixtapes::document` writes it.
    pub fn mixtape_page(&self, id: i64) -> String {
        match &self.catalog {
            Some(catalog) if on() => document::page(&self.lib, id, &Remembered(catalog)),
            _ => document::no_page(""),
        }.to_string()
    }

    /// How these of the window's are kept, as `Chilpa::mixtape_items_of`
    /// says, off the window's thread: thousands of tracks take a while.
    pub fn mixtape_items_of(&self, kind: &str, ids: &[i64]) -> Result<Vec<NewItem>, String> {
        match &self.catalog {
            Some(catalog) if on() => chosen(&self.lib, &Remembered(catalog), kind, ids),
            _ => Ok(Vec::new()),
        }
    }

    /// What of the window's is about to be added, and where it can go, as
    /// `chilpa_mixtapes::Offer` tells it.
    pub fn mixtape_offer(&self, kind: &str, ids: &[i64]) -> (String, String) {
        Offer::of(ids.len(), self.mixtape_items_of(kind, ids)).shown(&self.lib)
    }

    /// The same of what `Chilpa::mixtape_offer_found` gave.
    pub fn mixtape_offer_given(&self, found: &str) -> (String, String) { Offer::given(found).shown(&self.lib) }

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

impl Host for Chilpa {
    fn library(&mut self) -> Option<&chilpa_library::Library> { Chilpa::library(self) }
    fn hold_covers(&self) -> std::sync::MutexGuard<'static, ()> { chosen_artwork::held() }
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

    /// Rows of what a search found, on their way to a collection.
    pub fn mixtape_offer_found(&mut self, rows: &[FoundRow]) -> String {
        serde_json::json!(Offer::of_each(rows.iter().map(|row| self.mixtape_item_found(row)))).to_string()
    }

    /// Does what the window says: `chilpa_mixtapes::command` tells how.
    pub fn write_mixtape(&mut self, command: &str) -> String {
        if !on() { return command::nothing(); }
        let catalog = self.catalog.clone();
        command::run(self, &Remembered(&catalog), command, crate::now_unix())
    }

    /// What that command did, for whoever shows it.
    pub fn mixtape_changed(command: &str, answer: &str) -> command::Change { command::changed(command, answer) }

    /// Where an item opens: `{screen, id, key, error}`.
    pub fn mixtape_open(&mut self, item: i64) -> String {
        if !on() { return document::nowhere("").to_string(); }
        let catalog = self.catalog.clone();
        self.library().map_or_else(|| document::nowhere(&words::no_library()), |lib| document::open(lib, item, &Remembered(&catalog))).to_string()
    }

    /// The covers a collection's items show today: see
    /// `chilpa_mixtapes::document::covers`. None while Collections is off, or
    /// when they cannot be read.
    ///
    /// The window's thread can wait for a few. When there are fewer than
    /// `most`, every item is looked at, and with thousands that is felt.
    pub fn mixtape_covers(&mut self, id: i64, most: usize) -> Vec<String> {
        if !on() { return Vec::new(); }
        let catalog = self.catalog.clone();
        let covers = self.library().map(|lib| document::covers(lib, id, most, &Remembered(&catalog)));
        covers.unwrap_or_else(|| Ok(Vec::new())).unwrap_or_else(|error| {
            eprintln!("collections: the covers could not be read: {error}");
            Vec::new()
        })
    }

    /// Puts a collection's items where `action` says: "play", "shuffle",
    /// "queue", "next" or "later". What is known starts now, and the rest
    /// comes through `post`.
    pub fn use_mixtape(&mut self, id: i64, action: &str, steps: Vec<Step>, post: Post) {
        let Some(action) = Action::from_name(action).filter(|_| on()) else { return };
        let name = self.library().and_then(|lib| store::get(lib, id).ok().flatten()).map(|mixtape| mixtape.name).unwrap_or_default();
        use_items(self, id, name, action, steps, &post);
    }

    /// Opens a random mix of a collection and counts its songs, which ends
    /// the one there was. It answers with a ticket, or 0 while Collections is
    /// off. After each thing sent through `post`, `mix_answer` tells whether
    /// they are counted.
    pub fn mixtape_mix(&mut self, id: i64, steps: Vec<Step>, post: Post) -> u64 {
        if !on() { return 0; }
        OpenMix::open(self, id, steps, &post)
    }

    /// How many songs the open mix has, given once and empty until then:
    /// `{ticket, distinct, sizes, missed, error}`.
    pub fn mix_answer(&mut self) -> String { self.collection_mix.answer() }

    /// Plays so many songs of that mix in the place of the queue, which ends
    /// it. It answers how many went in: 0 when it was over.
    pub fn play_mixtape_mix(&mut self, ticket: u64, size: usize) -> usize { OpenMix::play(self, ticket, size) }

    /// The window of that mix was closed.
    pub fn close_mix(&mut self, ticket: u64) { OpenMix::close(self, ticket); }
}

impl Asker for Chilpa {
    type Page = Option<QueueOrigin>;
    type Busy = QueueWork;

    /// What plays from a collection comes from its page, wherever it was
    /// pressed.
    fn page_of(&self, mixtape: i64) -> Self::Page { self.origin_for_route(&Route { screen: Screen::Mixtape, id: mixtape, key: String::new() }) }
    fn busy(&self) -> QueueWork { self.begin_queue_work() }
    fn from_page<T>(&mut self, page: Self::Page, act: impl FnOnce(&mut Self) -> T) -> T { self.with_queue_origin(page, act) }
    fn open_mix(&mut self) -> &mut OpenMix<Self> { &mut self.collection_mix }

    fn ask(&mut self, asks: Vec<(usize, ItemRef)>, mut asked: Asked<Self>, wanted: Option<Weak<()>>) {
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
        self.catalog.with_album_paths_while(wanted, ids, Box::new(move |mut found: AlbumPaths| {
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
        let (mut refused, hidden) = self.kept_out(paths);
        refused.extend(Remembered(&self.catalog).unavailable(paths).into_iter().cloned());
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

impl Mixer for Chilpa {
    fn tracks(&self, paths: &[String]) -> Vec<String> { tracks_of(paths).iter().map(|path| path.display().to_string()).collect() }

    /// As the queue shows them, but what nobody here knows is not asked for:
    /// a track of a source goes by the library's row, if it has one, and by
    /// its source's record.
    fn songs(&mut self, paths: Vec<String>) -> Vec<Song> {
        let said = Remembered(&self.catalog).songs(&paths);
        let kept = self.library().and_then(|lib| lib.shuffle_tracks_by_paths(&paths).ok()).unwrap_or_else(|| vec![None; paths.len()]);
        paths.into_iter().zip(said).zip(kept).map(|((path, said), kept)| Song::known(path, said, kept)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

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
