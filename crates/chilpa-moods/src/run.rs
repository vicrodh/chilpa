//! Moods as Chilpa holds it, from the window's side.
//!
//! Nothing here waits. What the listener does is noted and handed to the
//! thread of `work.rs`; what is shown is what the threads left on the board.
//! The passes over the library are run from here, because whoever has the
//! window's thread also knows when the computer is free for one.
//!
//! With nobody looking, nothing is read: how the library stands is asked on a
//! thread of its own, only after somebody asked for the document and something
//! happened since.

use crate::board::{Board, Order, Read, Want};
use crate::editor::Editor;
use crate::face::{self, Face};
use crate::host::Host;
use crate::pace::Meter;
use crate::prefs::{Held, Prefs, Speed, Store, Tracks};
use crate::setup::{Notice, Setup, State};
use crate::will::{Click, Will};
use crate::words::{self, Line, Row};
use crate::work::{pace, Task, Worker};
use chilpa_library::Library;
use chilpa_sonic::{Ask, Desk, Doing, Job, Progress, Standing};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// For how long after the document is asked for somebody is looking at it.
const LOOKING: Duration = Duration::from_secs(5);
/// Between two readings of the library while a pass goes on, and this many
/// times what the last one took, so it stays a small part of the work.
const GAP: Duration = Duration::from_secs(2);
const SPACING: u32 = 20;

/// Where the library is. It is asked each time: a test moves it.
type Place = Box<dyn Fn() -> PathBuf + Send>;

/// What came of a look at the passes.
#[derive(Default)]
pub struct Said {
    pub events: Vec<Progress>,
    /// Moods is ready for the first time since the listener said yes to it:
    /// what the question said that comes with it is to be done now.
    pub began: bool,
}

/// One reading of the library, on its way.
struct Look {
    answer: std::sync::mpsc::Receiver<Result<Read, String>>,
    began: Instant,
    stops: u64,
}

pub struct Moods {
    /// The passes, and the folders that go first.
    pub desk: Desk,
    place: Place,
    host: Arc<dyn Host>,
    will: Arc<Will>,
    board: Arc<Board>,
    revision: Arc<AtomicU64>,
    tasks: Option<Sender<Task>>,
    meter: Meter,
    clock: Instant,
    asked_for: Option<Instant>,
    look: Option<Look>,
    /// When the last reading ended, and what it took.
    looked: Option<(Instant, Duration)>,
    /// What was promised was told of, and is done by the next look.
    told: bool,
}

impl Moods {
    pub fn new(host: Arc<dyn Host>, store: Arc<dyn Store>, place: impl Fn() -> PathBuf + Send + 'static) -> Self {
        let will = Arc::new(Will::new(store));
        let mut desk = Desk::default();
        desk.set_pace(pace(will.prefs().speed()));
        let board = Board::default();
        board.change(|seen| seen.stale = true);
        Self {
            desk,
            place: Box::new(place),
            host,
            will,
            board: Arc::new(board),
            revision: Arc::default(),
            tasks: None,
            meter: Meter::default(),
            clock: Instant::now(),
            asked_for: None,
            look: None,
            looked: None,
            told: false,
        }
    }

    /// Whether the switch is on. `None` when it was never touched.
    pub fn on(&self) -> Option<bool> {
        self.will.on()
    }

    /// What the listener wants, for whoever has the plugins: one taken back
    /// in Plugins takes the yes it had with it.
    pub fn will(&self) -> &Arc<Will> {
        &self.will
    }

    pub fn prefs(&self) -> Prefs {
        self.will.prefs()
    }

    /// Goes up each time the moods may not be what they were.
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    /// Whether a pass has the library open, for whoever reads how it stands.
    pub fn is_hearing(&self) -> bool {
        self.desk.is_open()
    }

    pub fn editor(&self) -> Editor {
        Editor { path: (self.place)(), revision: self.revision.clone(), hearing: self.desk.is_open() || self.desk.busy() }
    }

    /// Chilpa opened and its plugins are loaded, or known not to be.
    pub fn opened(&mut self) {
        // Nothing of a Moods that is off goes on, and nothing asks for it.
        if self.will.on() != Some(false) {
            self.hand(Task::Opened(self.will.click()));
        } else if self.tasks.is_some() {
            // Turned off while they were loading.
            self.hand(Task::Off);
        }
    }

    /// The switch on, "Try again", "Set it up" and "Turn it back on".
    pub fn ask(&mut self) {
        self.hand(Task::On(self.will.click()));
    }

