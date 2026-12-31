use super::*;
use crate::fixtures::{manifest, usual, World, MODELS};
use crate::ON;
use chilpa_library::store::sonic::VECTOR_LENGTH;
use chilpa_sonic::{Analyzer, Fault};
use std::ops::RangeInclusive;
use std::path::Path;
use std::sync::{Condvar, Mutex};

const LONG: Duration = Duration::from_secs(30);

/// Hears as many tracks as it is let to, each sadder than the one before.
#[derive(Clone, Default)]
struct Ears(Arc<(Mutex<usize>, Condvar)>, Arc<AtomicU64>);

impl Ears {
    fn let_hear(&self, tracks: usize) {
        *self.0 .0.lock().unwrap() += tracks;
        self.0 .1.notify_all();
    }
}

impl Analyzer for Ears {
    fn call(&self, method: &str, _: Value, _: Duration) -> Result<Value, Fault> {
        Ok(match method {
            "analysis.status" => json!({"enabled": true, "ready": true, "state": "ready", "model": "m", "version": 1}),
            "analysis.begin" => json!({"stream": "1"}),
            "analysis.finish" => {
                let (left, more) = &*self.0;
                let mut left = more.wait_timeout_while(left.lock().unwrap(), LONG, |left| *left == 0).unwrap().0;
                *left = left.checked_sub(1).ok_or_else(|| Fault::Said("nobody let it hear".into()))?;
                let sad = 0.2 + 0.01 * self.1.fetch_add(1, Ordering::Relaxed) as f64;
                let mut vector = vec![0.0; VECTOR_LENGTH];
                vector[0] = 1.0;
                json!({"model": "m", "version": 1, "embedding": vector, "scores":
                    {"mood_happy": 0.1, "mood_sad": sad, "mood_relaxed": 0.1, "mood_aggressive": 0.1, "mood_party": 0.1, "danceability": 0.1}})
            }
            _ => json!({}),
        })
    }
}

/// Files of a minute each, in the folder of the library.
fn add(path: &Path, tracks: RangeInclusive<i64>) {
    let library = Library::open(path).unwrap();
    let local = library.source_id("local", "default").unwrap();
    for id in tracks {
        let file = path.with_file_name(format!("{id}.flac"));
        std::fs::write(&file, b"").unwrap();
        library.connection().execute(
            "INSERT INTO tracks (id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, 'T', ?4, 60000, 1)",
            rusqlite::params![id, local, file.to_str().unwrap(), format!("Artist {id}")]).unwrap();
    }
}

/// Chilpa with a library of its own, a plugin system that is none and the
/// ears of the plugin.
struct Open {
    world: Arc<World>,
    moods: Moods,
    ears: Ears,
    path: PathBuf,
    folder: Arc<tempfile::TempDir>,
    began: usize,
    /// The tracks whose file cannot be read.
    torn: &'static [&'static str],
}

impl Open {
    fn new(world: Arc<World>, tracks: i64) -> Self {
        let folder = Arc::new(tempfile::tempdir().unwrap());
        let path = folder.path().join("library.db");
        add(&path, 1..=tracks);
        Self::over(world, folder)
    }

    fn over(world: Arc<World>, folder: Arc<tempfile::TempDir>) -> Self {
        let path = folder.path().join("library.db");
        let place = path.clone();
        world.reopen();
        let moods = Moods::new(world.clone(), world.clone(), move || place.clone());
        world.hears(moods.will());
        let mut open = Self { world, moods, ears: Ears::default(), path, folder, began: 0, torn: &[] };
        open.moods.opened();
        open
    }

    fn reopen(self) -> Self {
        let (world, folder) = (self.world.clone(), self.folder.clone());
        drop(self);
        Self::over(world, folder)
    }

    fn add(&mut self, tracks: RangeInclusive<i64>) {
        add(&self.path, tracks);
    }

