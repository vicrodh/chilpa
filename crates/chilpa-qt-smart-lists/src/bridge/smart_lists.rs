//! Smart playlists as QML reads them. Rules run only when a page asks
//! (`open`, `refresh`), when the editor previews, or when a list that is not
//! on screen is played; all of it on the queries thread. `rev` moves when a
//! list is kept, changed or deleted.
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
        #[qproperty(i32, evaluated, READ, NOTIFY)]
        #[qproperty(QString, weekly, READ, NOTIFY)]
        type SmartLists = super::SmartListsRust;

        /// A page arrived: its rules run once. Answers the visit, which
        /// `leave` gives back.
        #[qinvokable]
        fn open(self: Pin<&mut SmartLists>, id: i64) -> i32;
        /// The page of that visit is gone, and its tracks with it.
        #[qinvokable]
        fn leave(self: Pin<&mut SmartLists>, visit: i32);
        /// Runs the rules of the page on screen again.
        #[qinvokable]
        fn refresh(self: Pin<&mut SmartLists>);

        /// Asks for the Home's lists of the week, which `weekly` answers; it is
        /// empty until the first answer.
        #[qinvokable]
        fn look_weekly(self: &SmartLists);

        /// Every list by name and rules, as JSON; none is run.
        #[qinvokable]
        fn catalog(self: &SmartLists, rev: i32) -> QString;
        /// One list as it is kept, with its rules.
        #[qinvokable]
        fn stored(self: &SmartLists, id: i64) -> QString;
        /// What a rule can be made of.
        #[qinvokable]
        fn editor(self: &SmartLists) -> QString;

        /// Asks what rules being edited choose; `previewed` answers the
        /// last one asked.
        #[qinvokable]
        fn preview(self: Pin<&mut SmartLists>, rules: &QString);
        /// Drops the preview under way.
        #[qinvokable]
        fn drop_preview(self: Pin<&mut SmartLists>);
        #[qsignal]
        fn previewed(self: Pin<&mut SmartLists>, result: QString);

        /// Asks for the library's names that go with what is typed.
        #[qinvokable]
        fn find_names(self: &SmartLists, field: &QString, typed: &QString);
        #[qsignal]
        fn names_found(self: Pin<&mut SmartLists>, field: QString, typed: QString, names: QString);

        /// Keeps rules under a name, as a new list when `id` is zero, and
        /// answers `{id, error}`.
        #[qinvokable]
        fn save(self: Pin<&mut SmartLists>, id: i64, name: &QString, description: &QString, rules: &QString) -> QString;
        #[qinvokable]
        fn remove(self: Pin<&mut SmartLists>, id: i64);
        #[qinvokable]
        fn set_visible(self: Pin<&mut SmartLists>, id: i64, visible: bool);
        #[qinvokable]
        fn move_by(self: Pin<&mut SmartLists>, id: i64, step: i32);

        /// "play", "shuffle", "queue", "next" or "later".
        #[qinvokable]
        fn use_list(self: &SmartLists, id: i64, action: &QString);
        /// Keeps what a list chooses now as a playlist of its own; `frozen`
        /// answers `{id, error}`.
        #[qinvokable]
        fn freeze(self: &SmartLists, id: i64, name: &QString);
        #[qsignal]
        fn frozen(self: Pin<&mut SmartLists>, result: QString);
        /// Asks where and writes what a list chooses now to a file.
        #[qinvokable]
        fn export_list(self: Pin<&mut SmartLists>, id: i64, plain: bool);
        #[qsignal]
        fn exported(self: Pin<&mut SmartLists>, result: QString);

        /// A menu anywhere asks for the editor: a list to edit, or a new
        /// one (zero), with rules to start from or none.
        #[qsignal]
        fn edit_asked(self: Pin<&mut SmartLists>, id: i64, rules: QString);
        #[qsignal]
        fn freeze_asked(self: Pin<&mut SmartLists>, id: i64, name: QString);
        #[qsignal]
        fn delete_asked(self: Pin<&mut SmartLists>, id: i64, name: QString);
        /// Something asked could not be done, and why.
        #[qsignal]
        fn refused(self: Pin<&mut SmartLists>, reason: QString);
        /// A list is gone; a page showing it goes too.
        #[qsignal]
        fn removed(self: Pin<&mut SmartLists>, id: i64);

        /// Opens the editor with a Refine query as rules, or refuses it.
        #[qinvokable]
        fn from_query(self: &SmartLists, query: &QString);
    }

    impl cxx_qt::Threading for SmartLists {}
}

use chilpa_api::TrackRow;
use chilpa_qt_kit::{app, page_query};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::pin::Pin;

#[derive(Default)]
pub struct SmartListsRust {
    rev: i32,
    /// The list on screen, zero when none is.
    shown: i64,
    loading: bool,
    /// The page's document; empty until its rules ran.
    page: QString,
    /// Moves when the tracks on screen are others.
    evaluated: i32,
    weekly: QString,
    visit: i32,
    // The last run and the last preview asked for: an older one that
    // arrives late is dropped.
    running: u64,
    previewing: u64,
}