    /// Yes to the question of that number.
    pub fn accept(&mut self, question: u64) {
        self.hand(Task::Accept(self.will.click(), question));
    }

    pub fn decline(&mut self, question: u64) {
        self.hand(Task::Decline(question));
    }

    /// The switch off. What was heard, the models and the plugin's approval
    /// stay.
    pub fn off(&mut self) {
        self.stop();
        self.hand(Task::Off);
        // The thread may be in the middle of a long call: the choice does not
        // wait for it to be saved.
        let (will, board) = (self.will.clone(), self.board.clone());
        let saving = std::thread::Builder::new().name("chilpa-moods-off".into()).spawn(move || {
            let _ = will.save();
            board.change(|_| {});
        });
        if let Err(error) = saving {
            eprintln!("chilpa-moods: no thread to save it is off: {error}");
        }
    }

    /// Stops turning Moods on, which leaves it off.
    pub fn cancel(&mut self) {
        self.off();
    }

    fn stop(&mut self) {
        self.will.turn_off();
        let prefs = self.will.prefs();
        prefs.promise(false);
        if prefs.held() != Held::Listener {
            prefs.hold(Held::Off);
        }
        self.desk.cancel(&(self.place)());
        self.board.change(|seen| {
            seen.stops += 1;
            seen.began = false;
            seen.orders.clear();
            seen.goes = None;
        });
    }

    /// "Remove what Moods learned": the results, the models, and the switch
    /// off. What the listener took out of a mood stays out.
    pub fn forget(&mut self) {
        self.stop();
        // Nor is there anything paused.
        self.will.prefs().hold(Held::Nobody);
        self.board.change(|seen| seen.forgetting = true);
        self.hand(Task::Forget);
    }

    /// The passes stop until the listener says, even over a restart. What is
    /// ready goes on being used.
    pub fn pause(&mut self) {
        let goes = self.face().actions().contains(&"pause");
        if goes {
            self.will.prefs().hold(Held::Listener);
        }
        self.desk.cancel(&(self.place)());
        if goes {
            self.passes_now(false);
        }
    }

    /// They go on, with what failed and with what waits for tracks that could
    /// not be reached.
    pub fn resume(&mut self) {
        self.passes_now(true);
        let prefs = self.will.prefs();
        prefs.hold(Held::Nobody);
        let stops = self.board.seen().stops;
        self.carry_out(Order { want: Want::Begin, scope: scope(prefs.tracks()), pace: pace(prefs.speed()), stops });
    }

    /// Shows at once what the listener did, before the library says it.
    fn passes_now(&mut self, go: bool) {
        self.board.change(|seen| {
            seen.stops += 1;
            seen.orders.clear();
            seen.told(go);
        });
    }

    /// The choices of the listener, by their names. They are read from the
    /// preferences: a page asks for them when it opens and after a change.
    pub fn choices(&self) -> Value {
        let prefs = self.will.prefs();
        json!({"tracks": prefs.tracks().key(), "speed": prefs.speed().key(), "suggest_tags": prefs.suggest_tags()})
    }

    /// Another speed. The pass that runs leaves and goes on with it: nothing
    /// heard is heard again.
    pub fn set_speed(&mut self, speed: Speed) -> Result<(), String> {
        self.will.prefs().set_speed(speed)?;
        self.desk.set_pace(pace(speed));
        self.desk.make_way();
        self.meter.restart();
        Ok(())
    }

    /// Other tracks to listen to.
    pub fn set_tracks(&mut self, tracks: Tracks) -> Result<(), String> {
        self.will.prefs().set_tracks(tracks)?;
        if self.will.on() == Some(true) {
            let stops = self.board.seen().stops;
            self.hand(Task::Scope(stops));
        }
        Ok(())
    }

    pub fn set_suggest_tags(&self, on: bool) -> Result<(), String> {
        self.will.prefs().set_suggest_tags(on)
    }

    /// A scan ended, or a server changed, and `grew` says whether anything
    /// was added to the library.
    pub fn scanned(&mut self, grew: bool) {
        self.desk.look_again();
        self.board.change(|seen| seen.stale = true);
        if grew && self.will.on() == Some(true) {
            let stops = self.board.seen().stops;
            self.hand(Task::Grew(stops));
        }
    }

    /// Something was done with its plugin in Plugins, or it came back.
    pub fn plugin_changed(&mut self) {
        self.notice(Notice::Plugin);
    }

    /// Something was done in Plugins, and it is not known with which.
    pub fn plugins_changed(&mut self) {
        self.notice(Notice::Plugins);
    }

