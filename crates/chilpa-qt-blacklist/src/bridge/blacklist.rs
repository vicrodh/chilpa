//! The blacklist as QML reads it: the manager's document, read on the
//! queries thread, and the writes the manager, the menus and the banners ask
//! for. Every write moves `rev`, which the views pass back when they read,
//! and says what settled through `changed`. The tab and the search live
//! here, in the one object the window keeps, so they outlast the page.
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
        #[qproperty(i32, rev)]
        #[qproperty(bool, loading)]
        #[qproperty(QString, document)]
        #[qproperty(i32, tab, READ, NOTIFY)]
        #[qproperty(QString, query, READ, NOTIFY)]
        type Blacklist = super::BlacklistRust;

        /// Reads the manager's document for the tab and the search away
        /// from the window; it arrives in `document`.
        #[qinvokable]
        fn reload(self: Pin<&mut Blacklist>);

        /// Shows a tab: 0 artists, 1 albums, 2 genres.
        #[qinvokable]
        fn set_tab(self: Pin<&mut Blacklist>, tab: i32);

        /// Filters the rows as the words are typed.
        #[qinvokable]
        fn search(self: Pin<&mut Blacklist>, query: &QString);

        /// Turns the hiding on or off; the lists stay as they are.
        #[qinvokable]
        fn set_enabled(self: Pin<&mut Blacklist>, on: bool);

        /// Empties the list of the tab shown.
        #[qinvokable]
        fn clear_all(self: Pin<&mut Blacklist>);

        /// Takes one entry off; `kind` is "artist", "album" or "genre".
        #[qinvokable]
        fn remove(self: Pin<&mut Blacklist>, kind: &QString, key: &QString);

        /// Whether the artist of that name is hidden.
        #[qinvokable]
        fn artist_blocked(self: &Blacklist, name: &QString, rev: i32) -> bool;

        /// Hides the artist, or shows it again; `origin` is the page it was
        /// hidden from.
        #[qinvokable]
        fn toggle_artist(self: Pin<&mut Blacklist>, name: &QString, origin: &QString);

        /// An album menu's entries: none, or a separator and the one that
        /// blocks or unblocks it.
        #[qinvokable]
        fn album_menu(self: &Blacklist, album_id: i64, rev: i32) -> QString;

        /// Does what a "blacklist:" album entry asks.
        #[qinvokable]
        fn call(self: Pin<&mut Blacklist>, act: &QString, album_id: i64);

        /// A genre by its route key: `{blocked, name, identity, subgenres, more}`.
        #[qinvokable]
        fn genre(self: &Blacklist, genre: &QString, rev: i32) -> QString;

        /// Hides the genre and its subgenres, or shows them again.
        #[qinvokable]
        fn toggle_genre(self: Pin<&mut Blacklist>, genre: &QString);

        /// What Settings counts: `{enabled, artists, albums, genres}`.
        #[qinvokable]
        fn summary(self: &Blacklist, rev: i32) -> QString;

        /// Where an entry opens: `{route, id | key | name}`, or `{}`.
        #[qinvokable]
        fn target(self: &Blacklist, kind: &QString, key: &QString) -> QString;

        /// An entry settled: `what` is "kind:key", `hidden` whether it is
        /// hidden now. A view that drew the change before it was made puts
        /// it back when the answer says otherwise.
        #[qsignal]
        fn changed(self: Pin<&mut Blacklist>, what: QString, hidden: bool);

        /// A read of the document arrived, whether or not its text changed.
        #[qsignal]
        fn arrived(self: Pin<&mut Blacklist>);
    }

    impl cxx_qt::Threading for Blacklist {}
}

use chilpa_qt_kit::{app, page_query};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::pin::Pin;

/// What each tab lists, as the facade names it.
const KINDS: [&str; 3] = ["artist", "album", "genre"];

pub struct BlacklistRust {
    rev: i32,
    loading: bool,
    document: QString,
    tab: i32,
    query: QString,
    // The last read asked for: an older one that arrives late is dropped.
    generation: u64,
}

impl Default for BlacklistRust {
    fn default() -> Self {
        Self {
            rev: 0,
            loading: true,
            document: QString::default(),
            tab: 0,
            query: QString::default(),
            generation: 0,
        }
    }
}

fn text(value: &QString) -> String {
    value.to_string()
}

