//! Every order of what can happen around the passes, up to a length, from
//! nothing asked for, from a pass in the middle and from one that waits for a
//! disk. After each thing, and once everything is well again, the library is
//! asked whether what the listener said is what it holds.
//!
//! By default the walk is as long as a few seconds allow. For all of it up to
//! four, and long stories from more seeds:
//!
//! ```text
//! CHILPA_WALK=4 CHILPA_SEEDS=200 cargo test -p chilpa-sonic --lib walk -- --nocapture
//! ```
//!
//! More threads do not make it faster, for they wait for one another to map
//! the libraries, and more processes do: `CHILPA_PARTS=20 CHILPA_PART=0` tells
//! the first of twenty parts.

use super::tests::{under, NOTHING};
use super::*;
use crate::job::left_tests::{reads, scan};
use crate::job::tests::{add, fake, library, Answer, Fake};
use crate::{Analyzer, Fault};
use chilpa_library::store::sonic::{Model, ANALYZER};
use chilpa_library::Library;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    /// The listener asks for the whole library.
    Ask,
    /// Or stops everything.
    Stop,
    /// The tempo of the whole library is analyzed, or that of a folder just
    /// added. The moods of the same come after it.
    Tempo,
    Folder,
    /// Chilpa closes and opens. The plugins take a while to be up.
    Reopen,
    /// The disk goes, or is back and scanned.
    Disk,
    /// A scan that finds nothing else.
    Scan,
    /// The analyzer is turned off, or on.
    Switch,
    /// The tempo that is analyzed ends. With none, the reads that take long
    /// end, and everything goes on until there is nothing to do.
    Advance,
}

const EVENTS: [Event; 9] = [Event::Ask, Event::Stop, Event::Tempo, Event::Folder, Event::Reopen, Event::Disk, Event::Scan, Event::Switch, Event::Advance];

#[derive(Clone, Copy, Debug)]
enum From {
    Nothing,
    Middle,
    Waiting,
}

const FROM: [From; 3] = [From::Nothing, From::Middle, From::Waiting];

/// What a read waits at, past the first `free` ones.
struct Gate {
    at: Mutex<At>,
    bell: Condvar,
}

struct At {
    open: bool,
    free: usize,
    inside: usize,
}

impl Gate {
    fn new(open: bool, free: usize) -> Arc<Self> {
        Arc::new(Self { at: Mutex::new(At { open, free, inside: 0 }), bell: Condvar::new() })
    }

    fn pass(&self) {
        let mut at = self.at.lock().unwrap();
        if at.free > 0 {
            at.free -= 1;
            return;
        }
        at.inside += 1;
        let mut at = self.bell.wait_while(at, |at| !at.open).unwrap();
        at.inside -= 1;
    }

    fn open(&self) {
        self.at.lock().unwrap().open = true;
        self.bell.notify_all();
    }

    fn holds(&self) -> bool {
        let at = self.at.lock().unwrap();
        !at.open && at.inside > 0
    }
}

struct Switched(Fake, Arc<AtomicBool>);

impl Analyzer for Switched {
    fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, Fault> {
        if self.1.load(Ordering::SeqCst) { self.0.call(method, params, timeout) } else { Err(Fault::Off) }
    }
}

/// A library of three tracks, two of them on a disk, that others are copied
/// from: making one takes longer than all that happens to it.
struct Template(tempfile::TempDir);

const PLACE: &str = "/walk-template";