    /// Chilpa is not in offline mode any more.
    pub fn online(&mut self) {
        self.notice(Notice::Network);
    }

    fn notice(&mut self, notice: Notice) {
        if self.will.on() == Some(true) {
            self.hand(Task::LookOver(self.will.click(), notice));
        }
    }

    fn hand(&mut self, task: Task) {
        if let Some(tasks) = &self.tasks {
            if tasks.send(task).is_ok() {
                return;
            }
        }
        let (tasks, orders) = channel();
        let worker = Worker {
            setup: Setup::new(self.host.clone(), self.will.clone()),
            will: self.will.clone(),
            board: self.board.clone(),
            path: (self.place)(),
            moods: self.revision.clone(),
        };
        match std::thread::Builder::new().name("chilpa-moods-setup".into()).spawn(move || worker.run(&orders)) {
            Ok(_) => {
                let _ = tasks.send(task);
                self.tasks = Some(tasks);
            }
            Err(error) => self.board.change(|seen| seen.trouble = error.to_string()),
        }
    }

    /// Takes in what happened since the last look, and has a pass begin when
    /// `free` says that it may. The window's thread calls it on every tick.
    pub fn advance(&mut self, free: bool, start: impl FnOnce(Ask) -> Job) -> Said {
        // Kept until it was done, in case Chilpa closes in between.
        if std::mem::take(&mut self.told) {
            self.will.prefs().promise(false);
        }
        let mut said = Said::default();
        let (orders, stops, began) = {
            let mut seen = self.board.seen();
            (std::mem::take(&mut seen.orders), seen.stops, std::mem::take(&mut seen.began))
        };
        said.began = began && self.will.on() == Some(true);
        self.told = said.began;
        for order in orders.into_iter().filter(|order| order.stops == stops) {
            self.carry_out(order);
        }
        said.events = self.desk.advance(free, start);
        for event in &said.events {
            match event {
                Progress::Counted { .. } => self.meter.restart(),
                Progress::Advanced { done, .. } => self.meter.done(*done, self.clock.elapsed()),
                Progress::Moods => {
                    self.revision.fetch_add(1, Ordering::Relaxed);
                }
                _ => {}
            }
        }
        if !said.events.is_empty() {
            // How one ended is worth reading at once.
            if !said.events.iter().all(|event| matches!(event, Progress::Advanced { .. })) {
                self.looked = None;
            }
            // The library knows of one that began, or ended.
            self.board.change(|seen| {
                seen.stale = true;
                seen.goes = seen.goes.filter(|goes| !goes);
            });
        }
        self.board.set_open(self.desk.is_open());
        self.read();
        said
    }

    fn carry_out(&mut self, order: Order) {
        let path = (self.place)();
        self.desk.set_pace(order.pace);
        // One that begins is not paused any more, as one that was paused with
        // nothing left to hear.
        let prefs = self.will.prefs();
        if matches!(order.want, Want::Grew | Want::Scope) && prefs.held() == Held::Listener {
            prefs.hold(Held::Nobody);
        }
        match order.want {
            Want::Begin => {
                self.desk.go_on(&path);
                // One that runs for the listener already is what they ask for.
                if !self.desk.busy() {
                    self.desk.follow(&path, order.scope);
                }
            }
            Want::GoOn => self.desk.go_on(&path),
            Want::Back { more } => {
                self.desk.back(&path);
                if more {
                    self.desk.follow(&path, order.scope);
                }
            }
            Want::Grew => self.desk.follow(&path, order.scope),
            Want::Scope => {
                self.desk.make_way();
                self.desk.follow(&path, order.scope);
            }
        }
    }

