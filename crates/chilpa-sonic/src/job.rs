//! One pass over the tracks a model has not heard, on its own thread.
//!
//! The pass writes; helpers read the audio and talk to the analyzer, one or
//! several at a time. What goes wrong with a track, with the analyzer and
//! with the library are three things, and only the first is held against a
//! track: see `Pass::judge`.

use crate::analyzer::{listen, Analyzer, Fault, Heard, Status, CALL};
use crate::moods;
use chilpa_library::store::analysis_runs::AnalysisRun;
use chilpa_library::store::sonic::pending::{Failure, Scope, Waiting};
use chilpa_library::store::sonic::{Model, ANALYZER};
use chilpa_library::Library;
use serde_json::json;
use std::any::Any;
use std::collections::{HashSet, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Failures of the analyzer in a row before the pass stops. A file that
/// cannot be read is not one of them.
const STRIKES: usize = 3;
/// The moods are worked out again after this many tracks heard, or this long,
/// whichever comes first.
const HEARD: usize = 50;
const MINUTE: Duration = Duration::from_secs(60);
/// And never before this many times what the last time took, so it stays
/// under a twentieth of the pass however large the library is.
const SPACING: u32 = 20;
/// How long an analyzer that ended is waited for. Its host starts it again
/// after 1, 2, 5 and then 30 seconds, and it may take 15 to answer.
const RETURN: Duration = Duration::from_secs(60);
/// Between two looks at whether it is back.
const LOOK: Duration = Duration::from_millis(100);
/// Before the library is written a second time. SQLite has waited five
/// seconds for its turn by then.
const AGAIN: Duration = Duration::from_millis(250);
/// How long closing Chilpa waits for a pass to leave. One in the middle of a
/// call to the analyzer is left behind, with what it saved saved.
const LEAVE: Duration = Duration::from_secs(2);

/// How much of the computer a pass takes, in tracks at a time. The analyzer
/// may take fewer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pace {
    #[default]
    Quiet,
    Faster,
}

impl Pace {
    fn tracks(self) -> usize {
        match self {
            Pace::Quiet => 1,
            Pace::Faster => 4,
        }
    }
}

/// What a pass is asked for.
#[derive(Clone, Debug, Default)]
pub struct Ask {
    pub scope: Scope,
    pub pace: Pace,
    /// Goes on with the last pass if Chilpa was closed on it or it could not
    /// go on, with the folder it was for, and does nothing otherwise: one the
    /// listener stopped waits for them.
    pub resume: bool,
}

pub enum Progress {
    /// There was nothing to go on with.
    NothingToResume,
    /// The analyzer is off.
    Skipped,
    Cancelled,
    /// Said again when the analyzer changes its model on the way.
    Counted { total: usize },
    Advanced { done: usize, total: usize, title: String },
    /// The moods are not what they were.
    Moods,
    Done { analyzed: usize, failed: usize },
    Failed(String),
}

pub struct Job {
    events: Receiver<Progress>,
    cancel: Arc<AtomicBool>,
    /// Nobody waits for this pass any more: Chilpa is closing.
    abandoned: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    run_id: Arc<AtomicI64>,
}

/// Reads an excerpt of a file as mono samples and their rate, or `None` when
/// the file cannot be read.
type Excerpt = Box<dyn Fn(&Path) -> Option<(Vec<f32>, u32)> + Send + Sync>;

/// What a helper brings back of one track.
enum Outcome {
    Heard(Heard),
    Unreadable,
    Fault(Fault),
    /// The pass was asked to stop in the middle of it.
    Left,
    /// It broke outside the reading of the file.
    Broke,
}

/// Why a pass stops before its end.
enum Stop {
    Cancelled,
    Because(String),
    /// The library could not be used, twice.
    Library(String),
}

