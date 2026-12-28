//! One pass over the tracks a model has not heard, on its own thread.
//!
//! The pass writes; helpers read the audio and talk to the analyzer, one or
//! several at a time. What goes wrong with a track, with the analyzer and
//! with the library are three things, and only the first is held against a
//! track: see `Pass::judge`.

mod halt;
mod line;
mod tally;

use crate::analyzer::{listen, Analyzer, Fault, Heard, Readiness, Status, CALL};
use crate::moods;
use crate::turn::{is_taken, Turn, WAIT};
use chilpa_library::store::analysis_runs::AnalysisRun;
use chilpa_library::store::sonic::pending::{Failure, Scope, Waiting};
use chilpa_library::store::sonic::{Model, ANALYZER};
use chilpa_library::Library;
use halt::{By, Halt};
use line::{Handed, Line};
use serde_json::json;
use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tally::Tally;

/// Failures of the analyzer in a row before the pass stops. A file that
/// cannot be read is not one of them.
const STRIKES: usize = 3;
/// And changes of its model before it stops as well: one that goes back and
/// forth would have the pass start over for ever.
const TURNS: usize = 3;
/// Before an analyzer that had no room for a track is asked again. It doubles
/// each time in a row, up to the second.
const REST: Duration = Duration::from_millis(100);
const LONGEST_REST: Duration = Duration::from_secs(5);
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
/// Between two looks at whether it is back, or at whether the pass has to stop.
const LOOK: Duration = Duration::from_millis(100);
/// How long closing Chilpa waits for a pass to leave. One in the middle of a
/// call to the analyzer is left behind, with what it saved saved.
pub(crate) const LEAVE: Duration = Duration::from_secs(2);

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

/// What a pass is for. That it was asked for, or stopped, is written by
/// `Desk`; the pass only writes how it went.
#[derive(Clone, Debug, Default)]
pub struct Ask {
    pub scope: Scope,
    pub pace: Pace,
    /// Goes on with the first that was asked for and did not end, whatever
    /// the scope here says, and does nothing when there is none. One the
    /// listener stopped waits for them.
    pub resume: bool,
    /// The ones it leaves out then: they wait for tracks that cannot be
    /// reached, and nothing says that they can by now.
    pub skip: Vec<Scope>,
    /// Leaves alone what failed before: it is not for this that it is tried
    /// for the last time.
    pub spare: bool,
}

pub enum Progress {
    /// The library has nothing left that is to go on by itself.
    NothingToResume,
    /// It has, and it cannot go on now: the analyzer cannot work, or all of it
    /// waits for tracks that cannot be reached. Nobody asked for it now, so
    /// nobody is told.
    NotNow,
    /// The analyzer is off.
    Skipped,
    Cancelled,
    /// Said again when the analyzer changes its model on the way.
    Counted { total: usize },
    Advanced { done: usize, total: usize, title: String },
    /// The moods are not what they were.
    Moods,
    /// Nothing is left to hear.
    Done { analyzed: usize, failed: usize },
    /// It heard what it could, and `away` tracks of what it was asked for
    /// cannot be reached now. It is still asked for.
    Away { scope: Scope, analyzed: usize, failed: usize, away: usize },
    /// It could not go on with `scope`, unless it was not known yet which was
    /// next. `asked` is false for one that went on by itself, and `absent`
    /// says that there was no analyzer to go on with, or it took nothing.
    Failed { scope: Option<Scope>, asked: bool, absent: bool, reason: String },
}

pub struct Job {
    events: Receiver<Progress>,
    halt: Arc<Halt>,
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
    /// The analyzer is off, cannot work or did not come back.
    Absent(String),
    /// The library could not be used, twice.
    Library(String),
}

/// What the thread works with.
struct Pass {
    db_path: PathBuf,
    ask: Ask,
    /// What it is over, once that is known.
    scope: OnceLock<Scope>,
    analyzer: Box<dyn Analyzer>,
    excerpt: Excerpt,
    /// How long an analyzer that ended is waited for.
    patience: Duration,
    sender: Sender<Progress>,
    halt: Arc<Halt>,
    run_id: Arc<AtomicI64>,
}