impl Template {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let path = library(folder.path(), 1);
        for (id, name) in [(2, "disk/o"), (3, "disk/n")] {
            std::fs::create_dir_all(folder.path().join(name)).unwrap();
            add(&path, &folder.path().join(name), id);
        }
        Library::open(&path).unwrap().connection().execute("UPDATE tracks SET external_id = replace(external_id, ?1, ?2)", [folder.path().to_str().unwrap(), PLACE]).unwrap();
        Self(folder)
    }

    fn copy(&self, to: &Path) -> PathBuf {
        for (folder, file) in [("m", "1"), ("disk/o", "2"), ("disk/n", "3")] {
            std::fs::create_dir_all(to.join(folder)).unwrap();
            std::fs::write(to.join(folder).join(format!("{file}.flac")), b"").unwrap();
        }
        let path = to.join("library.db");
        std::fs::copy(self.0.path().join("library.db"), &path).unwrap();
        Library::open_existing(&path).unwrap().connection().execute("UPDATE tracks SET external_id = replace(external_id, ?1, ?2)", [PLACE, to.to_str().unwrap()]).unwrap();
        path
    }
}

struct Story {
    folder: tempfile::TempDir,
    path: PathBuf,
    library: Library,
    desk: Desk,
    /// The tempo analysis that runs, and what it is of.
    tempo: Option<Option<String>>,
    /// The plugins are not up yet, so nothing was told to go on.
    starting: bool,
    on: Arc<AtomicBool>,
    /// What the reads of the last pass wait at.
    gate: Arc<Gate>,
    /// Reads do not wait.
    flows: bool,
    free: usize,
    next: i64,
    /// What the listener asked for, themselves or by adding a folder, that
    /// they did not stop and is not over.
    wanted: Vec<Scope>,
    /// The last run in the history when it was last looked at.
    run: i64,
    log: Vec<Event>,
    bad: Vec<(&'static str, String)>,
}

impl Story {
    fn new(template: &Template, from: From) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let path = template.copy(folder.path());
        let mut story = Self {
            library: Library::open_existing(&path).unwrap(), folder, path, desk: Desk::default(), tempo: None, starting: false,
            on: Arc::new(AtomicBool::new(true)), gate: Gate::new(true, 0), flows: false, free: 0, next: 4,
            wanted: Vec::new(), run: 0, log: Vec::new(), bad: Vec::new(),
        };
        let first: &[Event] = match from {
            From::Nothing => &[],
            From::Middle => {
                story.free = 1;
                &[Event::Ask]
            }
            From::Waiting => &[Event::Disk, Event::Ask, Event::Advance],
        };
        first.iter().for_each(|event| story.happens(*event));
        story.log.clear();
        story
    }

    fn disk(&self) -> (PathBuf, PathBuf) {
        (self.folder.path().join("disk"), self.folder.path().join("disk.gone"))
    }

    fn blame(&mut self, what: &'static str, more: String) {
        self.bad.push((what, format!("{:?}: {more}", self.log)));
    }

    fn tempo_of(&mut self, folder: Option<String>) {
        self.desk.make_way();
        self.tempo = Some(folder);
    }

    /// One look, as the facade has them.
    fn look(&mut self) {
        if let Some(folder) = self.desk.next_folder(self.tempo.is_none()) {
            self.tempo_of(Some(folder));
        }
        let (path, on, flows) = (self.path.clone(), self.on.clone(), self.flows);
        let (gate, free) = (&mut self.gate, &mut self.free);
        self.desk.advance(self.tempo.is_none(), |ask| {
            *gate = Gate::new(flows, std::mem::take(free));
            let gate = gate.clone();
            Job::start(path, ask, Switched(fake(|_, _| Answer::Hears), on), move |file: &Path| {
                gate.pass();
                reads(file)
            })
        });
    }

    /// Until nothing changes without something else happening: a read takes
    /// long, the tempo is analyzed, or there is nothing to do.
    fn settle(&mut self) {
        let limit = Instant::now() + Duration::from_secs(30);
        loop {
            self.look();
            let still = if self.desk.is_open() { self.gate.holds() } else { self.tempo.is_some() || self.desk.doing() == NOTHING };
            if still && self.desk.ledger.is_written() {
                return;
            }
            if Instant::now() > limit {
                return self.blame("it never came to rest", format!("{:?}", self.desk.doing()));
            }
            std::thread::sleep(Duration::from_micros(300));
        }
    }

