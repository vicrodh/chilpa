//! The cover maker as QML reads it. A cover is a recipe, kept as JSON: the
//! dialog holds one and asks for its scene, for another shuffled out of it,
//! and to keep it. Whose cover it is and where it is kept are the facade's
//! (`chilpa_api::Chilpa::cover_subject`, `keep_made_cover`).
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
        // What the open dialog works on: `{ title, covers, recipe, palettes,
        // made }`, or empty while it is read.
        #[qproperty(QString, document)]
        // The picture of the record's artist, once one is found.
        #[qproperty(QString, portrait)]
        // Why what a cover is made of could not be read, or empty.
        #[qproperty(QString, problem)]
        // Moves when a cover is kept or let go.
        #[qproperty(i32, rev)]
        type CoverMaker = super::CoverMakerRust;

        /// Asks the window for its one dialog, from wherever it is needed.
        #[qinvokable]
        fn request(self: Pin<&mut CoverMaker>, kind: &QString, id: i64);
        #[qsignal]
        fn requested(self: Pin<&mut CoverMaker>, kind: QString, id: i64);
        /// Reads what a cover of that "playlist", "album" or "collection" can
        /// be made of.
        #[qinvokable]
        fn begin(self: Pin<&mut CoverMaker>, kind: &QString, id: i64);
        /// The dialog closed: nothing of it stays.
        #[qinvokable]
        fn finish(self: Pin<&mut CoverMaker>);
        /// Where each piece of a recipe goes.
        #[qinvokable]
        fn scene(self: &CoverMaker, recipe: &QString) -> QString;
        /// The recipe in each layout its covers are enough for:
        /// `[{ layout, scene }]`.
        #[qinvokable]
        fn looks(self: &CoverMaker, recipe: &QString) -> QString;
        #[qinvokable]
        fn shuffled(self: &CoverMaker, recipe: &QString, palettes: &QString) -> QString;
        /// The recipe with those covers, in a layout they are enough for.
        #[qinvokable]
        fn with_covers(self: &CoverMaker, recipe: &QString, covers: &QString) -> QString;
        /// The recipe of a cover that is only its title, over each design:
        /// `[{ design, scene }]`.
        #[qinvokable]
        fn designs(self: &CoverMaker, recipe: &QString) -> QString;
        /// Asks for an image of the listener's own; `picture_added` brings
        /// it, with the palettes it lends.
        #[qinvokable]
        fn add_picture(self: Pin<&mut CoverMaker>);
        #[qsignal]
        fn picture_added(self: Pin<&mut CoverMaker>, path: QString, palettes: QString);
        /// The recipe with that picture ahead of the others.
        #[qinvokable]
        fn with_picture(self: &CoverMaker, recipe: &QString, path: &QString) -> QString;
        /// Where a cover is drawn before it is kept: another file each time,
        /// and the name `kept` and `saved` answer by.
        #[qinvokable]
        fn draft(self: &CoverMaker) -> QString;
        /// Takes away what a drawing that failed left at `drawn`.
        #[qinvokable]
        fn discard(self: &CoverMaker, drawn: &QString);
        /// Keeps the cover drawn at `drawn`; `kept` says how that one went.
        #[qinvokable]
        fn keep(self: Pin<&mut CoverMaker>, kind: &QString, id: i64, recipe: &QString, drawn: &QString);
        /// Asks where, and saves the cover drawn there; `saved` when it ends.
        #[qinvokable]
        fn save_as(self: Pin<&mut CoverMaker>, drawn: &QString, title: &QString);
        #[qsignal]
        fn kept(self: Pin<&mut CoverMaker>, drawn: QString, done: bool);
        #[qsignal]
        fn saved(self: Pin<&mut CoverMaker>, drawn: QString);

        /// Whether it shows a cover made here, which opens again as it was.
        #[qinvokable]
        fn editable(self: &CoverMaker, kind: &QString, id: i64, rev: i32) -> bool;
        /// Whether the playlist shows a picture the listener chose.
        #[qinvokable]
        fn playlist_chosen(self: &CoverMaker, id: i64, rev: i32) -> bool;
        /// Asks for an image and gives it to the playlist.
        #[qinvokable]
        fn choose_playlist(self: Pin<&mut CoverMaker>, id: i64);
        #[qinvokable]
        fn forget_playlist(self: Pin<&mut CoverMaker>, id: i64);
        /// Asks where, and copies the picture the playlist shows there.
        #[qinvokable]
        fn save_playlist(self: Pin<&mut CoverMaker>, id: i64, title: &QString);
    }

    impl cxx_qt::Threading for CoverMaker {}
}

