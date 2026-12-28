//! Collections as QML reads them. A page is read when it opens and when its
//! collection changes, and what a use of one needs is read on the queries
//! thread. `rev` moves when one is written, and only then.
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
        #[qproperty(i32, rev, READ, NOTIFY)]
        #[qproperty(i64, shown, READ, NOTIFY)]
        #[qproperty(bool, loading, READ, NOTIFY)]
        #[qproperty(QString, page, READ, NOTIFY)]
        /// The command that puts back what was just taken out of the page's
        /// collection, for `write`; empty when there is nothing to put back,
        /// as once something else was played, queued or written.
        #[qproperty(QString, undo, READ, NOTIFY)]
        /// A collection is being written to a file.
        #[qproperty(bool, exporting, READ, NOTIFY)]
        type Mixtapes = super::MixtapesRust;

        /// Every collection, as JSON.
        #[qinvokable]
        fn catalog(self: &Mixtapes, rev: i32) -> QString;
        /// A page arrived: its collection is read. Answers the visit, which
        /// `leave` gives back.
        #[qinvokable]
        fn open(self: Pin<&mut Mixtapes>, id: i64) -> i32;
        #[qinvokable]
        fn leave(self: Pin<&mut Mixtapes>, visit: i32);
        /// Something of a collection was written elsewhere, as a cover made
        /// for it: the list and the page are read again.
        #[qinvokable]
        fn renew(self: Pin<&mut Mixtapes>);

        /// Does what the command says and answers as the facade does; whoever
        /// asked says what went wrong.
        #[qinvokable]
        fn write(self: Pin<&mut Mixtapes>, command: &QString) -> QString;
        /// The same for a menu, which is closed by then: what went wrong goes
        /// to `refused`.
        #[qinvokable]
        fn change(self: Pin<&mut Mixtapes>, command: &QString);
        /// Asks for a picture and makes it the cover.
        #[qinvokable]
        fn choose_cover(self: &Mixtapes, id: i64);

        /// "play", "shuffle", "queue", "next" or "later", with these items,
        /// a list of their ids, in that order, or with all of them when it is
        /// empty.
        #[qinvokable]
        #[cxx_name = "use"]
        fn use_items(self: Pin<&mut Mixtapes>, id: i64, items: &QString, action: &QString);
        /// Something of the page was played or queued by somebody else, as
        /// the tracks of an opened row: there is nothing to put back.
        #[qinvokable]
        fn moved_on(self: Pin<&mut Mixtapes>);
        /// Where an item opens, as JSON, for whoever shows it in place.
        #[qinvokable]
        fn place(self: &Mixtapes, item: i64) -> QString;
        /// Whether that record of a source is there but for its tracks, which
        /// are on their way.
        #[qinvokable]
        fn reads(self: &Mixtapes, record: i64) -> bool;
        /// Asks where an item opens, which `item_opened` answers.
        #[qinvokable]
        fn open_item(self: Pin<&mut Mixtapes>, item: i64);
        #[qsignal]
        fn item_opened(self: Pin<&mut Mixtapes>, screen: QString, id: i64, key: QString);

        /// A random mix: its songs are counted, and `mix_ready` tells how
        /// many. Another one ends it.
        #[qinvokable]
        fn mix(self: Pin<&mut Mixtapes>, id: i64);
        #[qsignal]
        fn mix_ready(self: Pin<&mut Mixtapes>, answer: QString);
        /// Answers how many songs went in, zero when that mix was over.
        #[qinvokable]
        fn play_mix(self: Pin<&mut Mixtapes>, ticket: f64, size: i32) -> i32;
        /// Its window was closed; zero is the one still being counted.
        #[qinvokable]
        fn drop_mix(self: Pin<&mut Mixtapes>, ticket: f64);

        /// Something of the window's is to be kept in a collection: "album",
        /// "tracks", "playlist", "smart" or "items" of another, and its ids. `asking` says at
        /// once that it is being read, and `asked` answers.
        #[qinvokable]
        fn ask(self: Pin<&mut Mixtapes>, kind: &QString, ids: &QString);
        /// The same of what a search found, as its model gives it.
        #[qinvokable]
        fn offer(self: Pin<&mut Mixtapes>, found: &QString);
        /// Each request has its number, so that whoever waits for one knows
        /// the answer of another.
        #[qsignal]
        fn asking(self: Pin<&mut Mixtapes>, request: i32);
        /// The items as `write` takes them, and what to say of them and where
        /// they can go (`chilpa_mixtapes::Offer`).
        #[qsignal]
        fn asked(self: Pin<&mut Mixtapes>, request: i32, items: QString, shown: QString);

        /// Asks for a file and writes a collection's tracks to it, which
        /// `exported` tells of: `{written, left_out, missed, error}`. "Plain"
        /// leaves every file out.
        #[qinvokable]
        fn export_to(self: &Mixtapes, id: i64, plain: bool);
        /// Gives up the one there is: nothing more is asked for or written.
        /// There is none until a path was chosen, so it does not close the
        /// dialog, and what is chosen there afterwards is written.
        #[qinvokable]
        fn cancel_export(self: Pin<&mut Mixtapes>);
        #[qsignal]
        fn exported(self: Pin<&mut Mixtapes>, result: QString);

        /// A menu anywhere asks for the editor; zero is a new one.
        #[qsignal]
        fn edit_asked(self: Pin<&mut Mixtapes>, id: i64);
        /// The same, to write what it says of itself.
        #[qsignal]
        fn describe_asked(self: Pin<&mut Mixtapes>, id: i64);
        #[qsignal]
        fn delete_asked(self: Pin<&mut Mixtapes>, id: i64, name: QString);
        /// Something asked could not be done, and why.
        #[qsignal]
        fn refused(self: Pin<&mut Mixtapes>, reason: QString);
        /// A collection is gone; a page showing it goes too.
        #[qsignal]
        fn removed(self: Pin<&mut Mixtapes>, id: i64);
    }

    impl cxx_qt::Threading for Mixtapes {}
}

