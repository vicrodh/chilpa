//! A mood opened, or what sounds like a track, one for each page open. The
//! library is read by the queries thread, and written by a thread that may
//! wait for a pass that has it.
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
        /// What its head says, as JSON; empty until it was read.
        #[qproperty(QString, head, READ, NOTIFY)]
        /// Moves when its tracks are others.
        #[qproperty(i32, changed, READ, NOTIFY)]
        /// It could not be read.
        #[qproperty(bool, failed, READ, NOTIFY)]
        type MoodPage = super::MoodPageRust;

        /// Reads a mood by its key, or what sounds like a track by its id.
        #[qinvokable]
        fn load(self: Pin<&mut MoodPage>, track: i64, key: &QString);
        /// The page is gone, and its tracks with it.
        #[qinvokable]
        fn leave(self: &MoodPage);
        #[qinvokable]
        fn play(self: &MoodPage, shuffled: bool);
        /// The copies that can play of a track, when they are more than one.
        #[qinvokable]
        fn copies(self: &MoodPage, track: i64) -> i32;

        /// "Not this one": the row goes, and the track and all its copies stay
        /// out of this mood for good. `refused` when it could not be kept.
        #[qinvokable]
        fn reject(self: Pin<&mut MoodPage>, row: i32);
        /// Puts back the last one taken out.
        #[qinvokable]
        fn undo(self: Pin<&mut MoodPage>);
        #[qsignal]
        fn rejected(self: Pin<&mut MoodPage>, title: QString);
        #[qsignal]
        fn refused(self: Pin<&mut MoodPage>, reason: QString);

        /// Keeps its tracks as a playlist; `saved` gives its id.
        #[qinvokable]
        fn save_playlist(self: &MoodPage, name: &QString);
        #[qsignal]
        fn saved(self: Pin<&mut MoodPage>, playlist: i64);
        /// Puts the tag of this mood on its tracks; `kept` says how many had
        /// not got it.
        #[qinvokable]
        fn keep_as_tag(self: &MoodPage);
        #[qsignal]
        fn kept(self: Pin<&mut MoodPage>, tracks: i32);
    }

    impl cxx_qt::Threading for MoodPage {}
}

use super::moods::{seed, start};
use crate::page::{Page, Taken};
use chilpa_api::MoodEditor;
use chilpa_qt_kit::{app, page_query};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::pin::Pin;
use std::sync::mpsc::{channel, Sender};

type Write = Box<dyn FnOnce() + Send>;

#[derive(Default)]
pub struct MoodPageRust {
    head: QString,
    changed: i32,
    failed: bool,
    track: i64,
    key: String,
    page: Page,
    /// The last one taken out, which Undo puts back.
    taken: Option<Taken>,
    /// An older reading that arrives late is dropped.
    asked: u64,
    /// The thread that writes, in the order it was asked, once there is one.
    writer: std::cell::RefCell<Option<Sender<Write>>>,
}

thread_local! {
    /// Two pages never have the same number, so a list tells their tracks
    /// apart.
    static CHANGES: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}

impl qobject::MoodPage {
    pub fn load(mut self: Pin<&mut Self>, track: i64, key: &QString) {
        let key = key.to_string();
        let asked = self.rust().asked.wrapping_add(1);
        let mut page = self.as_mut().rust_mut();
        (page.asked, page.track, page.key, page.taken) = (asked, track, key.clone(), None);
        drop(page);
        self.as_mut().set_failed(false);
        page_query::query(
            self.qt_thread(),
            move |reader| Page::read(reader, track, &key, seed()),
            move |page, read| if page.rust().asked == asked {
                match read {
                    Ok(read) => { let mut page = page; page.as_mut().rust_mut().page = read; page.show(); }
                    Err(error) => page.unread(&error),
                }
            },
            move |page, error| if page.rust().asked == asked { page.unread(&error) },
        );
    }

    fn unread(self: Pin<&mut Self>, error: &str) {
        eprintln!("chilpa-moods: a mood could not be read: {error}");
        self.set_failed(true);
    }

    fn set_failed(mut self: Pin<&mut Self>, failed: bool) {
        if self.rust().failed != failed {
            self.as_mut().rust_mut().failed = failed;
            self.failed_changed();
        }
    }