/// When the moods are worked out again during a pass.
struct Rounds {
    /// Tracks heard since they were.
    heard: usize,
    ended: Instant,
    took: Duration,
    /// Something was heard or failed since, or the model is another.
    stale: bool,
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
    scope: &'a Scope,
    model: Model,
    line: Line,
    tally: Tally,
    /// Changes of model.
    turns: usize,
    /// Since when the analyzer refuses every track, and how long it is left
    /// alone the next time.
    refused: Option<(Instant, Duration)>,
    done: usize,
    total: usize,
    analyzed: usize,
    failed: usize,
    /// Tracks it has to wait for, once it is over.
    away: usize,
    /// Failures of the analyzer in a row, and what it said of the last.
    strikes: usize,
    struck: String,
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
        let halt = Arc::new(Halt::new());
        let run_id = Arc::new(AtomicI64::new(0));
        let pass = Pass {
            db_path,
            scope: if ask.resume { OnceLock::new() } else { ask.scope.clone().into() },
            ask,
            analyzer,
            excerpt,
            patience,
            sender,
            halt: halt.clone(),
            run_id: run_id.clone(),
        };
        let thread = std::thread::Builder::new()
            .name("chilpa-mood-analysis".into())
            .spawn(move || {
                let ended = catch_unwind(AssertUnwindSafe(|| pass.run())).unwrap_or_else(|panic| pass.failure(broke(&*panic)));
                pass.say(ended);
            })
            .expect("the mood analysis thread starts");
        Self { events, halt, thread: Some(thread), run_id }
    }

    pub fn poll(&self) -> Vec<Progress> {
        self.events.try_iter().collect()
    }

    /// Stops it for the listener, with what was heard kept.
    pub fn cancel(&self) {
        self.halt.raise(By::Listener);
    }

    /// Stops it the same, to go on by itself another time, unless the listener
    /// stops it as well.
    pub fn interrupt(&self) {
        self.halt.raise(By::Chilpa);
    }

    /// The pass in the analysis history, 0 until it begins.
    pub fn run_id(&self) -> i64 {
        self.run_id.load(Ordering::Acquire)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.interrupt();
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
        self.halt.by() != By::Nobody
    }

    fn failure(&self, reason: String) -> Progress {
        Progress::Failed { scope: self.scope.get().cloned(), asked: !self.ask.resume, absent: false, reason }
    }

    fn absence(&self, reason: String) -> Progress {
        Progress::Failed { scope: self.scope.get().cloned(), asked: !self.ask.resume, absent: true, reason }
    }

    /// The same for the library, that a pass on its way out may not have had
    /// its turn with.
    fn without(&self, error: &rusqlite::Error) -> Progress {
        if is_taken(error) { Progress::Cancelled } else { self.failure(unusable(error)) }
    }

    /// Does something with the library, once it is free, until the pass has to
    /// leave.
    fn keep<T>(&self, work: impl FnMut() -> rusqlite::Result<T>) -> rusqlite::Result<T> {
        Turn::new(&|| self.cancelled()).keep(work)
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
                Err(fault) => return Err(Stop::Absent(fault.reason())),
                Ok(status) => return Ok(status),
            }
        }
    }

    /// Waits for an analyzer that ended, and says why the pass cannot go on
    /// when it does not come back or comes back unable to work.
    fn back(&self) -> Result<Status, Stop> {
        let status = self.answers()?;
        if status.readiness.is_ready() { Ok(status) } else { Err(Stop::Absent(status.readiness.reason())) }
    }

    fn run(&self) -> Progress {
        let library = match Turn::new(&|| self.cancelled()).wait(|| Library::open_waiting(&self.db_path, WAIT)) {
            Ok(library) => library,
            Err(error) if is_taken(&error) => return Progress::Cancelled,
            Err(error) => return self.failure(error.to_string()),
        };
        let scope = if self.ask.resume {
            match self.left(&library) {
                Ok(Ok(scope)) => self.scope.get_or_init(|| scope).clone(),
                Ok(Err(nothing)) => return nothing,
                Err(error) => return self.without(&error),
            }
        } else {
            self.ask.scope.clone()
        };
        let said = self.prepare(&library, &scope);
        let noted = match &said {
            Progress::Done { .. } => self.keep(|| library.end_sonic_pass(&scope)),
            Progress::Away { away, .. } => self.keep(|| library.leave_sonic_pass(&scope, *away)),
            _ => Ok(()),
        };
        if let Err(error) = noted {
            eprintln!("chilpa-sonic: how the pass ended was not written: {error}");
        }
        said
    }

    /// What was asked for and did not end, for a pass that goes on. The moods
    /// a library has none of yet are worked out first: that needs no
    /// analyzer. With nothing to go on with, says whether there is any.
    fn left(&self, library: &Library) -> rusqlite::Result<Result<Scope, Progress>> {
        let leaves = || self.cancelled();
        match moods::settle_first(library, &Turn::new(&leaves)) {
            Ok(true) => self.say(Progress::Moods),
            Ok(false) => {}
            Err(error) => eprintln!("chilpa-sonic: the first moods were not worked out: {error}"),
        }
        let left: Vec<Scope> = self.keep(|| library.sonic_passes())?.into_iter().filter(|asked| !asked.paused).map(|asked| asked.scope).collect();
        let nothing = if left.is_empty() { Progress::NothingToResume } else { Progress::NotNow };
        Ok(left.into_iter().find(|scope| !self.ask.skip.contains(scope)).ok_or(nothing))
    }

    fn prepare(&self, library: &Library, scope: &Scope) -> Progress {
        let status = match self.answers() {
            Ok(status) if status.readiness.is_ready() => status,
            Err(Stop::Cancelled) => return Progress::Cancelled,
            _ if self.ask.resume => return Progress::NotNow,
            Ok(status) if status.readiness == Readiness::Off => return Progress::Skipped,
            Ok(status) => return self.absence(status.readiness.reason()),
            Err(Stop::Absent(reason)) => return self.absence(reason),
            Err(Stop::Because(reason) | Stop::Library(reason)) => return self.failure(reason),
        };
        let Some(model) = status.model() else {
            return self.failure("The analyzer did not report a model version.".into());
        };
        self.go(library, scope, model, self.ask.pace.tracks().min(status.concurrency))
            .unwrap_or_else(|error| self.without(&error))
    }

    /// Hears everything there is to hear.
    fn go(&self, library: &Library, scope: &Scope, model: Model, helpers: usize) -> rusqlite::Result<Progress> {
        let (pending, tally) = self.pending(library, &model, scope)?;
        let line = Line::new(pending);
        let total = line.len();
        let run = self.keep(|| library.begin_analysis_run(ANALYZER, model.version, scope.folder.as_deref(), total))?;
        self.keep(|| library.begin_sonic_pass(scope))?;
        self.run_id.store(run.id, Ordering::Release);
        self.say(Progress::Counted { total });
        let mut going = Going {
            library, run, scope, model, line, tally, total, turns: 0, refused: None,
            done: 0, analyzed: 0, failed: 0, away: 0, strikes: 0, struck: String::new(),
            rounds: Rounds { heard: 0, ended: Instant::now(), took: Duration::ZERO, stale: true },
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
            self.conduct(&mut going, helpers, &give, &brought)
        });
        Ok(self.end(going, stop))
    }

    /// What `model` has to hear, and what of it is already told of as failed.
    fn pending(&self, library: &Library, model: &Model, scope: &Scope) -> rusqlite::Result<(Vec<i64>, Tally)> {
        let mut pending = self.keep(|| library.sonic_pending(model, scope))?;
        let mut tally = Tally::default();
        if self.ask.spare {
            self.keep(|| library.sonic_left(model, scope))?.iter().filter(|left| left.failed).for_each(|left| tally.fail(left.track));
            pending.retain(|track| !tally.has_failed(*track));
        }
        Ok((pending, tally))
    }

    /// Hands tracks out and takes them back until the library has none left it
    /// can hear. Once something stops it, what the helpers have still comes
    /// back and is kept.
    fn conduct(&self, going: &mut Going, helpers: usize, give: &Sender<Waiting>, brought: &Receiver<(Waiting, Outcome)>) -> Option<Stop> {
        let mut stop: Option<Stop> = None;
        loop {
            while stop.is_none() {
                if self.cancelled() {
                    stop = Some(Stop::Cancelled);
                    break;
                }
                let Some(track) = going.line.next(helpers) else { break };
                match self.keep(|| going.library.sonic_waiting(track)) {
                    Ok(Some(track)) => {
                        going.line.give(track.id, &going.model);
                        going.tally.give(track.id);
                        if give.send(track).is_err() {
                            return Some(Stop::Because(internal()));
                        }
                    }
                    // It cannot play since it was counted.
                    Ok(None) => stop = self.pass_over(going, track).err(),
                    Err(error) => stop = Some(unwritten(&error)),
                }
            }
            if !going.line.is_out() {
                if stop.is_some() {
                    return stop;
                }
                match self.has_more(going) {
                    Ok(true) => continue,
                    Ok(false) => return None,
                    Err(why) => return Some(why),
                }
            }
            let (track, outcome) = match brought.recv_timeout(LOOK) {
                Ok(back) => back,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Some(Stop::Because(internal())),
            };
            let title = track.title.clone();
            let before = (going.done, going.total);
            let judged = match going.line.back(track) {
                Some(handed) => self.judge(going, handed, outcome).and_then(|()| self.fallen(going)),
                None => Err(Stop::Because(internal())),
            };
            if (going.done, going.total) != before {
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
    fn judge(&self, going: &mut Going, handed: Handed, outcome: Outcome) -> Result<(), Stop> {
        match outcome {
            Outcome::Heard(heard) => self.heard(going, handed, heard),
            Outcome::Left => Err(Stop::Cancelled),
            Outcome::Broke => Err(Stop::Because(internal())),
            Outcome::Unreadable => {
                // With its folder gone it is not the file that is wrong.
                if std::fs::metadata(&handed.track.file).is_err() {
                    return self.pass_over(going, handed.track.id);
                }
                self.failed(going, &handed, Failure::Unreadable, "")
            }
            // Whoever stopped the pass may have ended the analyzer as well.
            Outcome::Fault(Fault::Gone) if self.cancelled() => Err(Stop::Cancelled),
            Outcome::Fault(Fault::Gone) => {
                going.line.fell(handed);
                Ok(())
            }
            Outcome::Fault(fault @ (Fault::Off | Fault::Unready(_))) => Err(Stop::Absent(fault.reason())),
            Outcome::Fault(Fault::Refused(reason)) => self.refused(going, handed, reason),
            Outcome::Fault(Fault::Audio(reason)) => self.failed(going, &handed, Failure::Answered, &reason),
            Outcome::Fault(Fault::Said(reason)) => {
                match self.status() {
                    Err(Fault::Off) => return Err(Stop::Absent(Fault::Off.reason())),
                    Ok(status) if !status.readiness.is_ready() => return Err(Stop::Absent(status.readiness.reason())),
                    // Who knows which of the two it was that failed.
                    Ok(status) if status.model().is_some_and(|now| now != handed.model) => return self.unsure(going, handed, status.model()),
                    _ => {}
                }
                let counts = handed.model == going.model;
                self.failed(going, &handed, Failure::Answered, &reason)?;
                if counts { self.strike(going, reason) } else { Ok(()) }
            }
        }
    }

    /// Keeps what was heard under the model that heard it, and goes on with
    /// that one when it is not the one the pass is for.
    fn heard(&self, going: &mut Going, handed: Handed, heard: Heard) -> Result<(), Stop> {
        going.strikes = 0;
        going.refused = None;
        let model = match heard.version {
            Some(version) => Model::new(heard.name.unwrap_or_else(|| handed.model.name.clone()), version),
            // One that does not say heard it as the model it was handed to, if
            // that is still what the analyzer is.
            None => {
                let now = match self.status() {
                    Err(Fault::Gone) => self.back()?.model(),
                    status => status.ok().and_then(|status| status.model()),
                };
                if now.as_ref().is_some_and(|now| *now != handed.model) {
                    return self.unsure(going, handed, now);
                }
                handed.model.clone()
            }
        };
        let (library, track) = (going.library, &handed.track);
        // Handed out before the pass was for another: it is worth keeping,
        // for the model before is still shown, and the new one hears it too.
        if model != going.model && model == handed.model {
            self.keep(|| library.save_sonic_result(track, &model, heard.scores, &heard.embedding)).map_err(|error| unwritten(&error))?;
            going.line.again(track.id);
            going.rounds.stale = true;
            return Ok(());
        }
        let saved = self.keep(|| {
            going.run.record(track.id, true, || match library.save_sonic_result(track, &model, heard.scores, &heard.embedding)? {
                true => Ok(()),
                false => Err(rusqlite::Error::QueryReturnedNoRows),
            })
        });
        going.line.cleared(track.id);
        match saved {
            Ok(()) => {
                going.done += 1;
                going.analyzed += 1;
                going.rounds.heard += 1;
                going.rounds.stale = true;
            }
            // Its file changed or it left the library while it was heard.
            Err(rusqlite::Error::QueryReturnedNoRows) => self.pass_over(going, track.id)?,
            Err(error) => return Err(unwritten(&error)),
        }
        if model == going.model { Ok(()) } else { self.turn_to(going, model) }
    }

    /// What came of this one may be of the model it was handed to or of
    /// another, so it is worth nothing. The analyzer is `now`.
    fn unsure(&self, going: &mut Going, handed: Handed, now: Option<Model>) -> Result<(), Stop> {
        going.line.again(handed.track.id);
        match now {
            Some(now) if now != going.model => self.turn_to(going, now),
            _ => Ok(()),
        }
    }

    /// The analyzer has another model now: what that one has not heard is
    /// what is left.
    fn turn_to(&self, going: &mut Going, model: Model) -> Result<(), Stop> {
        going.turns += 1;
        if going.turns >= TURNS {
            return Err(Stop::Because(chilpa_i18n::t("The Mood plugin keeps changing its model. Analyze again later.")));
        }
        let (library, scope) = (going.library, going.scope);
        let (pending, tally) = self.pending(library, &model, scope).map_err(|error| unwritten(&error))?;
        going.line.turn(pending);
        (going.done, going.total) = (0, going.line.len());
        going.tally = tally;
        going.rounds.stale = true;
        // The history has one model per run.
        self.keep(|| going.run.finish("interrupted", "")).map_err(|error| unwritten(&error))?;
        going.run = self.keep(|| library.begin_analysis_run(ANALYZER, model.version, scope.folder.as_deref(), going.total)).map_err(|error| unwritten(&error))?;
        self.run_id.store(going.run.id, Ordering::Release);
        going.model = model;
        self.say(Progress::Counted { total: going.total });
        Ok(())
    }

    /// What to do with the tracks the analyzer ended on, once every helper is
    /// back. One is the culprit. Of several any may be, so they are heard
    /// again one by one and none is blamed yet.
    fn fallen(&self, going: &mut Going) -> Result<(), Stop> {
        let fallen = going.line.take_fallen();
        match fallen.as_slice() {
            [] => return Ok(()),
            [one] => self.failed(going, one, Failure::Crashed, "")?,
            several => several.iter().rev().for_each(|one| going.line.suspect(one.track.id)),
        }
        self.strike(going, Fault::Gone.reason())?;
        if going.line.is_empty() {
            return Ok(());
        }
        // The plugin may have come back as another version.
        match self.back()?.model() {
            Some(model) if model != going.model => self.turn_to(going, model),
            _ => Ok(()),
        }
    }

    /// Writes a failure down against a track, for the model it was handed to.
    /// If the pass is for another by now, that one has still to hear it.
    fn failed(&self, going: &mut Going, handed: &Handed, failure: Failure, reason: &str) -> Result<(), Stop> {
        let (library, track) = (going.library, &handed.track);
        going.refused = None;
        // It may have left the library meanwhile, and has nowhere to be
        // written down then.
        if self.keep(|| library.sonic_waiting(track.id)).map_err(|error| unwritten(&error))?.is_none() {
            return self.pass_over(going, track.id);
        }
        eprintln!("chilpa-sonic: track {} failed ({failure:?}): {reason}", track.id);
        let write = || library.save_sonic_failure(track, &handed.model, failure, reason);
        if handed.model != going.model {
            if failure == Failure::Crashed { going.line.suspect(track.id) } else { going.line.again(track.id) }
            return self.keep(write).map_err(|error| unwritten(&error));
        }
        going.done += 1;
        going.failed += 1;
        going.tally.fail(track.id);
        going.rounds.stale = true;
        self.keep(|| going.run.record(track.id, false, write)).map_err(|error| unwritten(&error))
    }

    /// The analyzer did not take the track, which has nothing to do with it:
    /// it goes back in the line. One that takes none for longer than one that
    /// ended is waited for stops the pass.
    fn refused(&self, going: &mut Going, handed: Handed, reason: String) -> Result<(), Stop> {
        going.line.again(handed.track.id);
        let (since, rest) = *going.refused.get_or_insert((Instant::now(), REST));
        // It forgets what was left open in it after a minute, so it is given
        // longer than that.
        if since.elapsed() >= self.patience * 3 / 2 {
            return Err(Stop::Absent(reason));
        }
        going.refused = Some((since, (rest * 2).min(LONGEST_REST)));
        let limit = Instant::now() + rest;
        while !self.cancelled() && Instant::now() < limit {
            std::thread::sleep(LOOK.min(rest));
        }
        Ok(())
    }

    /// One more failure of the analyzer in a row. The third stops the pass,
    /// unless there is nothing left it would be stopped from.
    fn strike(&self, going: &mut Going, reason: String) -> Result<(), Stop> {
        going.strikes += 1;
        if going.strikes >= STRIKES && !going.line.is_empty() {
            return Err(Stop::Because(reason));
        }
        going.struck = reason;
        Ok(())
    }

    /// Works the moods out again, and says so when they changed. What could
    /// not be written because the pass has to leave is not done.
    fn round(&self, going: &mut Going) {
        let (start, leaves) = (Instant::now(), || self.cancelled());
        let turn = Turn::new(&leaves);
        let settled = turn.keep(|| moods::settle(going.library, &going.model, going.scope.only_played, &turn));
        let ended = Instant::now();
        let stale = settled.as_ref().is_err_and(is_taken);
        going.rounds = Rounds { heard: 0, ended, took: (ended - start).saturating_sub(turn.waited()), stale };
        match settled {
            Ok(true) => self.say(Progress::Moods),
            Ok(false) => {}
            Err(error) => eprintln!("chilpa-sonic: the moods were not worked out this time: {error}"),
        }
    }

    fn end(&self, mut going: Going, stop: Option<Stop>) -> Progress {
        let interrupted = self.halt.by() == By::Chilpa;
        if going.rounds.stale && !interrupted && !matches!(stop, Some(Stop::Library(_))) {
            self.round(&mut going);
        }
        let (state, reason, said) = match stop {
            None if going.away > 0 => ("interrupted", String::new(), Progress::Away {
                scope: going.scope.clone(), analyzed: going.analyzed, failed: going.failed, away: going.away,
            }),
            None => ("completed", String::new(), Progress::Done { analyzed: going.analyzed, failed: going.failed }),
            Some(Stop::Cancelled) if interrupted => ("interrupted", String::new(), Progress::Cancelled),
            Some(Stop::Cancelled) => ("cancelled", String::new(), Progress::Cancelled),
            Some(Stop::Because(reason) | Stop::Library(reason)) => ("failed", reason.clone(), self.failure(reason)),
            Some(Stop::Absent(reason)) => ("failed", reason.clone(), self.absence(reason)),
        };
        if let Err(error) = self.keep(|| going.run.finish(state, &reason)) {
            eprintln!("chilpa-sonic: the end of the pass was not written: {error}");
        }
        said
    }
}

/// One that is taken is only given up on by a pass that has to leave.
fn unwritten(error: &rusqlite::Error) -> Stop {
    if is_taken(error) { Stop::Cancelled } else { Stop::Library(unusable(error)) }
}

pub(crate) fn unusable(error: &rusqlite::Error) -> String {
    chilpa_i18n::t_args("The library could not be written: {}", &[&error.to_string()])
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
mod halt_tests;
#[cfg(test)]
pub(crate) mod left_tests;
#[cfg(test)]
mod line_tests;
#[cfg(test)]
mod pass_tests;
#[cfg(test)]
mod refusal_tests;
#[cfg(test)]
pub(crate) mod tests;
