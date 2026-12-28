//! Moods as QML reads it: how it goes, its question and its shelves.
//!
//! Nothing here has a clock. The window's own tick calls `publish`, which
//! compares two numbers; how Moods goes is read again only while a page that
//! shows it is on screen (`watch`), and the shelves are read by the queries
//! thread when a page opens and, while it has gaps, when the moods changed.
#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// How it goes, as JSON (`Moods::document`).
        #[qproperty(QString, face, READ, NOTIFY)]
        /// It changes by itself.
        #[qproperty(bool, working, READ, NOTIFY)]
        /// What turning it on asks, as JSON; empty with nothing to ask.
        #[qproperty(QString, question, READ, NOTIFY)]
        type Moods = super::MoodsRust;

        /// Reads again how it goes.
        #[qinvokable]
        fn look(self: Pin<&mut Moods>);
        /// A page that shows it came on screen, or left.
        #[qinvokable]
        fn watch(self: Pin<&mut Moods>, shown: bool);
        /// Something the listener pressed, by the name the document gives it.
        #[qinvokable]
        fn act(self: Pin<&mut Moods>, action: &QString);
        #[qinvokable]
        fn accept(self: Pin<&mut Moods>, question: i32);
        #[qinvokable]
        fn decline(self: Pin<&mut Moods>, question: i32);

        /// A page opened: its shelves are read once, and `arrived` or `failed`
        /// answers. Gives the visit `leave` takes back.
        #[qinvokable]
        fn open(self: Pin<&mut Moods>) -> i32;
        #[qinvokable]
        fn leave(self: Pin<&mut Moods>, visit: i32);
        #[qsignal]
        fn arrived(self: Pin<&mut Moods>, visit: i32, moods: QString, seeds: QString);
        #[qsignal]
        fn failed(self: Pin<&mut Moods>, visit: i32);
        /// Moods that can be played by now and could not when the page opened.
        #[qsignal]
        fn filled(self: Pin<&mut Moods>, visit: i32, moods: QString, seeds: QString);

        /// Plays a mood by its key, or what sounds like a track by its id.
        #[qinvokable]
        fn play(self: &Moods, track: i64, key: &QString);
    }

    impl cxx_qt::Threading for Moods {}
    impl cxx_qt::Initialize for Moods {}
}

use crate::page::{Page, Shelves};
use chilpa_api::MoodCard;
use chilpa_qt_kit::{app, page_query};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::cell::{Cell, RefCell};
use std::pin::Pin;

#[derive(Default)]
pub struct MoodsRust {
    face: QString,
    working: bool,
    question: QString,
    /// Pages on screen that show how it goes.
    watching: usize,
    /// The page open, zero with none, and what it shows.
    visit: i32,
    visits: i32,
    moods: Vec<MoodCard>,
    seeds: Vec<i64>,
    /// The shelves were read, and are not being read.
    settled: bool,
    /// The moods as they were when they were read last.
    seen: u64,
}

thread_local! {
    static THREAD: RefCell<Option<cxx_qt::CxxQtThread<qobject::Moods>>> = const { RefCell::new(None) };
    /// The document and the moods as the page was last told of them.
    static TOLD: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

/// Called by the window's tick: tells the page when there is something new,
/// and costs two comparisons when there is not.
pub fn publish() {
    let now = app::with(|api| (api.moods().document_revision(), api.moods().revision()));
    if TOLD.replace(now) == now { return; }
    THREAD.with(|slot| {
        if let Some(thread) = slot.borrow().as_ref() {
            let _ = thread.queue(|mut moods| {
                moods.as_mut().moved();
                moods.fill();
            });
        }
    });
}

/// Another order for each play.
pub(crate) fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos() as u64)
}

/// Starts a mood, as played from its page.
pub(crate) fn start(track: i64, key: &str, paths: &[String], shuffled: bool) {
    if paths.is_empty() { return; }
    app::with(|api| api.play_mood(track, key, paths, shuffled));
}

impl cxx_qt::Initialize for qobject::Moods {
    fn initialize(mut self: Pin<&mut Self>) {
        let thread = self.qt_thread();
        THREAD.with(|slot| *slot.borrow_mut() = Some(thread));
        self.as_mut().ask();
        self.look();
    }
}

impl qobject::Moods {
    pub fn look(mut self: Pin<&mut Self>) {
        let document = app::with(|api| api.moods().document());
        let working = document["working"] == true || document["forgetting"] == true;
        let face = QString::from(&document.to_string());
        if self.rust().face != face {
            self.as_mut().rust_mut().face = face;
            self.as_mut().face_changed();
        }
        if self.rust().working != working {
            self.as_mut().rust_mut().working = working;
            self.working_changed();
        }
    }

    /// The question is for whoever turned Moods on, on its page or not.
    fn ask(mut self: Pin<&mut Self>) {
        let question = app::with(|api| match api.moods().face() {
            face if face.key() == "confirming" => {
                let mut asks = api.moods().document()["confirming"].take();
                // It turns on with Moods, unless the listener ever chose.
                asks["infinite"] = api.preference("queue.infinite").is_none().into();
                QString::from(&asks.to_string())
            }
            _ => QString::default(),
        });
        if self.rust().question != question {
            self.as_mut().rust_mut().question = question;
            self.question_changed();
        }
    }

