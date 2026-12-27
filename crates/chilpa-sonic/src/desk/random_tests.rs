//! Disks that come and go, failures, new versions, stops, closings, folders
//! and scans in any order. What is asserted is read from the library: what was
//! heard and what failed, never what the code counted.

use super::tests::{under, NOTHING};
use super::*;
use crate::job::left_tests::{reads, scan};
use crate::job::tests::{add, fake, library, numbers, Answer, Fake};
use chilpa_library::store::sonic::pending::ATTEMPTS;
use chilpa_library::store::sonic::{Model, ANALYZER};
use chilpa_library::Library;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(super) struct Random(u64);

impl Random {
    pub(super) fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    pub(super) fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % limit
    }
}

/// What changes around the passes. It does so while a track is heard, so what
/// a pass says when it ends is about the library as it is.
struct World {
    folder: PathBuf,
    path: PathBuf,
    /// Open all the while: a database that its last connection leaves is
    /// written to the disk whole, thousands of times here.
    library: Mutex<Library>,
    random: Mutex<Random>,
    /// Nothing goes wrong any more.
    calm: AtomicBool,
    scanned: AtomicBool,
    version: AtomicI64,
}

const FOLDERS: [&str; 2] = ["m", "n"];

impl World {
    fn new(folder: &Path, seed: u64) -> Arc<Self> {
        let path = library(folder, 6);
        std::fs::create_dir(folder.join("n")).unwrap();
        (7..=12).for_each(|id| add(&path, &folder.join("n"), id));
        let library = Mutex::new(Library::open_existing(&path).unwrap());
        Arc::new(Self {
            folder: folder.into(), path, library, random: Mutex::new(Random::new(seed)),
            calm: AtomicBool::new(false), scanned: AtomicBool::new(false), version: AtomicI64::new(1),
        })
    }

    fn below(&self, limit: u64) -> u64 {
        self.random.lock().unwrap().below(limit)
    }

    /// The disk of a folder is taken away or put back.
    fn swap(&self, name: &str) {
        let (there, gone) = (self.folder.join(name), self.folder.join(format!("{name}.gone")));
        if there.exists() { std::fs::rename(there, gone).unwrap() } else { std::fs::rename(gone, there).unwrap() }
    }

    fn scan(&self) {
        scan(&self.path);
        self.scanned.store(true, Ordering::SeqCst);
    }

    fn goes(&self, track: i64) -> Answer {
        if self.calm.load(Ordering::SeqCst) {
            return Answer::Hears;
        }
        let name = FOLDERS[self.below(2) as usize];
        match self.below(24) {
            0..=2 => self.swap(name),
            3..=5 => self.scan(),
            6 if self.folder.join(name).exists() => {
                let next = numbers(&self.path, "SELECT max(id) + 1 FROM tracks")[0];
                add(&self.path, &self.folder.join(name), next);
            }
            7 => {
                Library::open_existing(&self.path).unwrap().connection().execute("UPDATE tracks SET duration_ms = duration_ms + 3000 WHERE id = ?1", [track]).unwrap();
            }
            8 if self.folder.join(name).exists() => {
                let file = self.folder.join(name).join(format!("{track}.flac"));
                let _ = std::fs::remove_file(file);
            }
            _ => {}
        }
        match self.below(30) {
            0..=2 => Answer::Fails,
            3 => Answer::Ends(2),
            4 if self.version.load(Ordering::SeqCst) < 3 => Answer::HearsAndBecomes(self.version.fetch_add(1, Ordering::SeqCst) + 1),
            _ => Answer::Hears,
        }
    }

    fn analyzer(self: &Arc<Self>) -> Fake {
        let world = self.clone();
        let mut analyzer = fake(move |track, _| world.goes(track));
        analyzer.version = AtomicI64::new(self.version.load(Ordering::SeqCst));
        analyzer.concurrency = 3;
        analyzer
    }

    fn starts(self: &Arc<Self>) -> impl FnOnce(Ask) -> Job {
        let world = self.clone();
        move |ask| Job::start(world.path.clone(), ask, world.analyzer(), reads)
    }

    fn asked(&self) -> Vec<(Scope, bool)> {
        self.library.lock().unwrap().sonic_passes().unwrap().into_iter().map(|asked| (asked.scope, asked.paused)).collect()
    }

    /// The tracks of a scope that `version` never tried.
    fn untried(&self, version: i64, scope: &Scope) -> Vec<i64> {
        let library = self.library.lock().unwrap();
        library.sonic_left(&Model::new(ANALYZER, version), scope).unwrap().into_iter().filter(|left| !left.failed).map(|left| left.track).collect()
    }

    fn runs(&self) -> i64 {
        numbers(&self.path, "SELECT count(*) FROM analysis_runs")[0]
    }
}

struct Story {
    world: Arc<World>,
    desk: Desk,
    /// What was asked for when it was last looked at.
    asked: Vec<(Scope, bool)>,
    /// What the listener asked for or stopped, to tell what went wrong by.
    log: Vec<String>,
    bad: Vec<String>,
}

impl Story {
    /// One look, as the window has them, and what is wrong once no pass runs.
    fn look(&mut self, free: bool) {
        if self.world.scanned.swap(false, Ordering::SeqCst) {
            self.desk.look_again();
        }
        self.desk.advance(false, |_| unreachable!());
        if !self.desk.is_open() {
            self.check();
            self.desk.advance(free, self.world.starts());
        }
    }