fn error_of(answer: &str) -> String {
    serde_json::from_str::<serde_json::Value>(answer).ok().and_then(|answer| answer["error"].as_str().map(str::to_owned)).unwrap_or_default()
}

/// Why a page has no tracks to give: its rules are wrong or choose nothing.
fn why_none(page: &str) -> String {
    let page: serde_json::Value = serde_json::from_str(page).unwrap_or_default();
    ["error", "empty"].into_iter().filter_map(|key| page[key].as_str()).find(|said| !said.is_empty()).unwrap_or_default().to_owned()
}

/// The page's document with the addresses of its first four covers.
fn with_covers(page: &str, rows: &[TrackRow]) -> String {
    let Ok(mut page) = serde_json::from_str::<serde_json::Value>(page) else { return page.to_owned() };
    let mut covers: Vec<&str> = Vec::new();
    for art in rows.iter().map(|row| row.artwork_path.as_str()).filter(|art| !art.is_empty()) {
        if !covers.contains(&art) { covers.push(art); }
        if covers.len() == 4 { break; }
    }
    page["covers"] = covers.into_iter().map(chilpa_qt_kit::format::art_address).collect::<Vec<_>>().into();
    page.to_string()
}

impl qobject::SmartLists {
    pub fn open(mut self: Pin<&mut Self>, id: i64) -> i32 {
        let visit = self.rust().visit.wrapping_add(1);
        self.as_mut().rust_mut().visit = visit;
        self.as_mut().put_away();
        self.as_mut().rust_mut().shown = id;
        self.as_mut().shown_changed();
        self.run();
        visit
    }

    pub fn leave(mut self: Pin<&mut Self>, visit: i32) {
        // A page that came after has the list on screen already.
        if visit != self.rust().visit { return; }
        self.as_mut().put_away();
        self.as_mut().rust_mut().shown = 0;
        self.shown_changed();
    }

    pub fn refresh(self: Pin<&mut Self>) { self.run(); }

    /// Frees what is on screen and forgets the run under way.
    fn put_away(mut self: Pin<&mut Self>) {
        crate::show(0, Vec::new());
        let next = self.rust().running.wrapping_add(1);
        self.as_mut().rust_mut().running = next;
        self.as_mut().rust_mut().page = QString::default();
        self.as_mut().page_changed();
        self.set_loading(false);
    }

    fn set_loading(mut self: Pin<&mut Self>, loading: bool) {
        if self.rust().loading != loading {
            self.as_mut().rust_mut().loading = loading;
            self.loading_changed();
        }
    }

    fn run(mut self: Pin<&mut Self>) {
        let id = self.rust().shown;
        if id == 0 { return; }
        let asked = self.rust().running.wrapping_add(1);
        self.as_mut().rust_mut().running = asked;
        self.as_mut().set_loading(true);
        page_query::query(
            self.qt_thread(),
            move |reader| reader.smart_list_page(id),
            move |lists, (page, rows)| lists.arrive(asked, id, page, rows),
            move |lists, error| if lists.rust().running == asked {
                let page = serde_json::json!({ "id": id, "error": error }).to_string();
                lists.arrive(asked, id, page, Vec::new());
            },
        );
    }

    fn arrive(mut self: Pin<&mut Self>, asked: u64, id: i64, page: String, rows: Vec<TrackRow>) {
        if asked != self.rust().running { return; }
        let page = with_covers(&page, &rows);
        crate::show(id, rows);
        self.as_mut().rust_mut().page = QString::from(&page);
        let next = self.rust().evaluated.wrapping_add(1);
        self.as_mut().rust_mut().evaluated = next;
        self.as_mut().page_changed();
        self.as_mut().evaluated_changed();
        self.set_loading(false);
    }

    pub fn look_weekly(&self) {
        let answer = |mut lists: Pin<&mut Self>, found: String| {
            let found = QString::from(&found);
            if lists.rust().weekly == found { return; }
            lists.as_mut().rust_mut().weekly = found;
            lists.weekly_changed();
        };
        page_query::query(self.qt_thread(), |reader| reader.weekly_lists(), answer, move |lists, _| if lists.rust().weekly.is_empty() { answer(lists, "[]".into()) });
    }

    pub fn catalog(&self, _rev: i32) -> QString { QString::from(&app::with(|api| api.smart_lists_json())) }
    pub fn stored(&self, id: i64) -> QString { QString::from(&app::with(|api| api.smart_list_json(id))) }
    pub fn editor(&self) -> QString { QString::from(&chilpa_api::smart_list_editor_json()) }

    pub fn preview(mut self: Pin<&mut Self>, rules: &QString) {
        self.as_mut().drop_preview();
        let asked = self.rust().previewing;
        let rules = rules.to_string();
        let answer = move |lists: Pin<&mut Self>, result: String| if lists.rust().previewing == asked { lists.previewed(QString::from(&result)); };
        page_query::query(
            self.qt_thread(),
            move |reader| reader.smart_list_preview(&rules),
            answer,
            move |lists, error| answer(lists, serde_json::json!({ "matched": 0, "error": error, "empty": "" }).to_string()),
        );
    }