use chilpa_api::{Chilpa, Post};
use chilpa_qt_kit::bridge::queue_activity;
use chilpa_qt_kit::dialogs::{self, Ask};
use chilpa_qt_kit::{app, page_query};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

#[derive(Default)]
pub struct MixtapesRust {
    rev: i32,
    /// The collection on screen, zero when none is.
    shown: i64,
    loading: bool,
    /// The page's document; empty until it was read.
    page: QString,
    undo: QString,
    visit: i32,
    // The last page and the last mix asked for: an older one that arrives
    // late is dropped.
    reading: u64,
    mixing: u64,
    /// How many times something to add was asked about.
    requests: i32,
    /// The ticket of the mix the facade has open, zero when none is.
    mixed: u64,
    exporting: bool,
    /// The last file asked for, as those above.
    writing: u64,
    /// Held while that file is wanted.
    wanted: Option<Arc<()>>,
}

fn parsed(text: &str) -> Value { serde_json::from_str(text).unwrap_or_default() }
fn said<'a>(answer: &'a Value, field: &str) -> &'a str { answer[field].as_str().unwrap_or_default() }
fn ids(text: &QString) -> Vec<i64> { serde_json::from_str(&text.to_string()).unwrap_or_default() }

/// Takes answers back to the window's thread, where each is work of the
/// queue's; `after` runs once the facade is free again.
fn posting(after: impl Fn() + Send + Sync + 'static) -> Post {
    let after = Arc::new(after);
    Arc::new(move |job| {
        let after = after.clone();
        queue_activity::post(move || {
            app::with(|api| job(api));
            after();
        });
    })
}

impl qobject::Mixtapes {
    pub fn catalog(&self, _rev: i32) -> QString { QString::from(&app::with(|api| api.mixtapes_json())) }

    pub fn open(mut self: Pin<&mut Self>, id: i64) -> i32 {
        let visit = self.rust().visit.wrapping_add(1);
        self.as_mut().rust_mut().visit = visit;
        self.as_mut().turn_to(id);
        self.read();
        visit
    }