/// What the thread works with.
struct Pass {
    db_path: PathBuf,
    ask: Ask,
    analyzer: Box<dyn Analyzer>,
    excerpt: Excerpt,
    /// How long an analyzer that ended is waited for.
    patience: Duration,
    sender: Sender<Progress>,
    cancel: Arc<AtomicBool>,
    abandoned: Arc<AtomicBool>,
    run_id: Arc<AtomicI64>,
}

/// When the moods are worked out again during a pass.
struct Rounds {
    /// Tracks heard since they were.
    heard: usize,
    ended: Instant,
    took: Duration,
}

impl Rounds {
    fn due(&self, now: Instant) -> bool {
        let waited = now.saturating_duration_since(self.ended);
        self.heard > 0 && (self.heard >= HEARD || waited >= MINUTE) && waited >= self.took * SPACING
    }
}

/// Where a pass is: the model it is for, what that model has still to hear,
/// and what has come of it.
struct Going<'a> {
    library: &'a Library,
    run: AnalysisRun<'a>,
    model: Model,
    /// Models the analyzer changed from during this pass.
    left: Vec<Model>,
    queue: VecDeque<i64>,
    /// Tracks the helpers have.
    flying: HashSet<i64>,
    /// Tracks the analyzer ended on, until the last of the others is back.
    fallen: Vec<Waiting>,
    /// Tracks to be heard with no other beside them.
    alone: usize,
    done: usize,
    total: usize,
    analyzed: usize,
    failed: usize,
    strikes: usize,
    rounds: Rounds,
}

impl Job {
    /// Analyzes what is missing in the library at `db_path`.
    pub fn start(
        db_path: PathBuf,
        ask: Ask,
        analyzer: impl Analyzer + 'static,
        excerpt: impl Fn(&Path) -> Option<(Vec<f32>, u32)> + Send + Sync + 'static,
    ) -> Self {
        Self::start_with(db_path, ask, Box::new(analyzer), Box::new(excerpt), RETURN)
    }

    fn start_with(db_path: PathBuf, ask: Ask, analyzer: Box<dyn Analyzer>, excerpt: Excerpt, patience: Duration) -> Self {
        let (sender, events) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let abandoned = Arc::new(AtomicBool::new(false));
        let run_id = Arc::new(AtomicI64::new(0));
        let pass = Pass {
            db_path,
            ask,
            analyzer,
            excerpt,
            patience,
            sender,
            cancel: cancel.clone(),
            abandoned: abandoned.clone(),
            run_id: run_id.clone(),
        };
        let thread = std::thread::Builder::new()
            .name("chilpa-mood-analysis".into())
            .spawn(move || {
                let ended = catch_unwind(AssertUnwindSafe(|| pass.run())).unwrap_or_else(|panic| Progress::Failed(broke(&*panic)));
                pass.say(ended);
            })
            .expect("the mood analysis thread starts");
        Self { events, cancel, abandoned, thread: Some(thread), run_id }
    }

    pub fn poll(&self) -> Vec<Progress> {
        self.events.try_iter().collect()
    }

    /// Stops it, with what was heard kept. It waits for the listener.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// The pass in the analysis history, 0 until it begins.
    pub fn run_id(&self) -> i64 {
        self.run_id.load(Ordering::Acquire)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.abandoned.store(true, Ordering::Relaxed);
        self.cancel();
        let Some(thread) = self.thread.take() else { return };
        let limit = Instant::now() + LEAVE;
        while !thread.is_finished() && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(5));
        }
        if thread.is_finished() {
            let _ = thread.join();
        }
    }
}