    fn goes_on(&mut self) {
        if std::mem::take(&mut self.starting) {
            self.desk.go_on();
            self.settle();
            self.check();
        }
    }

    fn scan(&mut self) {
        scan(&self.path);
        self.desk.look_again();
    }

    fn happens(&mut self, event: Event) {
        // They may stop it before the plugins are up.
        if event != Event::Stop {
            self.goes_on();
        }
        self.log.push(event);
        match event {
            // The facade says that one is running already.
            Event::Ask | Event::Tempo if self.tempo.is_some() => {}
            Event::Ask => {
                if self.desk.ask(&self.path, Scope::default()) {
                    self.want(Scope::default());
                } else if self.wanted.is_empty() {
                    self.blame("refused with nothing going", format!("{:?}", self.desk.doing()));
                }
            }
            Event::Stop => {
                self.desk.drop_folders();
                self.tempo = None;
                self.desk.cancel(&self.path);
                self.wanted.clear();
            }
            Event::Tempo => {
                if !self.desk.busy() {
                    self.tempo_of(None);
                }
            }
            Event::Folder => {
                let folder = self.disk().0.join("n");
                if folder.exists() {
                    add(&self.path, &folder, self.next);
                    self.next += 1;
                }
                self.desk.add_folder(folder.to_str().unwrap());
            }
            Event::Reopen => {
                let gate = self.gate.clone();
                // What reads leaves once it was told to.
                let opens = std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(3));
                    gate.open();
                });
                self.desk = Desk::default();
                opens.join().unwrap();
                (self.tempo, self.starting) = (None, true);
            }
            Event::Disk => {
                let (there, gone) = self.disk();
                if there.exists() {
                    std::fs::rename(there, gone).unwrap();
                } else {
                    std::fs::rename(gone, there).unwrap();
                    self.scan();
                }
            }
            Event::Scan => self.scan(),
            Event::Switch => self.on.store(!self.on.load(Ordering::SeqCst), Ordering::SeqCst),
            Event::Advance => self.advance(),
        }
        self.settle();
        self.check();
    }

    fn want(&mut self, scope: Scope) {
        if !self.wanted.contains(&scope) {
            self.wanted.push(scope);
        }
    }

    fn advance(&mut self) {
        if let Some(folder) = self.tempo.take() {
            let scope = folder.map_or_else(Scope::default, |folder| under(Path::new(&folder)));
            self.desk.follow(&self.path, scope.clone());
            return self.want(scope);
        }
        self.flows = true;
        self.gate.open();
        self.settle();
        self.flows = false;
    }

    /// What the library holds is what the listener said last.
    fn check(&mut self) {
        let asked = self.library.sonic_passes().unwrap();
        for row in &asked {
            match (row.paused, self.wanted.contains(&row.scope)) {
                (false, false) => self.blame("stopped, and not paused", format!("{:?}", row.scope)),
                (true, true) => self.blame("asked for after a stop, and paused", format!("{:?}", row.scope)),
                _ => {}
            }
        }
        let runs: Vec<(i64, Option<String>)> = self.library.connection().prepare("SELECT id, folder FROM analysis_runs WHERE id > ?1 ORDER BY id").unwrap()
            .query_map([self.run], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().map(Result::unwrap).collect();
        if runs.len() > 9 {
            self.blame("it goes round", format!("{} runs", runs.len()));
        }
        for (id, folder) in runs {
            self.run = id;
            let scope = Scope { folder, only_played: false };
            if !self.wanted.contains(&scope) {
                self.blame("stopped, and it began", format!("{scope:?}"));
            }
        }
        // One that is not in the library any more is over, or was forgotten.
        for scope in std::mem::take(&mut self.wanted) {
            if asked.iter().any(|row| row.scope == scope) {
                self.wanted.push(scope);
                continue;
            }
            let left = self.library.sonic_left(&Model::new(ANALYZER, 1), &scope).unwrap();
            if left.iter().any(|left| !left.failed) {
                self.blame("asked for, and forgotten", format!("{scope:?} {left:?}"));
            }
        }
    }

    /// Nothing is in the way any more, the folders are looked at once, and
    /// the listener stops nothing.
    fn ends(&mut self) {
        self.goes_on();
        self.on.store(true, Ordering::SeqCst);
        // One folder may wait for the tempo of another.
        while self.tempo.is_some() {
            self.advance();
            self.settle();
        }
        self.advance();
        let (there, gone) = self.disk();
        if gone.exists() {
            std::fs::rename(gone, there).unwrap();
        }
        self.scan();
        self.advance();
        self.check();
        let left: Vec<Scope> = self.library.sonic_passes().unwrap().into_iter().filter(|row| !row.paused).map(|row| row.scope).collect();
        if !left.is_empty() {
            self.blame("still asked for, with nothing in the way", format!("{left:?}"));
        }
    }
}