    pub fn leave(self: Pin<&mut Self>, visit: i32) {
        // A page that came after has its own on screen already.
        if visit == self.rust().visit { self.turn_to(0); }
    }

    pub fn renew(mut self: Pin<&mut Self>) {
        self.as_mut().set_undo(QString::default());
        self.as_mut().wrote();
        self.read();
    }

    /// Whatever reads the list reads it again.
    fn wrote(mut self: Pin<&mut Self>) {
        let next = self.rust().rev.wrapping_add(1);
        self.as_mut().rust_mut().rev = next;
        self.rev_changed();
    }

    /// Forgets the page there was, with the reading under way.
    fn turn_to(mut self: Pin<&mut Self>, id: i64) {
        let next = self.rust().reading.wrapping_add(1);
        self.as_mut().rust_mut().reading = next;
        self.as_mut().rust_mut().page = QString::default();
        self.as_mut().rust_mut().shown = id;
        self.as_mut().page_changed();
        self.as_mut().shown_changed();
        self.as_mut().set_undo(QString::default());
        self.set_loading(false);
    }

    fn set_loading(mut self: Pin<&mut Self>, loading: bool) {
        if self.rust().loading != loading {
            self.as_mut().rust_mut().loading = loading;
            self.loading_changed();
        }
    }

    fn set_undo(mut self: Pin<&mut Self>, undo: QString) {
        if self.rust().undo != undo {
            self.as_mut().rust_mut().undo = undo;
            self.undo_changed();
        }
    }

    /// Reads the page; what is on screen stays there until the answer.
    fn read(mut self: Pin<&mut Self>) {
        let id = self.rust().shown;
        if id == 0 { return; }
        let asked = self.rust().reading.wrapping_add(1);
        self.as_mut().rust_mut().reading = asked;
        self.as_mut().set_loading(true);
        let arrive = move |mut mixtapes: Pin<&mut Self>, page: String| {
            if asked != mixtapes.rust().reading { return; }
            mixtapes.as_mut().rust_mut().page = QString::from(&page);
            mixtapes.as_mut().page_changed();
            mixtapes.set_loading(false);
        };
        page_query::query(self.qt_thread(), move |reader| reader.mixtape_page(id), arrive,
            move |mixtapes, error| arrive(mixtapes, json!({ "id": 0, "items": [], "error": error }).to_string()));
    }

    pub fn write(mut self: Pin<&mut Self>, command: &QString) -> QString {
        let command = command.to_string();
        let text = app::with(|api| api.write_mixtape(&command));
        let changed = Chilpa::mixtape_changed(&command, &text);
        if changed.id != 0 {
            self.as_mut().wrote();
            let here = !changed.deleted && changed.id == self.rust().shown;
            self.as_mut().set_undo(if here { QString::from(&changed.undo) } else { QString::default() });
            if changed.deleted {
                self.as_mut().removed(changed.id);
            } else if here {
                self.read();
            }
        }
        QString::from(&text)
    }

    pub fn change(mut self: Pin<&mut Self>, command: &QString) {
        let answer = parsed(&self.as_mut().write(command).to_string());
        if !said(&answer, "error").is_empty() { self.refused(QString::from(said(&answer, "error"))); }
    }

    pub fn choose_cover(&self, id: i64) {
        // What the window can draw.
        let filters = vec![(app::t("Images"), ["png", "jpg", "jpeg", "webp"].map(String::from).to_vec())];
        dialogs::ask(self.qt_thread(), app::t("Choose a cover"), Ask::File { filters }, move |mixtapes, path| {
            mixtapes.change(&QString::from(&json!({ "do": "cover", "id": id, "path": path }).to_string()));
        });
    }