    pub fn drop_preview(mut self: Pin<&mut Self>) {
        let next = self.rust().previewing.wrapping_add(1);
        self.as_mut().rust_mut().previewing = next;
    }

    pub fn find_names(&self, field: &QString, typed: &QString) {
        let (field, typed) = (field.to_string(), typed.to_string());
        let asked = (field.clone(), typed.clone());
        page_query::query(
            self.qt_thread(),
            move |reader| reader.smart_list_names(&field, &typed),
            move |lists, names| lists.names_found(QString::from(&asked.0), QString::from(&asked.1), QString::from(&names)),
            |_, _| {},
        );
    }

    /// Says a write that did not go in, and moves `rev` for one that did.
    fn settle(mut self: Pin<&mut Self>, answer: &str) -> bool {
        let error = error_of(answer);
        if !error.is_empty() {
            self.refused(QString::from(&error));
            return false;
        }
        let next = self.rust().rev.wrapping_add(1);
        self.as_mut().rust_mut().rev = next;
        self.rev_changed();
        true
    }

    pub fn save(mut self: Pin<&mut Self>, id: i64, name: &QString, description: &QString, rules: &QString) -> QString {
        let answer = app::with(|api| api.save_smart_list(id, &name.to_string(), &description.to_string(), &rules.to_string()));
        // The editor says its own errors: it is still open.
        if error_of(&answer).is_empty() && self.as_mut().settle(&answer) && id != 0 && id == self.rust().shown {
            self.run();
        }
        QString::from(&answer)
    }

    pub fn remove(mut self: Pin<&mut Self>, id: i64) {
        let answer = app::with(|api| api.delete_smart_list(id));
        if self.as_mut().settle(&answer) { self.removed(id); }
    }

    pub fn set_visible(self: Pin<&mut Self>, id: i64, visible: bool) {
        let answer = app::with(|api| api.show_smart_list(id, visible));
        self.settle(&answer);
    }

    pub fn move_by(self: Pin<&mut Self>, id: i64, step: i32) {
        let answer = app::with(|api| api.move_smart_list(id, i64::from(step)));
        self.settle(&answer);
    }

    /// Hands the tracks a list chooses to `then`: those on screen when it is
    /// the one there, or its rules run now.
    fn with_rows(&self, id: i64, then: impl FnOnce(Pin<&mut Self>, Vec<TrackRow>) + Send + 'static) {
        let thread = self.qt_thread();
        if id == self.rust().shown && !self.rust().loading {
            let (rows, why) = (crate::rows(id).to_vec(), why_none(&self.rust().page.to_string()));
            let _ = thread.queue(move |lists| if why.is_empty() { then(lists, rows) } else { lists.refused(QString::from(&why)) });
            return;
        }
        page_query::query(
            thread,
            move |reader| {
                let (page, rows) = reader.smart_list_page(id);
                (rows, why_none(&page))
            },
            move |lists, (rows, why)| if why.is_empty() { then(lists, rows) } else { lists.refused(QString::from(&why)) },
            |lists, error| lists.refused(QString::from(&error)),
        );
    }

    pub fn use_list(&self, id: i64, action: &QString) {
        let action = action.to_string();
        self.with_rows(id, move |_, rows| {
            let paths: Vec<String> = rows.into_iter().map(|row| row.path).collect();
            app::with(|api| api.use_smart_list(id, &action, &paths));
        });
    }

    pub fn freeze(&self, id: i64, name: &QString) {
        let name = name.to_string();
        self.with_rows(id, move |lists, rows| {
            let ids: Vec<i64> = rows.iter().map(|row| row.id).collect();
            let answer = app::with(|api| api.freeze_smart_list(&name, "", &ids));
            lists.frozen(QString::from(&answer));
        });
    }

    pub fn export_list(self: Pin<&mut Self>, id: i64, plain: bool) {
        self.with_rows(id, move |lists, rows| {
            let (name, filters) = app::with(|api| (api.smart_export_name(id, plain), api.export_filters(1, plain)));
            let ask = chilpa_qt_kit::dialogs::Ask::Save { suggested: chilpa_qt_kit::dialogs::file_name(&name), filters };
            chilpa_qt_kit::dialogs::ask(lists.qt_thread(), app::t("Export playlist"), ask, move |lists, path| {
                let result = app::with(|api| api.export_smart_list(id, rows, &path, plain)).json();
                lists.exported(QString::from(&result));
            });
        });
    }

    pub fn from_query(&self, query: &QString) {
        let query = query.to_string();
        page_query::query(
            self.qt_thread(),
            move |reader| reader.smart_list_from_query(&query),
            |lists, answer| {
                let error = error_of(&answer);
                if !error.is_empty() { return lists.refused(QString::from(&error)); }
                let rules = serde_json::from_str::<serde_json::Value>(&answer).map(|answer| answer["definition"].to_string()).unwrap_or_default();
                lists.edit_asked(0, QString::from(&rules));
            },
            |lists, error| lists.refused(QString::from(&error)),
        );
    }
}