/// What was found, by what is wrong: how many times, and the shortest way
/// there.
type Found = BTreeMap<String, (usize, String)>;

/// Tells each story from its start, several at a time.
fn tell(stories: Vec<(From, Vec<Event>)>) -> Found {
    let (part, parts) = (read("CHILPA_PART", 0) as usize, read("CHILPA_PARTS", 1) as usize);
    let stories: Vec<_> = stories.into_iter().skip(part).step_by(parts).collect();
    let start = Instant::now();
    let template = Template::new();
    let (next, found) = (AtomicUsize::new(0), Mutex::new(Found::new()));
    std::thread::scope(|threads| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |all| all.get().min(4)) {
            threads.spawn(|| while let Some((from, events)) = stories.get(next.fetch_add(1, Ordering::Relaxed)) {
                let mut story = Story::new(&template, *from);
                events.iter().for_each(|event| story.happens(*event));
                story.ends();
                let mut found = found.lock().unwrap();
                // What a story says first is what is wrong with it.
                for (what, how) in story.bad.into_iter().take(1) {
                    let (times, first) = found.entry(format!("{what}, from {from:?}")).or_insert_with(|| (0, String::new()));
                    *times += 1;
                    if first.is_empty() || (how.matches(',').count(), &how) < (first.matches(',').count(), first) {
                        *first = how;
                    }
                }
            });
        }
    });
    println!("{} stories in {:.1?}", stories.len(), start.elapsed());
    found.into_inner().unwrap()
}

fn read(name: &str, other: u64) -> u64 {
    std::env::var(name).ok().and_then(|value| value.parse().ok()).unwrap_or(other)
}

#[test]
fn in_whatever_order_the_library_holds_what_the_listener_said() {
    let mut stories: Vec<(From, Vec<Event>)> = FROM.iter().map(|from| (*from, Vec::new())).collect();
    let mut from = 0;
    for _ in 0..read("CHILPA_WALK", 2) {
        let longer: Vec<_> = stories[from..].iter().flat_map(|(start, events)| EVENTS.iter().map(move |event| (*start, [&events[..], &[*event]].concat()))).collect();
        from = stories.len();
        stories.extend(longer);
    }
    let found = tell(stories);
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn in_a_long_story_the_library_holds_what_the_listener_said() {
    let (first, seeds) = (read("CHILPA_SEED", 1), read("CHILPA_SEEDS", 40));
    let stories: Vec<(From, Vec<Event>)> = (first..first + seeds).map(|seed| {
        let mut random = super::random_tests::Random::new(seed);
        (FROM[random.below(3) as usize], (0..30).map(|_| EVENTS[random.below(EVENTS.len() as u64) as usize]).collect())
    }).collect();
    let found = tell(stories);
    assert!(found.is_empty(), "{found:#?}");
}