    pub fn use_items(mut self: Pin<&mut Self>, id: i64, items: &QString, action: &QString) {
        self.as_mut().set_undo(QString::default());
        let (items, action) = (ids(items), action.to_string());
        let work = app::with(|api| api.begin_queue_work());
        // The busy cursor shows from here on.
        queue_activity::post(|| ());
        page_query::query(self.qt_thread(), move |reader| (reader.mixtape_steps(id, &items), work),
            move |mixtapes, (steps, work)| {
                let begun = steps.map(|steps| app::with(|api| api.use_mixtape(id, &action, steps, posting(|| ()))));
                drop(work);
                queue_activity::post(|| ());
                if let Err(error) = begun { mixtapes.refused(QString::from(&error)); }
            },
            |mixtapes, error| {
                queue_activity::post(|| ());
                mixtapes.refused(QString::from(&error));
            });
    }

    pub fn moved_on(self: Pin<&mut Self>) { self.set_undo(QString::default()); }

    pub fn place(&self, item: i64) -> QString { QString::from(&app::with(|api| api.mixtape_open(item))) }

    pub fn reads(&self, record: i64) -> bool { app::with(|api| api.mixtape_reads(record)) }

    pub fn open_item(self: Pin<&mut Self>, item: i64) {
        let answer = parsed(&app::with(|api| api.mixtape_open(item)));
        if !said(&answer, "error").is_empty() { return self.refused(QString::from(said(&answer, "error"))); }
        if said(&answer, "screen").is_empty() { return; }
        self.item_opened(QString::from(said(&answer, "screen")), answer["id"].as_i64().unwrap_or_default(), QString::from(said(&answer, "key")));
    }

    pub fn mix(mut self: Pin<&mut Self>, id: i64) {
        self.as_mut().end_mix();
        let asked = self.rust().mixing;
        let work = app::with(|api| api.begin_queue_work());
        queue_activity::post(|| ());
        page_query::query(self.qt_thread(), move |reader| (reader.mixtape_steps(id, &[]), work),
            move |mut mixtapes, (steps, work)| {
                // Not if its window was closed while they were read.
                let wanted = asked == mixtapes.rust().mixing;
                match steps {
                    Ok(steps) if wanted => {
                        let thread = mixtapes.qt_thread();
                        let post = posting(move || {
                            let _ = thread.queue(move |mixtapes| {
                                // An older one is heard of after it was closed, and
                                // the answer is given once: it is not for it to take.
                                if asked != mixtapes.rust().mixing { return; }
                                let answer = app::with(|api| api.mix_answer());
                                if !answer.is_empty() { mixtapes.mix_ready(QString::from(&answer)); }
                            });
                        });
                        let ticket = app::with(|api| api.mixtape_mix(id, steps, post));
                        mixtapes.as_mut().rust_mut().mixed = ticket;
                    }
                    Err(error) if wanted => mixtapes.refused(QString::from(&error)),
                    _ => {}
                }
                drop(work);
                queue_activity::post(|| ());
            },
            move |mixtapes, error| {
                queue_activity::post(|| ());
                if asked == mixtapes.rust().mixing { mixtapes.refused(QString::from(&error)); }
            });
    }

    pub fn play_mix(mut self: Pin<&mut Self>, ticket: f64, size: i32) -> i32 {
        self.as_mut().set_undo(QString::default());
        let went = app::with(|api| api.play_mixtape_mix(ticket as u64, usize::try_from(size).unwrap_or_default()));
        queue_activity::post(|| ());
        i32::try_from(went).unwrap_or(i32::MAX)
    }

    pub fn drop_mix(self: Pin<&mut Self>, ticket: f64) {
        // One that is over already does not end the one that came after.
        if ticket == 0.0 || ticket as u64 == self.rust().mixed { self.end_mix(); }
    }

    /// Ends the mix there is, or the one whose items are still being read.
    fn end_mix(mut self: Pin<&mut Self>) {
        let next = self.rust().mixing.wrapping_add(1);
        self.as_mut().rust_mut().mixing = next;
        let ticket = std::mem::take(&mut self.as_mut().rust_mut().mixed);
        if ticket != 0 {
            app::with(|api| api.close_mix(ticket));
            queue_activity::post(|| ());
        }
    }