    fn moved(mut self: Pin<&mut Self>) {
        self.as_mut().ask();
        if self.rust().watching > 0 { self.look(); }
    }

    pub fn watch(mut self: Pin<&mut Self>, shown: bool) {
        let watching = self.rust().watching;
        self.as_mut().rust_mut().watching = if shown { watching + 1 } else { watching.saturating_sub(1) };
        if shown {
            self.as_mut().look();
            self.fill();
        }
    }

    pub fn act(mut self: Pin<&mut Self>, action: &QString) {
        app::with(|api| api.moods().act(&action.to_string()));
        self.as_mut().ask();
        self.look();
    }

    pub fn accept(mut self: Pin<&mut Self>, question: i32) {
        app::with(|api| api.moods().accept(question as u64));
        self.as_mut().ask();
        self.look();
    }

    pub fn decline(mut self: Pin<&mut Self>, question: i32) {
        app::with(|api| api.moods().decline(question as u64));
        self.as_mut().ask();
        self.look();
    }

    pub fn open(mut self: Pin<&mut Self>) -> i32 {
        let visit = self.rust().visits.wrapping_add(1);
        let mut page = self.as_mut().rust_mut();
        (page.visits, page.visit, page.settled) = (visit, visit, false);
        (page.moods, page.seeds) = Default::default();
        drop(page);
        self.read(visit, false);
        visit
    }

    pub fn leave(mut self: Pin<&mut Self>, visit: i32) {
        // A page that came after is the one open.
        if visit != self.rust().visit { return; }
        let mut page = self.as_mut().rust_mut();
        (page.visit, page.settled) = (0, false);
        (page.moods, page.seeds) = Default::default();
    }

    /// Reads the shelves again for the gaps of the page open, when it has any
    /// and somebody is looking.
    fn fill(mut self: Pin<&mut Self>) {
        let page = self.rust();
        if page.visit == 0 || !page.settled || page.watching == 0 || !chilpa_api::mood_shelf::has_gaps(&page.moods, &page.seeds) { return; }
        if page.seen == app::with(|api| api.moods().revision()) { return; }
        let visit = page.visit;
        self.as_mut().rust_mut().settled = false;
        self.read(visit, true);
    }

    fn read(mut self: Pin<&mut Self>, visit: i32, again: bool) {
        self.as_mut().rust_mut().seen = app::with(|api| api.moods().revision());
        page_query::query(
            self.qt_thread(),
            Shelves::read,
            move |moods, shelves| match shelves {
                Ok(shelves) if again => moods.take_gaps(visit, shelves),
                Ok(shelves) => moods.take(visit, shelves),
                Err(error) => moods.unread(visit, again, &error),
            },
            move |moods, error| moods.unread(visit, again, &error),
        );
    }

    fn unread(mut self: Pin<&mut Self>, visit: i32, again: bool, error: &str) {
        eprintln!("chilpa-moods: the moods could not be read: {error}");
        if self.rust().visit != visit { return; }
        // One that is open keeps what it shows.
        self.as_mut().rust_mut().settled = again;
        if !again { self.failed(visit); }
    }

    fn take(mut self: Pin<&mut Self>, visit: i32, shelves: Shelves) {
        if self.rust().visit != visit { return; }
        let (cards, seeds) = (Shelves::moods_document(&shelves.moods).to_string(), shelves.seeds_document(&shelves.seeds).to_string());
        let mut page = self.as_mut().rust_mut();
        (page.moods, page.seeds, page.settled) = (shelves.moods, shelves.seeds, true);
        drop(page);
        self.as_mut().arrived(visit, QString::from(&cards), QString::from(&seeds));
        self.fill();
    }

    fn take_gaps(mut self: Pin<&mut Self>, visit: i32, now: Shelves) {
        if self.rust().visit != visit { return; }
        self.as_mut().rust_mut().settled = true;
        let cards = chilpa_api::mood_shelf::filled(&self.rust().moods, now.moods.clone());
        let seeds = chilpa_api::mood_shelf::filled_seeds(&self.rust().seeds, now.seeds.clone());
        if !cards.is_empty() || !seeds.is_empty() {
            let mut page = self.as_mut().rust_mut();
            for card in &cards {
                match page.moods.iter_mut().find(|shown| shown.key == card.key) {
                    Some(shown) => *shown = card.clone(),
                    None => page.moods.push(card.clone()),
                }
            }
            if !seeds.is_empty() { page.seeds.clone_from(&seeds); }
            drop(page);
            self.as_mut().filled(visit, QString::from(&Shelves::moods_document(&cards).to_string()), QString::from(&now.seeds_document(&seeds).to_string()));
        }
        self.fill();
    }

    pub fn play(&self, track: i64, key: &QString) {
        let key = key.to_string();
        let asked = key.clone();
        page_query::query(
            self.qt_thread(),
            move |reader| Page::read(reader, track, &asked, seed()),
            move |_, page| match page {
                Ok(page) => start(track, &key, &page.play, false),
                Err(error) => eprintln!("chilpa-moods: a mood could not be read: {error}"),
            },
            |_, error| eprintln!("chilpa-moods: a mood could not be read: {error}"),
        );
    }
}