use chilpa_api::cover_maker::{self, Design, Layout, Palette, Recipe};
use chilpa_api::CoverOf;
use chilpa_qt_kit::{album_pages::{Generation, Ticket}, app, dialogs};
use cxx_qt::{CxxQtType as _, Threading as _};
use cxx_qt_lib::QString;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Default)]
pub struct CoverMakerRust {
    document: QString,
    portrait: QString,
    problem: QString,
    rev: i32,
    asked: Generation,
    looking: Option<chilpa_api::PortraitRequest>,
    /// The dialog open now.
    open: Option<Ticket>,
    /// The pictures brought to the dialog, those of one that closed, and how
    /// many covers are being kept, which may use them.
    added: Vec<String>,
    leaving: Vec<String>,
    keeping: usize,
}

/// What the picker offers: what the window can draw.
const KINDS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

fn images() -> Vec<(String, Vec<String>)> { vec![(app::t("Images"), KINDS.iter().map(|kind| kind.to_string()).collect())] }

fn of(kind: &QString, id: i64) -> CoverOf {
    match kind.to_string().as_str() {
        "album" => CoverOf::Album(id),
        "collection" => CoverOf::Collection(id),
        _ => CoverOf::Playlist(id),
    }
}

/// A recipe out of the dialog; one that cannot be read is an empty cover.
fn read(recipe: &QString) -> Recipe {
    Recipe::read(&recipe.to_string()).unwrap_or_else(|| Recipe::new(Layout::Type, Vec::new(), "", cover_maker::fallback().remove(0)))
}

fn json(value: &impl serde::Serialize) -> QString { QString::from(&serde_json::to_string(value).unwrap_or_default()) }

/// Reads the covers for their colors and gives the dialog what it works on,
/// unless it closed or is about another by then.
fn offer(thread: &cxx_qt::CxxQtThread<qobject::CoverMaker>, ticket: Ticket, subject: chilpa_api::CoverSubject) {
    if !ticket.current() { return; }
    let palettes = chilpa_api::cover_palettes(&subject.covers);
    let made = subject.recipe.is_some();
    let recipe = subject.recipe.unwrap_or_else(|| cover_maker::first(&subject.title, &subject.covers, &palettes));
    let palettes = cover_maker::offered(palettes, &recipe.palette);
    let document = serde_json::json!({ "title": subject.title, "covers": subject.covers, "recipe": recipe, "palettes": palettes, "made": made });
    let _ = thread.queue(move |maker| {
        if ticket.current() { maker.set_document(QString::from(&document.to_string())); }
    });
}

impl qobject::CoverMaker {
    pub fn request(self: Pin<&mut Self>, kind: &QString, id: i64) {
        if of(kind, id).is_on() { self.requested(kind.clone(), id); }
    }

    pub fn begin(mut self: Pin<&mut Self>, kind: &QString, id: i64) {
        self.as_mut().finish();
        let ticket = self.rust().asked.next();
        self.as_mut().rust_mut().open = Some(ticket.clone());
        let whose = of(kind, id);
        if let CoverOf::Collection(id) = whose {
            // A thread and a reader of its own: thousands of items take
            // seconds, and the pages' queries do not wait for them.
            let (thread, worker) = (self.qt_thread(), app::with(|api| api.query_worker()));
            let closed = app::t("the library is not open");
            let read = move |reader: Result<&chilpa_api::Reader, &str>| {
                if !ticket.current() { return; }
                match reader.map_err(|_| closed).and_then(|reader| reader.collection_cover_subject(id)) {
                    Ok(subject) => offer(&thread, ticket, subject),
                    Err(problem) => { let _ = thread.queue(move |maker| if ticket.current() { maker.set_problem(QString::from(&problem)); }); }
                }
            };
            match worker {
                Some(worker) => { worker.submit_checked(read); }
                None => { std::thread::spawn(move || read(Err(""))); }
            }
            return;
        }
        let subject = app::with(|api| api.cover_subject(whose));
        if !subject.artist.is_empty() {
            let (thread, ticket) = (self.qt_thread(), ticket.clone());
            let looking = chilpa_api::request_artist_portrait(&subject.artist, "", chilpa_api::PortraitReach::Asked, move |image| {
                let _ = thread.queue(move |maker| {
                    if ticket.current() && !image.path.is_empty() { maker.set_portrait(QString::from(&image.path)); }
                });
            });
            self.as_mut().rust_mut().looking = looking;
        }
        let thread = self.qt_thread();
        // The covers are read for their colors here, never on the window's thread.
        std::thread::spawn(move || offer(&thread, ticket, subject));
    }