    fn tick(&mut self) -> Value {
        let (path, ears, torn) = (self.path.clone(), self.ears.clone(), self.torn);
        let reads = move |file: &Path| (!torn.iter().any(|name| file.ends_with(name))).then(|| (vec![0.1; 800], 8_000));
        let said = self.moods.advance(true, |ask| Job::start(path, ask, ears, reads));
        self.began += usize::from(said.began);
        self.moods.document()
    }

    /// Ticks as the window does until the document says so.
    fn until(&mut self, what: &str, done: impl Fn(&Value) -> bool) -> Value {
        let limit = Instant::now() + LONG;
        loop {
            let document = self.tick();
            if done(&document) {
                return document;
            }
            assert!(Instant::now() < limit, "not {what}: {document}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn face(&mut self, face: &str) -> Value {
        self.until(face, |document| document["face"] == face)
    }

    /// Nothing else comes, for a moment.
    fn stays(&mut self, face: &str) {
        let limit = Instant::now() + Duration::from_millis(400);
        while Instant::now() < limit {
            assert_eq!(self.tick()["face"], face);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Everything there was to do was done, for a moment.
    fn idles(&mut self) {
        let mut since = Instant::now();
        let limit = since + LONG;
        while since.elapsed() < Duration::from_millis(400) {
            assert!(Instant::now() < limit);
            self.tick();
            if self.moods.desk.is_open() || self.moods.desk.doing() != Doing::Nothing {
                since = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The times each track failed.
    fn failures(&self) -> Vec<(i64, i64)> {
        let library = Library::open(&self.path).unwrap();
        let mut read = library.connection().prepare("SELECT track_id, attempts FROM sonic_failures ORDER BY track_id").unwrap();
        let failures = read.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
        failures.collect::<rusqlite::Result<_>>().unwrap()
    }

    fn settled(&mut self) {
        self.until("read and idle", |document| !document["tracks"].is_null() && document["working"] == false);
        let limit = Instant::now() + LONG;
        while self.moods.desk.is_open() || self.moods.desk.doing() != Doing::Nothing {
            assert!(Instant::now() < limit);
            self.tick();
        }
    }
}

/// The plugin in use, with Moods on.
fn in_use() -> Arc<World> {
    let world = World::new();
    {
        let mut facts = world.facts();
        (facts.models, facts.enabled) = (true, true);
        facts.already_approved(&manifest("0.1.4", usual()));
        facts.kept.insert(ON.into(), "true".into());
    }
    world
}

#[test]
fn from_off_to_every_track_heard() {
    let mut open = Open::new(World::new(), 14);
    let off = open.face("off");
    assert_eq!((&off["on"], &off["actions"]), (&json!(false), &json!(["ask"])));
    open.moods.ask();
    let asked = open.face("confirming");
    assert_eq!(asked["confirming"]["models_bytes"], MODELS);
    open.moods.accept(asked["confirming"]["revision"].as_u64().unwrap());
    open.ears.let_hear(12);
    let hearing = open.until("twelve heard", |document| document["face"] == "hearing" && document["tracks"]["done"] == 12);
    assert_eq!((&hearing["on"], &hearing["working"], &hearing["hearing"]["hears"]), (&json!(true), &json!(true), &json!("rest")));
    assert!(hearing["hearing"]["seconds_left"].is_u64(), "{hearing}");
    open.ears.let_hear(2);
    let finished = open.until("finished", |document| document["face"] == "finished" && document["tracks"]["done"] == 14);
    assert!(finished["bytes"].as_u64().unwrap() > MODELS);
    assert_eq!(open.began, 1);
    open.settled();
    assert!(open.moods.revision() > 0, "the moods were worked out");
}

#[test]
fn pausing_stops_it_at_once_and_over_a_restart_and_a_scan() {
    let mut open = Open::new(in_use(), 9);
    open.ears.let_hear(3);
    open.until("three heard", |document| document["tracks"]["done"] == 3);
    open.moods.pause();
    assert_eq!(open.moods.document()["face"], "paused", "before the library says so");
    open.ears.let_hear(1);
    open.settled();
    open.stays("paused");
    open.add(10..=12);
    open.moods.scanned(true);
    open.stays("paused");
    let mut open = open.reopen();
    open.face("paused");
    open.stays("paused");
    open.ears.let_hear(20);
    open.moods.resume();
    assert_ne!(open.moods.document()["face"], "paused");
    open.until("all heard", |document| document["face"] == "finished" && document["tracks"]["done"] == 12);
}

#[test]
fn a_scan_that_added_tracks_has_them_heard_and_one_with_moods_off_does_not() {
    let mut open = Open::new(in_use(), 3);
    open.ears.let_hear(50);
    open.until("all heard", |document| document["face"] == "finished" && document["tracks"]["done"] == 3);
    open.add(4..=6);
    open.moods.scanned(true);
    open.until("the new ones heard", |document| document["face"] == "finished" && document["tracks"]["done"] == 6);
    // Added while Chilpa was closed.
    open.add(7..=8);
    let mut open = open.reopen();
    open.ears.let_hear(50);
    open.until("those heard too", |document| document["face"] == "finished" && document["tracks"]["done"] == 8);
    open.moods.off();
    open.face("off");
    open.add(9..=9);
    open.moods.scanned(true);
    open.stays("off");
    assert_eq!(open.moods.desk.doing(), Doing::Nothing);
}

#[test]
fn another_speed_or_other_tracks_do_not_leave_it_paused_and_hear_nothing_twice() {
    let mut open = Open::new(in_use(), 8);
    open.ears.let_hear(2);
    open.until("two heard", |document| document["tracks"]["done"] == 2);
    open.moods.set_speed(Speed::Faster).unwrap();
    open.ears.let_hear(1);
    open.until("it goes on", |document| document["face"] == "hearing" && document["tracks"]["done"] == 3);
    // Nobody played or kept any of them.
    open.moods.set_tracks(Tracks::Played).unwrap();
    assert_eq!(open.moods.choices(), json!({"tracks": "played", "speed": "faster", "suggest_tags": crate::OFFERS_TAGS}));
    // The track it was at is heard to its end, and no other.
    open.face("preparing");
    open.ears.let_hear(1);
    let finished = open.until("only what was played", |document| document["face"] == "finished" && document["tracks"]["done"] == 4);
    assert_eq!(finished["tracks"]["total"], 8);
    open.moods.set_tracks(Tracks::Everything).unwrap();
    open.ears.let_hear(20);
    open.until("all heard", |document| document["face"] == "finished" && document["tracks"]["done"] == 8);

    // What was paused waits, whatever is chosen.
    open.moods.pause();
    open.settled();
}

#[test]
fn off_stops_the_pass_and_the_plugin_and_on_goes_on_where_it_was() {
    let mut open = Open::new(in_use(), 6);
    open.ears.let_hear(2);
    open.until("two heard", |document| document["tracks"]["done"] == 2);
    open.moods.off();
    assert_eq!(open.moods.document()["face"], "off", "at once");
    open.ears.let_hear(1);
    let limit = Instant::now() + LONG;
    while open.world.alive() != (false, false) || open.moods.desk.is_open() {
        assert!(Instant::now() < limit);
        open.tick();
    }
    assert_eq!(open.world.kept(ON).as_deref(), Some("false"));
    open.moods.ask();
    open.ears.let_hear(20);
    open.until("all heard", |document| {
        assert_ne!(document["face"], "paused", "turning it on is no pause");
        document["face"] == "finished" && document["tracks"]["done"] == 6
    });
}

#[test]
fn removing_what_it_learned_waits_for_the_pass_to_end() {
    let mut open = Open::new(in_use(), 6);
    open.ears.let_hear(3);
    open.until("three heard", |document| document["tracks"]["done"] == 3);
    open.moods.forget();
    assert_eq!(open.moods.document()["forgetting"], true);
    open.ears.let_hear(1);
    // A reading between the results and the models still counts these; the next one does not.
    let gone = open.until("gone", |document| document["forgetting"] == false && document["tracks"]["done"] == 0 && document["bytes"] == 0);
    assert_eq!((&gone["face"], &gone["trouble"]), (&json!("off"), &json!("")));
    assert!(!open.world.facts().models);
    let mut open = open.reopen();
    open.stays("off");
}

#[test]
fn an_off_that_cannot_be_saved_says_so_until_it_is() {
    let mut open = Open::new(in_use(), 1);
    open.ears.let_hear(1);
    open.face("finished");
    open.world.facts().fail_saving = true;
    open.moods.off();
    open.until("unsaved", |document| document["off"]["unsaved"] == true);
    open.world.facts().fail_saving = false;
    // Nobody does anything else.
    let saved = open.until("saved", |document| document["off"]["unsaved"] == false);
    assert_eq!(saved["face"], "off");
    assert_eq!(open.world.kept(ON).as_deref(), Some("false"));
}

#[test]
fn a_plugin_that_goes_and_comes_back_in_plugins_is_noticed() {
    let mut open = Open::new(in_use(), 4);
    open.ears.let_hear(1);
    open.until("one heard", |document| document["tracks"]["done"] == 1);
    open.world.plugins_revoke();
    open.moods.plugin_changed();
    assert_eq!(open.face("missing")["actions"], json!(["ask"]));
    open.world.plugins_approve();
    open.moods.plugin_changed();
    open.ears.let_hear(10);
    open.until("all heard", |document| document["face"] == "finished" && document["tracks"]["done"] == 4);
}

#[test]
fn nobody_looking_reads_nothing() {
    let mut open = Open::new(in_use(), 2);
    open.ears.let_hear(2);
    let limit = Instant::now() + LONG;
    while open.moods.revision() == 0 || open.moods.desk.doing() != Doing::Nothing {
        assert!(Instant::now() < limit);
        let (path, ears) = (open.path.clone(), open.ears.clone());
        open.moods.advance(true, |ask| Job::start(path, ask, ears, |_| Some((vec![0.1; 800], 8_000))));
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(open.moods.looked.is_none() && open.moods.look.is_none() && open.moods.board.seen().read.is_none());
}

#[test]
fn a_library_with_nothing_on_this_computer_says_so() {
    let mut open = Open::new(in_use(), 0);
    open.face("empty");
}

/// Whoever cancels all the analyses of the library cancels this one too.
#[test]
fn there_is_nothing_to_pause_once_all_is_heard() {
    let mut open = Open::new(in_use(), 1);
    open.ears.let_hear(1);
    open.face("finished");
    open.moods.pause();
    open.stays("finished");
}

/// The listener turned Moods off in the middle of a pass and on again, and
/// Chilpa closed before it was ready.
#[test]
fn what_off_stopped_goes_on_even_when_chilpa_closes_on_the_way_back() {
    let mut open = Open::new(in_use(), 6);
    open.ears.let_hear(2);
    open.until("two heard", |document| document["tracks"]["done"] == 2);
    open.moods.off();
    open.ears.let_hear(1);
    open.until("off", |document| document["face"] == "off");
    open.idles();
    {
        let mut facts = open.world.facts();
        (facts.models, facts.fetching) = (false, true);
    }
    open.moods.ask();
    open.face("models");
    open.world.facts().fetching = false;
    let mut open = open.reopen();
    open.ears.let_hear(20);
    open.until("all heard", |document| {
        assert_ne!(document["face"], "paused", "nobody paused it");
        document["face"] == "finished" && document["tracks"]["done"] == 6
    });
}

/// The same with its plugin taken away, and given back in Plugins.
#[test]
fn what_off_stopped_goes_on_by_whatever_way_moods_is_ready_again() {
    let mut open = Open::new(in_use(), 6);
    open.ears.let_hear(2);
    open.until("two heard", |document| document["tracks"]["done"] == 2);
    open.moods.off();
    open.ears.let_hear(1);
    open.idles();
    {
        let mut facts = open.world.facts();
        (facts.models, facts.fetching) = (false, true);
    }
    open.moods.ask();
    open.face("models");
    open.world.plugins_revoke();
    open.moods.plugin_changed();
    open.face("missing");
    {
        let mut facts = open.world.facts();
        (facts.models, facts.enabled, facts.fetching) = (true, true, false);
    }
    open.world.plugins_approve();
    open.moods.plugin_changed();
    open.ears.let_hear(20);
    open.until("all heard", |document| document["face"] == "finished" && document["tracks"]["done"] == 6);
}

#[test]
fn what_the_listener_paused_waits_for_them_over_an_off_and_an_on() {
    let mut open = Open::new(in_use(), 6);
    open.ears.let_hear(2);
    open.until("two heard", |document| document["tracks"]["done"] == 2);
    open.moods.pause();
    open.ears.let_hear(1);
    open.idles();
    open.moods.off();
    open.face("off");
    open.idles();
    open.moods.ask();
    open.face("paused");
    open.idles();
    open.stays("paused");
    let mut open = open.reopen();
    open.face("paused");
    open.stays("paused");
    open.ears.let_hear(20);
    open.moods.resume();
    open.until("all heard", |document| document["face"] == "finished" && document["tracks"]["done"] == 6);
}

/// What the question promised, with Chilpa closed during a download.
#[test]
fn what_the_question_promised_is_done_once_moods_is_ready_even_after_closing() {
    let world = World::new();
    world.facts().fetching = true;
    let mut open = Open::new(world, 2);
    open.moods.ask();
    let asked = open.face("confirming");
    open.moods.accept(asked["confirming"]["revision"].as_u64().unwrap());
    open.face("models");
    assert_eq!(open.began, 0);
    open.world.facts().fetching = false;
    let mut open = open.reopen();
    open.ears.let_hear(2);
    open.face("finished");
    assert_eq!(open.began, 1);
    let mut open = open.reopen();
    open.face("finished");
    open.idles();
    assert_eq!(open.began, 0, "once");
}

#[test]
fn whoever_used_the_plugin_already_was_promised_nothing() {
    let world = in_use();
    world.facts().kept.clear();
    let mut open = Open::new(world, 1);
    open.ears.let_hear(1);
    open.face("finished");
    assert_eq!((open.world.kept(ON).as_deref(), open.began), (Some("true"), 0));
}

#[test]
fn a_change_in_plugins_does_not_spend_the_tries_of_what_failed() {
    let mut open = Open::new(in_use(), 3);
    open.torn = &["2.flac"];
    open.ears.let_hear(20);
    open.until("the rest heard", |document| document["tracks"]["done"] == 2);
    open.idles();
    assert_eq!(open.failures(), [(2, 1)]);
    for _ in 0..3 {
        open.moods.plugin_changed();
        open.idles();
    }
    assert_eq!(open.failures(), [(2, 1)]);
    // Opening Chilpa does try it again, for the last time.
    let mut open = open.reopen();
    open.torn = &["2.flac"];
    open.idles();
    assert_eq!(open.failures(), [(2, 2)]);
}

/// A disk that is full for half a second. Nobody touches anything after the
/// off, and the only one that saves it is whoever tries again.
#[test]
fn an_off_that_could_not_be_saved_is_saved_by_itself() {
    let mut open = Open::new(in_use(), 1);
    open.ears.let_hear(1);
    open.face("finished");
    open.idles();
    open.world.facts().fail_saving = true;
    open.moods.off();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(open.world.kept(ON).as_deref(), Some("true"), "it was not saved");
    open.world.facts().fail_saving = false;
    std::thread::sleep(Duration::from_millis(2_000));
    assert_eq!(open.world.kept(ON).as_deref(), Some("false"));
}