impl Pass {
    fn say(&self, progress: Progress) {
        let _ = self.sender.send(progress);
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn status(&self) -> Result<Status, Fault> {
        self.analyzer.call("analysis.status", json!({}), CALL).map(|answer| Status::read(&answer))
    }

    /// The same, waiting for one that ended while its host starts it again.
    fn answers(&self) -> Result<Status, Stop> {
        let limit = Instant::now() + self.patience;
        loop {
            if self.cancelled() {
                return Err(Stop::Cancelled);
            }
            match self.status() {
                Err(Fault::Gone) if Instant::now() < limit => std::thread::sleep(LOOK),
                Err(fault) => return Err(Stop::Because(fault.reason())),
                Ok(status) => return Ok(status),
            }
        }
    }

    /// Waits for an analyzer that ended, and says why the pass cannot go on
    /// when it does not come back or comes back unable to work.
    fn back(&self) -> Result<Status, Stop> {
        let status = self.answers()?;
        if status.enabled && status.ready { Ok(status) } else { Err(Stop::Because(unable(&status))) }
    }

    fn run(&self) -> Progress {
        let mut scope = self.ask.scope.clone();
        let opened = if self.ask.resume {
            // Looked at before the analyzer is asked anything, for most times
            // there is nothing to go on with.
            let library = match Library::open(&self.db_path) {
                Ok(library) => library,
                Err(error) => return Progress::Failed(error.to_string()),
            };
            match library.last_analysis_run(ANALYZER) {
                Ok(Some((state, folder, _))) if matches!(state.as_str(), "running" | "interrupted" | "failed") => scope.folder = folder,
                _ => {
                    match moods::settle_first(&library) {
                        Ok(true) => self.say(Progress::Moods),
                        Ok(false) => {}
                        Err(error) => eprintln!("chilpa-sonic: the first moods were not worked out: {error}"),
                    }
                    return Progress::NothingToResume;
                }
            }
            Some(library)
        } else {
            None
        };
        let status = match self.answers() {
            Ok(status) if status.enabled && status.ready => status,
            Err(Stop::Cancelled) => return Progress::Cancelled,
            // Nobody asked for this pass, so nobody is told it cannot be.
            _ if self.ask.resume => return Progress::NothingToResume,
            Ok(status) if !status.enabled => return Progress::Skipped,
            Ok(status) => return Progress::Failed(unable(&status)),
            Err(Stop::Because(reason) | Stop::Library(reason)) => return Progress::Failed(reason),
        };
        let Some(model) = status.model() else {
            return Progress::Failed("The analyzer did not report a model version.".into());
        };
        let library = match opened.map_or_else(|| Library::open(&self.db_path), Ok) {
            Ok(library) => library,
            Err(error) => return Progress::Failed(error.to_string()),
        };
        self.go(&library, &scope, model, self.ask.pace.tracks().min(status.concurrency))
            .unwrap_or_else(|error| Progress::Failed(unusable(&error)))
    }

    /// Hears everything there is to hear.
    fn go(&self, library: &Library, scope: &Scope, model: Model, helpers: usize) -> rusqlite::Result<Progress> {
        let queue: VecDeque<i64> = keep(|| library.sonic_pending(&model, scope))?.into();
        let total = queue.len();
        let run = keep(|| library.begin_analysis_run(ANALYZER, model.version, scope.folder.as_deref(), total))?;
        self.run_id.store(run.id, Ordering::Release);
        self.say(Progress::Counted { total });
        let mut going = Going {
            library, run, model, queue, total,
            left: Vec::new(), flying: HashSet::new(), fallen: Vec::new(), alone: 0,
            done: 0, analyzed: 0, failed: 0, strikes: 0,
            rounds: Rounds { heard: 0, ended: Instant::now(), took: Duration::ZERO },
        };
        // What was heard before this pass may have no moods yet.
        self.round(&mut going);
        let stop = std::thread::scope(|threads| {
            let (give, take) = channel::<Waiting>();
            let (bring, brought) = channel::<(Waiting, Outcome)>();
            let take = Arc::new(Mutex::new(take));
            for _ in 0..helpers {
                let (take, bring) = (take.clone(), bring.clone());
                threads.spawn(move || loop {
                    let next = take.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok(track) = next else { return };
                    let outcome = catch_unwind(AssertUnwindSafe(|| self.hear(&track))).unwrap_or_else(|panic| {
                        broke(&*panic);
                        Outcome::Broke
                    });
                    if bring.send((track, outcome)).is_err() {
                        return;
                    }
                });
            }
            self.conduct(&mut going, scope, helpers, &give, &brought)
        });
        Ok(self.end(going, stop))
    }

    /// Hands tracks out and takes them back until there are none. Once
    /// something stops it, what the helpers have still comes back and is
    /// kept.
    fn conduct(&self, going: &mut Going, scope: &Scope, helpers: usize, give: &Sender<Waiting>, brought: &Receiver<(Waiting, Outcome)>) -> Option<Stop> {
        let mut stop: Option<Stop> = None;
        loop {
            while stop.is_none() && going.fallen.is_empty() && going.flying.len() < if going.alone > 0 { 1 } else { helpers } {
                if self.cancelled() {
                    stop = Some(Stop::Cancelled);
                    break;
                }
                let Some(track) = going.queue.pop_front() else { break };
                match keep(|| going.library.sonic_waiting(track)) {
                    Ok(Some(track)) => {
                        going.flying.insert(track.id);
                        if give.send(track).is_err() {
                            stop = Some(Stop::Because(internal()));
                        }
                    }
                    // It left the library since it was counted.
                    Ok(None) => going.done += 1,
                    Err(error) => stop = Some(unwritten(&error)),
                }
            }
            if going.flying.is_empty() {
                return stop;
            }
            let Ok((track, outcome)) = brought.recv() else { return Some(Stop::Because(internal())) };
            going.flying.remove(&track.id);
            let title = track.title.clone();
            let before = going.done;
            let judged = self.judge(going, scope, track, outcome).and_then(|()| self.fallen(going, scope));
            if going.done > before {
                self.say(Progress::Advanced { done: going.done, total: going.total, title });
            }
            if let Err(why) = judged {
                stop.get_or_insert(why);
            }
            if stop.is_none() && going.rounds.due(Instant::now()) {
                self.round(going);
            }
        }
    }

    /// Reads one track and has the analyzer hear it, on a helper.
    fn hear(&self, track: &Waiting) -> Outcome {
        // A decoder that breaks on a broken file is a file that cannot be
        // read.
        let read = catch_unwind(AssertUnwindSafe(|| (self.excerpt)(Path::new(&track.path)))).ok().flatten();
        let Some((pcm, rate)) = read else { return Outcome::Unreadable };
        match listen(self.analyzer.as_ref(), &pcm, rate, &|| self.cancelled()) {
            Ok(Some(heard)) => Outcome::Heard(heard),
            Ok(None) => Outcome::Left,
            Err(fault) => Outcome::Fault(fault),
        }
    }

    /// Decides what came of a track, and whose fault it was.
    fn judge(&self, going: &mut Going, scope: &Scope, track: Waiting, outcome: Outcome) -> Result<(), Stop> {
        match outcome {
            Outcome::Heard(heard) => self.heard(going, scope, &track, heard),
            Outcome::Left => Err(Stop::Cancelled),
            Outcome::Broke => Err(Stop::Because(internal())),
            Outcome::Unreadable => {
                going.done += 1;
                // With its folder gone it is not the file that is wrong.
                if std::fs::metadata(&track.file).is_err() {
                    return Ok(());
                }
                self.failed(going, &track, Failure::Unreadable, "")
            }
            Outcome::Fault(Fault::Gone) => {
                going.fallen.push(track);
                Ok(())
            }
            Outcome::Fault(Fault::Off) => Err(Stop::Because(Fault::Off.reason())),
            Outcome::Fault(Fault::Said(reason)) => {
                match self.status() {
                    Err(Fault::Off) => return Err(Stop::Because(Fault::Off.reason())),
                    Ok(status) if !status.enabled || !status.ready => return Err(Stop::Because(unable(&status))),
                    _ => {}
                }
                going.done += 1;
                self.failed(going, &track, Failure::Answered, &reason)?;
                self.strike(going, reason)
            }
        }
    }

    /// Keeps what was heard under the model that heard it, and goes on with
    /// that one when it is not the one the pass was for.
    fn heard(&self, going: &mut Going, scope: &Scope, track: &Waiting, heard: Heard) -> Result<(), Stop> {
        let named = |version| Model::new(heard.name.clone().unwrap_or_else(|| going.model.name.clone()), version);
        let model = match heard.version {
            Some(version) => named(version),
            // One that does not say: it is what the analyzer is now, if that
            // is still what the pass is for. If not, who knows which of the
            // two heard this.
            None => match self.status().ok().and_then(|status| status.model()) {
                Some(now) if now != going.model => return self.turn_to(going, scope, now),
                _ => named(going.model.version),
            },
        };
        let library = going.library;
        let saved = keep(|| {
            going.run.record(track.id, true, || match library.save_sonic_result(track, &model, heard.scores, &heard.embedding)? {
                true => Ok(()),
                false => Err(rusqlite::Error::QueryReturnedNoRows),
            })
        });
        going.done += 1;
        match saved {
            Ok(()) => {
                going.analyzed += 1;
                going.rounds.heard += 1;
                going.strikes = 0;
            }
            // Its file changed or it left the library while it was heard.
            Err(rusqlite::Error::QueryReturnedNoRows) => {}
            Err(error) => return Err(unwritten(&error)),
        }
        // One that was already on its way when the model changed is no change
        // back.
        if model != going.model && !going.left.contains(&model) {
            return self.turn_to(going, scope, model);
        }
        Ok(())
    }

    /// The analyzer has another model now: what that one has not heard is
    /// what is left.
    fn turn_to(&self, going: &mut Going, scope: &Scope, model: Model) -> Result<(), Stop> {
        let library = going.library;
        let queue: Vec<i64> = keep(|| library.sonic_pending(&model, scope)).map_err(|error| unwritten(&error))?;
        // The history has one model per run.
        keep(|| going.run.finish("interrupted", "")).map_err(|error| unwritten(&error))?;
        going.run = keep(|| library.begin_analysis_run(ANALYZER, model.version, scope.folder.as_deref(), queue.len())).map_err(|error| unwritten(&error))?;
        self.run_id.store(going.run.id, Ordering::Release);
        going.left.push(std::mem::replace(&mut going.model, model));
        going.queue = queue.into_iter().filter(|track| !going.flying.contains(track)).collect();
        (going.done, going.total) = (0, going.queue.len() + going.flying.len());
        self.say(Progress::Counted { total: going.total });
        Ok(())
    }

    /// What to do with the tracks the analyzer ended on, once every helper is
    /// back. One is the culprit. Of several any may be, so they are heard
    /// again one by one and none is blamed yet.
    fn fallen(&self, going: &mut Going, scope: &Scope) -> Result<(), Stop> {
        if going.fallen.is_empty() {
            going.alone = going.alone.saturating_sub(1);
            return Ok(());
        }
        if !going.flying.is_empty() {
            return Ok(());
        }
        let fallen = std::mem::take(&mut going.fallen);
        going.alone = going.alone.saturating_sub(1);
        if let [track] = fallen.as_slice() {
            going.done += 1;
            self.failed(going, track, Failure::Crashed, "")?;
        } else {
            going.alone = fallen.len();
            fallen.iter().rev().for_each(|track| going.queue.push_front(track.id));
        }
        self.strike(going, Fault::Gone.reason())?;
        if going.queue.is_empty() {
            return Ok(());
        }
        // The plugin may have come back as another version.
        match self.back()?.model() {
            Some(model) if model != going.model => self.turn_to(going, scope, model),
            _ => Ok(()),
        }
    }

    /// Writes a failure down against a track.
    fn failed(&self, going: &mut Going, track: &Waiting, failure: Failure, reason: &str) -> Result<(), Stop> {
        let library = going.library;
        // It may have left the library meanwhile, and has nowhere to be
        // written down then.
        if keep(|| library.sonic_waiting(track.id)).map_err(|error| unwritten(&error))?.is_none() {
            return Ok(());
        }
        going.failed += 1;
        eprintln!("chilpa-sonic: track {} failed ({failure:?}): {reason}", track.id);
        keep(|| going.run.record(track.id, false, || library.save_sonic_failure(track, &going.model, failure, reason))).map_err(|error| unwritten(&error))
    }

    /// One more failure of the analyzer in a row. The third stops the pass,
    /// unless there is nothing left it would be stopped from.
    fn strike(&self, going: &mut Going, reason: String) -> Result<(), Stop> {
        going.strikes += 1;
        if going.strikes >= STRIKES && !(going.queue.is_empty() && going.flying.is_empty()) {
            return Err(Stop::Because(reason));
        }
        Ok(())
    }

    /// Works the moods out again, and says so when they changed.
    fn round(&self, going: &mut Going) {
        let start = Instant::now();
        let settled = moods::settle(going.library, &going.model, self.ask.scope.only_played);
        let ended = Instant::now();
        going.rounds = Rounds { heard: 0, ended, took: ended - start };
        match settled {
            Ok(true) => self.say(Progress::Moods),
            Ok(false) => {}
            Err(error) => eprintln!("chilpa-sonic: the moods were not worked out this time: {error}"),
        }
    }

    fn end(&self, mut going: Going, stop: Option<Stop>) -> Progress {
        let abandoned = self.abandoned.load(Ordering::Relaxed);
        if !abandoned && !matches!(stop, Some(Stop::Library(_))) {
            self.round(&mut going);
        }
        let (state, reason, said) = match stop {
            None => ("completed", String::new(), Progress::Done { analyzed: going.analyzed, failed: going.failed }),
            Some(Stop::Cancelled) if abandoned => ("interrupted", String::new(), Progress::Cancelled),
            Some(Stop::Cancelled) => ("cancelled", String::new(), Progress::Cancelled),
            Some(Stop::Because(reason) | Stop::Library(reason)) => ("failed", reason.clone(), Progress::Failed(reason)),
        };
        if let Err(error) = keep(|| going.run.finish(state, &reason)) {
            eprintln!("chilpa-sonic: the end of the pass was not written: {error}");
        }
        said
    }
}

/// Does something with the library, and once more when it could not.
fn keep<T>(mut work: impl FnMut() -> rusqlite::Result<T>) -> rusqlite::Result<T> {
    match work() {
        Err(error) if error.sqlite_error().is_some() => {
            eprintln!("chilpa-sonic: the library could not be used, trying once more: {error}");
            std::thread::sleep(AGAIN);
            work()
        }
        done => done,
    }
}

fn unwritten(error: &rusqlite::Error) -> Stop {
    Stop::Library(unusable(error))
}

fn unusable(error: &rusqlite::Error) -> String {
    chilpa_i18n::t_args("The library could not be written: {}", &[&error.to_string()])
}

/// Why an analyzer that answers cannot work.
fn unable(status: &Status) -> String {
    if status.enabled {
        chilpa_i18n::t("The Mood models are not ready. Finish the download in Mood models first.")
    } else {
        Fault::Off.reason()
    }
}

fn internal() -> String {
    chilpa_i18n::t("Something broke in the analysis. The log says what.")
}

/// Leaves what a panic said in the log, and gives back what the listener
/// reads.
fn broke(panic: &(dyn Any + Send)) -> String {
    let said = panic.downcast_ref::<String>().map(String::as_str).or_else(|| panic.downcast_ref::<&str>().copied()).unwrap_or("no message");
    eprintln!("chilpa-sonic: the analysis broke: {said}");
    internal()
}

#[cfg(test)]
mod tests;