impl qobject::Blacklist {
    /// The views read again, the manager too, and Settings counts again.
    fn moved(mut self: Pin<&mut Self>) {
        let next = self.rev().wrapping_add(1);
        self.as_mut().set_rev(next);
        chilpa_qt_kit::bridge::prefs::changed();
        self.reload();
    }

    /// Says what settled, then reads again.
    fn settle(mut self: Pin<&mut Self>, what: &str, hidden: bool) {
        self.as_mut().changed(QString::from(what), hidden);
        self.moved();
    }

    fn arrive(mut self: Pin<&mut Self>, generation: u64, doc: Option<String>) {
        if generation != self.rust().generation {
            return;
        }
        if let Some(doc) = doc {
            self.as_mut().set_document(QString::from(&doc));
            // Every arrival settles the rows taken off, even one that reads
            // back the same rows: a change the list refused leaves them as
            // they were, and the setter says nothing for an equal text.
            self.as_mut().arrived();
        }
        self.as_mut().set_loading(false);
    }

    pub fn reload(mut self: Pin<&mut Self>) {
        let generation = self.rust().generation.wrapping_add(1);
        self.as_mut().rust_mut().generation = generation;
        let tab = u8::try_from(*self.tab()).unwrap_or(0);
        let query = self.query().to_string();
        page_query::query(
            self.qt_thread(),
            move |reader| reader.blacklist_json(tab, &query),
            move |list, doc| list.arrive(generation, Some(doc)),
            move |list, _| list.arrive(generation, None),
        );
    }

    pub fn set_tab(mut self: Pin<&mut Self>, tab: i32) {
        let tab = tab.clamp(0, 2);
        if *self.tab() != tab {
            self.as_mut().rust_mut().tab = tab;
            self.as_mut().tab_changed();
        }
        self.reload();
    }

    pub fn search(mut self: Pin<&mut Self>, query: &QString) {
        if *self.query() == *query {
            return;
        }
        self.as_mut().rust_mut().query = query.clone();
        self.as_mut().query_changed();
        self.reload();
    }

    pub fn set_enabled(self: Pin<&mut Self>, on: bool) {
        app::with(|api| api.blacklist_set_enabled(on));
        self.moved();
    }

    pub fn clear_all(self: Pin<&mut Self>) {
        let kind = KINDS[usize::try_from(*self.tab()).unwrap_or(0).min(2)];
        app::with(|api| api.blacklist_clear(kind));
        self.moved();
    }

    pub fn remove(self: Pin<&mut Self>, kind: &QString, key: &QString) {
        let (kind, key) = (text(kind), text(key));
        let removed = app::with(|api| api.blacklist_remove(&kind, &key));
        self.settle(&format!("{kind}:{key}"), !removed);
    }

    pub fn artist_blocked(&self, name: &QString, _rev: i32) -> bool {
        let name = text(name);
        app::with(|api| api.blacklist_artist_blocked(&name))
    }

    pub fn toggle_artist(self: Pin<&mut Self>, name: &QString, origin: &QString) {
        let (name, origin) = (text(name), text(origin));
        let Some(hidden) = app::with(|api| api.blacklist_toggle_artist(&name, &origin)) else {
            return;
        };
        self.settle(&format!("artist:{name}"), hidden);
    }

    pub fn album_menu(&self, album_id: i64, _rev: i32) -> QString {
        QString::from(&app::with(|api| api.blacklist_album_menu_json(album_id)))
    }

    pub fn call(self: Pin<&mut Self>, act: &QString, album_id: i64) {
        let act = text(act);
        let Some(hidden) = app::with(|api| api.blacklist_album_call(&act, album_id)) else {
            return;
        };
        self.settle(&format!("album:{album_id}"), hidden);
    }

    pub fn genre(&self, genre: &QString, _rev: i32) -> QString {
        let genre = text(genre);
        QString::from(&app::with(|api| api.blacklist_genre_json(&genre)))
    }

    pub fn toggle_genre(self: Pin<&mut Self>, genre: &QString) {
        let genre = text(genre);
        let Some(hidden) = app::with(|api| api.blacklist_toggle_genre(&genre)) else {
            return;
        };
        self.settle(&format!("genre:{genre}"), hidden);
    }

    pub fn summary(&self, _rev: i32) -> QString {
        QString::from(&app::with(|api| api.blacklist_summary_json()))
    }

    pub fn target(&self, kind: &QString, key: &QString) -> QString {
        let (kind, key) = (text(kind), text(key));
        QString::from(&app::with(|api| api.blacklist_open_json(&kind, &key)))
    }
}