    /// Whatever is not asked for any more has nothing left.
    fn check(&mut self) {
        let now = self.world.asked();
        let version = numbers(&self.world.path, "SELECT COALESCE(max(version), 1) FROM analysis_runs WHERE id = (SELECT max(id) FROM analysis_runs)")[0];
        for (scope, _) in &self.asked {
            if !now.iter().any(|(other, _)| other.folder == scope.folder) {
                let untried = self.world.untried(version, scope);
                if !untried.is_empty() {
                    self.bad.push(format!("over {scope:?} ended without {untried:?}: {:?}", self.log));
                }
            }
        }
        self.asked = now;
    }

    fn until_still(&mut self) {
        let limit = Instant::now() + Duration::from_secs(60);
        let runs = self.world.runs();
        while self.desk.doing() != NOTHING || self.desk.is_open() || self.world.scanned.load(Ordering::SeqCst) {
            assert!(Instant::now() < limit, "it never ended: {:?}", self.log);
            self.look(true);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(self.world.runs() - runs < 60, "it goes round: {:?}", self.log);
        self.check();
    }

    fn close(&mut self) {
        self.desk = Desk::default();
        self.check();
    }

    /// Stops it, and nothing begins when Chilpa opens again.
    fn stop(&mut self) {
        self.desk.cancel(&self.world.path);
        if self.world.below(2) == 0 {
            let limit = Instant::now() + Duration::from_secs(30);
            while self.desk.is_open() {
                assert!(Instant::now() < limit);
                self.desk.advance(false, |_| unreachable!());
            }
        }
        self.close();
        self.world.scanned.store(false, Ordering::SeqCst);
        let runs = self.world.runs();
        self.desk.go_on(&self.world.path);
        self.until_still();
        let asked = self.world.asked();
        if asked.iter().any(|(_, paused)| !paused) {
            self.bad.push(format!("it was stopped and is not paused: {asked:?}, {:?}", self.log));
        }
        if self.world.runs() != runs {
            self.bad.push(format!("it was stopped and began by itself: {:?}", self.log));
        }
    }

    /// Something the listener does.
    fn act(&mut self) {
        let scope = match self.world.below(3) {
            0 => Scope::default(),
            1 => under(&self.world.folder.join("m")),
            _ => under(&self.world.folder.join("n")),
        };
        match self.world.below(40) {
            0 => {
                self.log.push("stop".into());
                self.stop();
            }
            1 => {
                self.log.push("close".into());
                self.close();
                self.desk.go_on(&self.world.path);
            }
            2 => {
                self.log.push(format!("ask {:?}", scope.folder));
                self.desk.ask(&self.world.path, scope);
            }
            3 => {
                let folder = self.world.folder.join(FOLDERS[self.world.below(2) as usize]);
                self.log.push(format!("add {folder:?}"));
                self.desk.add_folder(folder.to_str().unwrap());
                assert!(self.desk.next_folder(true).is_some());
                // Its tempo is analyzed, and the listener may stop that.
                (0..self.world.below(20)).for_each(|_| {
                    self.look(false);
                    std::thread::sleep(Duration::from_millis(1));
                });
                if self.world.below(3) == 0 {
                    self.log.push("stop its tempo".into());
                    self.stop();
                } else {
                    self.desk.follow(&self.world.path, under(&folder));
                }
            }
            _ => {}
        }
    }
}

#[test]
fn whatever_happens_no_track_is_left_out_and_nothing_stopped_goes_on() {
    let mut bad = Vec::new();
    // More of them now and then, from another place.
    let read = |name: &str, other: u64| std::env::var(name).ok().and_then(|value| value.parse().ok()).unwrap_or(other);
    let (first, seeds) = (read("CHILPA_SEED", 1), read("CHILPA_SEEDS", 12));
    for seed in first..first + seeds {
        let folder = tempfile::tempdir().unwrap();
        let world = World::new(folder.path(), seed);
        let mut story = Story { world: world.clone(), desk: Desk::default(), asked: Vec::new(), log: vec![format!("seed {seed}")], bad: Vec::new() };
        assert!(story.desk.ask(&world.path, Scope::default()));
        story.desk.set_pace(if seed % 2 == 0 { Pace::Faster } else { Pace::Quiet });
        for _ in 0..200 {
            story.look(true);
            story.act();
            std::thread::sleep(Duration::from_millis(1));
        }
        // Everything is back, and Chilpa opens again.
        story.close();
        world.calm.store(true, Ordering::SeqCst);
        for name in FOLDERS {
            if !world.folder.join(name).exists() {
                world.swap(name);
            }
        }
        world.scan();
        story.desk.go_on(&world.path);
        story.until_still();
        let left = world.asked();
        if left.iter().any(|(_, paused)| !paused) {
            story.bad.push(format!("still asked for, with nothing in the way: {left:?}, {:?}", story.log));
        }
        // And the listener asks, for what they had stopped and for the ones
        // that failed once.
        for _ in 0..2 {
            assert!(story.desk.ask(&world.path, Scope::default()));
            story.until_still();
        }
        let version = world.version.load(Ordering::SeqCst);
        let tried = numbers(&world.path, &format!("SELECT track_id FROM sonic_results WHERE version = {version}
            UNION SELECT track_id FROM sonic_failures WHERE version = {version} AND attempts >= {ATTEMPTS}"));
        let missing: Vec<i64> = numbers(&world.path, "SELECT id FROM tracks WHERE present = 1").into_iter().filter(|track| !tried.contains(track)).collect();
        if !missing.is_empty() || !world.asked().is_empty() {
            story.bad.push(format!("never heard: {missing:?}, asked for {:?}: {:?}", world.asked(), story.log));
        }
        bad.append(&mut story.bad);
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