    pub fn ask(self: Pin<&mut Self>, kind: &QString, chosen: &QString) {
        let (kind, chosen) = (kind.to_string(), ids(chosen));
        self.request(move |reader| reader.mixtape_offer(&kind, &chosen));
    }

    pub fn offer(self: Pin<&mut Self>, found: &QString) {
        let (found, held) = (found.to_string(), app::with(|api| api.mixtape_offer_held()));
        self.request(move |reader| reader.mixtape_offer_given(&found, held));
    }

    fn request(mut self: Pin<&mut Self>, read: impl FnOnce(&chilpa_api::Reader) -> (String, String) + Send + 'static) {
        let request = self.rust().requests.wrapping_add(1);
        self.as_mut().rust_mut().requests = request;
        self.as_mut().asking(request);
        let answer = move |mixtapes: Pin<&mut Self>, (items, shown): (String, String)| mixtapes.asked(request, QString::from(&items), QString::from(&shown));
        page_query::query(self.qt_thread(), read, answer, move |mixtapes, error| answer(mixtapes, ("[]".into(), json!({ "error": error }).to_string())));
    }

    pub fn export_to(&self, id: i64, plain: bool) {
        let (name, filters) = app::with(|api| (api.mixtape_export_name(id, plain), api.export_filters(1, plain)));
        let ask = Ask::Save { suggested: dialogs::file_name(&name), filters };
        dialogs::ask(self.qt_thread(), app::t("Export collection"), ask, move |mixtapes, path| mixtapes.export_file(id, plain, path));
    }

    fn export_file(mut self: Pin<&mut Self>, id: i64, plain: bool, path: PathBuf) {
        self.as_mut().cancel_export();
        self.as_mut().set_exporting(true);
        let asked = self.rust().writing;
        page_query::query(self.qt_thread(), move |reader| reader.mixtape_steps(id, &[]),
            move |mut mixtapes, steps| {
                // It was given up while they were read.
                if asked != mixtapes.rust().writing { return; }
                let steps = match steps {
                    Ok(steps) => steps,
                    Err(error) => return mixtapes.end_export(asked, &json!({ "error": error })),
                };
                let thread = mixtapes.qt_thread();
                let ready = Box::new(move |found: chilpa_api::MixtapeTracks| { let _ = thread.queue(move |mixtapes| mixtapes.write_file(asked, id, plain, path, found)); });
                let wanted = app::with(|api| api.export_mixtape(steps, posting(|| ()), ready));
                mixtapes.as_mut().rust_mut().wanted = wanted;
            },
            move |mixtapes, error| mixtapes.end_export(asked, &json!({ "error": error })));
    }

    fn write_file(self: Pin<&mut Self>, asked: u64, id: i64, plain: bool, path: PathBuf, found: chilpa_api::MixtapeTracks) {
        let Some(wanted) = self.rust().wanted.as_ref().filter(|_| asked == self.rust().writing).map(Arc::downgrade) else { return };
        page_query::query(self.qt_thread(),
            move |reader| {
                let mut answer = parsed(&reader.write_mixtape_file(id, &found.paths, &path, plain, &wanted).json());
                answer["missed"] = json!(found.missed);
                answer
            },
            move |mixtapes, answer| mixtapes.end_export(asked, &answer),
            move |mixtapes, error| mixtapes.end_export(asked, &json!({ "error": error })));
    }

    fn end_export(mut self: Pin<&mut Self>, asked: u64, answer: &Value) {
        if asked != self.rust().writing { return; }
        self.as_mut().cancel_export();
        self.exported(QString::from(&answer.to_string()));
    }

    pub fn cancel_export(mut self: Pin<&mut Self>) {
        let next = self.rust().writing.wrapping_add(1);
        self.as_mut().rust_mut().writing = next;
        self.as_mut().rust_mut().wanted = None;
        self.set_exporting(false);
    }

    fn set_exporting(mut self: Pin<&mut Self>, exporting: bool) {
        if self.rust().exporting != exporting {
            self.as_mut().rust_mut().exporting = exporting;
            self.exporting_changed();
        }
    }
}