    /// Has the library read when somebody looks and it may say something new.
    fn read(&mut self) {
        if let Some(look) = &self.look {
            let Ok(answer) = look.answer.try_recv() else { return };
            let (began, stops) = (look.began, look.stops);
            self.look = None;
            self.looked = Some((Instant::now(), began.elapsed()));
            self.board.change(|seen| {
                // From before the listener stopped it, or had it go on.
                if seen.stops != stops {
                    seen.stale = true;
                    return;
                }
                seen.unread = answer.is_err();
                match answer {
                    Ok(read) => seen.take(read),
                    Err(error) => eprintln!("chilpa-moods: the library could not be read: {error}"),
                }
            });
        }
        let looking = self.asked_for.is_some_and(|asked| asked.elapsed() < LOOKING);
        let soon = self.looked.is_some_and(|(ended, took)| ended.elapsed() < GAP.max(took * SPACING));
        let stops = {
            let mut seen = self.board.seen();
            if !looking || soon || !seen.stale {
                return;
            }
            seen.stale = false;
            seen.stops
        };
        let (path, host, running) = ((self.place)(), self.host.clone(), self.desk.is_open());
        let (tell, answer) = channel();
        let spawned = std::thread::Builder::new().name("chilpa-moods-look".into()).spawn(move || {
            let read = || -> chilpa_sonic::Result<Read> {
                let library = Library::open_read_only(&path)?;
                Ok(Read { standing: chilpa_sonic::progress(&library, running)?, bytes: chilpa_sonic::space(&library)? + host.space() })
            };
            let _ = tell.send(read().map_err(|error| error.to_string()));
        });
        match spawned {
            Ok(_) => self.look = Some(Look { answer, began: Instant::now(), stops }),
            Err(error) => eprintln!("chilpa-moods: no thread to read the library: {error}"),
        }
    }

    pub fn face(&self) -> Face {
        let seen = self.board.seen();
        let standing = seen.read.as_ref().map(|read| &read.standing);
        let doing = self.desk.doing();
        let left = standing.filter(|_| doing == Doing::Hearing).and_then(|standing| self.meter.left(ahead(standing)));
        let setup = seen.setup.as_ref().filter(|(click, _)| self.will.stands(*click)).map(|(_, state): &(Click, State)| state);
        Face::of(&face::Seen { on: self.will.on(), unsaved: self.will.unsaved(), setup, standing, doing, left })
    }

    /// Goes up when the document may say something else. It costs nothing to
    /// ask, so a line that is not on screen need not read the document.
    pub fn document_revision(&self) -> u64 {
        self.board.seen().revision
    }

    /// Somebody is looking, and is for a few seconds: what they see is read.
    pub(crate) fn look(&mut self) {
        self.asked_for = Some(Instant::now());
    }

    /// Whether a screen that shows Moods has to look again: it works, or what
    /// was asked is not known yet.
    pub fn unsettled(&self) -> bool {
        let (waits, forgetting) = {
            let seen = self.board.seen();
            (seen.read.is_none() && !seen.unread, seen.forgetting)
        };
        waits || forgetting || self.face().working()
    }

    /// Bytes that "Remove what Moods learned" would free, once they are read.
    pub(crate) fn bytes(&self) -> Option<u64> {
        self.board.seen().read.as_ref().map(|read| read.bytes)
    }

    fn line(&self) -> Line {
        let face = self.face();
        let seen = self.board.seen();
        words::line(&face, seen.read.as_ref().map(|read| &read.standing), seen.forgetting, &seen.trouble)
    }

    pub(crate) fn progress_row(&self) -> Row {
        let (face, line) = (self.face(), self.line());
        words::progress(&line, &face, self.board.seen().read.as_ref().map(|read| &read.standing))
    }

    /// Everything the screens show of Moods but the moods themselves. Whoever
    /// asks is taken to be looking, for a few seconds.
    pub fn document(&mut self) -> Value {
        self.look();
        let face = self.face();
        let line = self.line().document();
        let seen = self.board.seen();
        let read = seen.read.as_ref();
        let mut document = json!({
            "face": face.key(),
            "working": face.working(),
            "actions": face.actions(),
            "line": line,
            "on": self.will.on() == Some(true),
            "forgetting": seen.forgetting,
            "trouble": seen.trouble,
            "unread": seen.unread,
            "bytes": read.map(|read| read.bytes),
            "tracks": read.map(|read| json!({
                "done": read.standing.done,
                "given_up": read.standing.given_up,
                "total": read.standing.total,
                "played": read.standing.played,
                "played_done": read.standing.played_done,
                "on_servers": read.standing.on_servers,
            })),
        });
        document[face.key()] = face.details();
        document
    }
}

/// Tracks still to hear of the part the listener is told of: what was played,
/// and then the rest.
fn ahead(standing: &Standing) -> usize {
    match standing.played.saturating_sub(standing.played_done) {
        0 => standing.total.saturating_sub(standing.done),
        played => played,
    }
}

fn scope(tracks: Tracks) -> chilpa_sonic::Scope {
    chilpa_sonic::Scope { folder: None, only_played: tracks == Tracks::Played }
}

impl Drop for Moods {
    /// Chilpa closes: an off that is not on the disk yet has a last try.
    fn drop(&mut self) {
        if self.will.on() == Some(false) {
            let _ = self.will.save();
        }
    }
}

#[cfg(test)]
mod tests;