    pub fn finish(mut self: Pin<&mut Self>) {
        self.rust().asked.next();
        self.as_mut().rust_mut().open = None;
        self.as_mut().rust_mut().looking = None;
        let added = std::mem::take(&mut self.as_mut().rust_mut().added);
        self.as_mut().rust_mut().leaving.extend(added);
        self.as_mut().let_go();
        self.as_mut().set_portrait(QString::default());
        self.as_mut().set_problem(QString::default());
        self.set_document(QString::default());
    }

    /// The pictures no cover came to use go, once none is being kept.
    fn let_go(mut self: Pin<&mut Self>) {
        if self.rust().keeping > 0 { return; }
        for path in std::mem::take(&mut self.as_mut().rust_mut().leaving) { app::with(|api| api.let_go_cover_picture(&path)); }
    }

    pub fn designs(&self, recipe: &QString) -> QString {
        let recipe = Recipe { layout: Layout::Type, ..read(recipe) };
        let designs: Vec<_> = Design::ALL.into_iter()
            .map(|design| serde_json::json!({ "design": design, "scene": cover_maker::scene(&Recipe { design, ..recipe.clone() }) })).collect();
        json(&designs)
    }

    pub fn add_picture(mut self: Pin<&mut Self>) {
        self.as_mut().set_problem(QString::default());
        // Of the dialog open now: an answer that comes after it is nobody's.
        let Some(ticket) = self.rust().open.clone() else { return };
        dialogs::ask(self.qt_thread(), app::t("Add an image"), dialogs::Ask::File { filters: images() }, move |mut maker, path| {
            if !ticket.current() { return; }
            let kept = match app::with(|api| api.keep_cover_picture(&path)) {
                Ok(kept) => kept,
                Err(why) => return maker.set_problem(QString::from(&why)),
            };
            maker.as_mut().rust_mut().added.push(kept.clone());
            let thread = maker.qt_thread();
            std::thread::spawn(move || {
                let palettes = chilpa_api::cover_palettes(std::slice::from_ref(&kept));
                let _ = thread.queue(move |maker| if ticket.current() { maker.picture_added(QString::from(&kept), json(&palettes)); });
            });
        });
    }

    pub fn with_picture(&self, recipe: &QString, path: &QString) -> QString { json(&cover_maker::with_picture(read(recipe), &path.to_string())) }

    pub fn scene(&self, recipe: &QString) -> QString { json(&cover_maker::scene(&read(recipe))) }

    pub fn looks(&self, recipe: &QString) -> QString {
        let recipe = read(recipe);
        let looks: Vec<_> = Layout::fitting(recipe.covers.len()).into_iter().map(|layout| {
            serde_json::json!({ "layout": layout, "scene": cover_maker::scene(&Recipe { layout, ..recipe.clone() }) })
        }).collect();
        json(&looks)
    }