    /// Hands the tracks to the list, and says what they are.
    fn show(mut self: Pin<&mut Self>) {
        let page = self.rust();
        crate::show(page.track, &page.key, page.page.rows.clone());
        let head = QString::from(&page.page.document().to_string());
        let changed = CHANGES.with(|changes| { changes.set(changes.get().wrapping_add(1)); changes.get() });
        let mut page = self.as_mut().rust_mut();
        (page.head, page.changed) = (head, changed);
        drop(page);
        self.as_mut().head_changed();
        self.changed_changed();
    }

    pub fn leave(&self) { crate::put_away(self.rust().track, &self.rust().key); }

    pub fn play(&self, shuffled: bool) {
        let page = self.rust();
        start(page.track, &page.key, &page.page.play, shuffled);
    }

    pub fn copies(&self, track: i64) -> i32 { self.rust().page.copies.get(&track).map_or(1, |copies| *copies as i32) }

    /// Runs `write` where it may wait, after the ones before it, and `then`
    /// back here.
    fn write<R: Send + 'static>(&self, write: impl FnOnce(&MoodEditor) -> Result<R, String> + Send + 'static, then: impl FnOnce(Pin<&mut Self>, Result<R, String>) + Send + 'static) {
        let (thread, editor) = (self.qt_thread(), app::with(|api| api.moods().editor()));
        let work: Write = Box::new(move || {
            let done = write(&editor);
            let _ = thread.queue(move |page| then(page, done));
        });
        let mut writer = self.rust().writer.borrow_mut();
        let tell = writer.get_or_insert_with(|| {
            let (tell, told) = channel::<Write>();
            // It ends with the page, after what was asked of it.
            if let Err(error) = std::thread::Builder::new().name("chilpa-mood-edits".into()).spawn(move || told.into_iter().for_each(|work| work())) {
                eprintln!("chilpa-moods: no thread to write: {error}");
            }
            tell
        });
        if tell.send(work).is_err() { *writer = None; }
    }

    pub fn reject(mut self: Pin<&mut Self>, row: i32) {
        let Some(taken) = usize::try_from(row).ok().and_then(|row| self.as_mut().rust_mut().page.take(row)) else { return };
        let (track, title) = (taken.track.id, taken.track.title.clone());
        self.as_mut().rust_mut().taken = Some(taken.clone());
        self.as_mut().show();
        self.as_mut().rejected(QString::from(&title));
        let key = self.rust().key.clone();
        self.write(move |editor| editor.reject(&key, track), move |mut page, done| if done != Ok(true) {
            // It is as it was, with nothing to undo.
            if page.rust().taken.as_ref().is_some_and(|last| last.track.id == track) { page.as_mut().rust_mut().taken = None; }
            page.as_mut().rust_mut().page.put_back(taken);
            page.as_mut().show();
            page.refused(QString::from(&done.err().unwrap_or_default()));
        });
    }

    pub fn undo(mut self: Pin<&mut Self>) {
        let Some(taken) = self.as_mut().rust_mut().taken.take() else { return };
        let (track, key) = (taken.track.id, self.rust().key.clone());
        self.as_mut().rust_mut().page.put_back(taken);
        self.as_mut().show();
        self.write(move |editor| editor.undo(&key, track), move |mut page, done| if done != Ok(true) {
            let row = page.rust().page.rows.iter().position(|row| row.id == track);
            if let Some(taken) = row.and_then(|row| page.as_mut().rust_mut().page.take(row)) { page.as_mut().rust_mut().taken = Some(taken); }
            page.as_mut().show();
            page.refused(QString::from(&done.err().unwrap_or_default()));
        });
    }

    fn tracks(&self) -> Vec<i64> { self.rust().page.rows.iter().map(|row| row.id).collect() }

    pub fn save_playlist(&self, name: &QString) {
        let (name, tracks) = (name.to_string(), self.tracks());
        self.write(move |editor| editor.keep_as_playlist(&name, &tracks), |page, done| match done {
            Ok(id) => page.saved(id),
            Err(error) => page.refused(QString::from(&error)),
        });
    }

    pub fn keep_as_tag(&self) {
        let (key, tracks) = (self.rust().key.clone(), self.tracks());
        self.write(move |editor| editor.keep_as_tag(&key, &tracks), |page, done| match done {
            Ok(changed) => page.kept(changed as i32),
            Err(error) => page.refused(QString::from(&error)),
        });
    }
}