    pub fn shuffled(&self, recipe: &QString, palettes: &QString) -> QString {
        let palettes: Vec<Palette> = serde_json::from_str(&palettes.to_string()).unwrap_or_default();
        let random = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos() as u64);
        json(&cover_maker::shuffled(&read(recipe), &palettes, random))
    }

    pub fn with_covers(&self, recipe: &QString, covers: &QString) -> QString {
        json(&cover_maker::with_covers(read(recipe), serde_json::from_str(&covers.to_string()).unwrap_or_default()))
    }

    pub fn draft(&self) -> QString {
        static DRAWN: AtomicU64 = AtomicU64::new(0);
        let name = format!("chilpa-cover-{}-{}.png", std::process::id(), DRAWN.fetch_add(1, Ordering::Relaxed));
        QString::from(&std::env::temp_dir().join(name).display().to_string())
    }

    pub fn discard(&self, drawn: &QString) {
        let _ = std::fs::remove_file(drawn.to_string());
    }

    pub fn keep(mut self: Pin<&mut Self>, kind: &QString, id: i64, recipe: &QString, drawn: &QString) {
        let (whose, mut recipe, draft) = (of(kind, id), read(recipe), drawn.clone());
        let used = recipe.covers.clone();
        recipe.added.retain(|picture| used.contains(picture));
        self.as_mut().rust_mut().keeping += 1;
        self.finished(drawn, move |mut maker, done| {
            let kept = done.is_some_and(|done| {
                let kept = app::with(|api| api.keep_made_cover(whose, &recipe, &done));
                let _ = std::fs::remove_file(done);
                kept
            });
            maker.as_mut().rust_mut().keeping -= 1;
            maker.as_mut().let_go();
            maker.as_mut().moved();
            maker.kept(draft, kept);
        });
    }

    pub fn save_as(self: Pin<&mut Self>, drawn: &QString, title: &QString) {
        let suggested = format!("{}.jpg", dialogs::file_name(title.to_string().trim()));
        let draft = drawn.clone();
        self.finished(drawn, move |maker, done| {
            let Some(done) = done else { return maker.saved(draft) };
            let ask = dialogs::Ask::Save { suggested, filters: Vec::new() };
            dialogs::ask_answered(maker.qt_thread(), app::t("Save the cover"), ask, move |maker, to| {
                if let Some(to) = to { app::with(|api| api.save_art(&done, &to)); }
                let _ = std::fs::remove_file(&done);
                maker.saved(draft);
            });
        });
    }

    /// Makes the file to keep out of the drawing, off the window's thread,
    /// and goes on with it there.
    fn finished(self: Pin<&mut Self>, drawn: &QString, then: impl FnOnce(Pin<&mut Self>, Option<PathBuf>) + Send + 'static) {
        let (thread, drawn) = (self.qt_thread(), drawn.to_string());
        std::thread::spawn(move || {
            let done = chilpa_api::finish_cover(Path::new(&drawn));
            let _ = std::fs::remove_file(&drawn);
            let _ = thread.queue(move |maker| then(maker, done));
        });
    }

    pub fn editable(&self, kind: &QString, id: i64, _rev: i32) -> bool {
        app::with(|api| api.cover_editable(of(kind, id)))
    }

    pub fn playlist_chosen(&self, id: i64, _rev: i32) -> bool {
        app::with(|api| api.playlist_art_chosen(id))
    }

    pub fn choose_playlist(self: Pin<&mut Self>, id: i64) {
        dialogs::ask(self.qt_thread(), app::t("Choose a cover"), dialogs::Ask::File { filters: images() }, move |maker, path| {
            app::with(|api| api.choose_playlist_art(id, Some(&path)));
            maker.moved();
        });
    }

    pub fn forget_playlist(self: Pin<&mut Self>, id: i64) {
        app::with(|api| api.choose_playlist_art(id, None));
        self.moved();
    }

    pub fn save_playlist(self: Pin<&mut Self>, id: i64, title: &QString) {
        let Some(from) = app::with(|api| api.playlist_display_covers(id)).into_iter().next().map(PathBuf::from) else { return };
        let kind = from.extension().and_then(|kind| kind.to_str()).unwrap_or("jpg").to_string();
        let suggested = format!("{}.{kind}", dialogs::file_name(title.to_string().trim()));
        dialogs::ask(self.qt_thread(), app::t("Save the cover"), dialogs::Ask::Save { suggested, filters: Vec::new() }, move |_, to| {
            app::with(|api| api.save_art(&from, &to));
        });
    }

    fn moved(self: Pin<&mut Self>) {
        let rev = self.rev().wrapping_add(1);
        self.set_rev(rev);
    }
}
