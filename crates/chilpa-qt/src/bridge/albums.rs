//! Album grid rows, paged snapshots and shelf models (frontend ADR-0002).
//! Zero columns lays out nothing; library pages hold 128 records each.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
        include!("cxx-qt-lib/qvector.h");
        type QVector_i32 = cxx_qt_lib::QVector<i32>;
    }
    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        /// Home shelves, "all", filtered "library", "artist"/"appearsOn" by
        /// name, "sameArtist"/"related" by album id, or "folder". "artists"
        /// draws round cards; key "all" includes contributing performers.
        #[qproperty(QString, kind)]
        #[qproperty(QString, key)]
        /// For "all": "artist", "title", "year", "added", "played" or
        /// "last_played".
        #[qproperty(QString, order)]
        /// "letter", "artist" or nothing: how the records of "all" are grouped.
        #[qproperty(QString, group)]
        #[qproperty(i32, limit)]
        #[qproperty(i32, columns)]
        /// Zero lays out every row; a shelf asks for one.
        #[qproperty(i32, max_rows)]
        #[qproperty(i32, albums)]
        #[qproperty(bool, ready)]
        #[qproperty(QString, error)]
        #[qproperty(i32, rev)]
        /// Bound to the library's revisions: read again. Whether that is
        /// another list or this one changed, `browse::grid_context` says.
        #[qproperty(i32, content_rev)]
        /// Static Home keeps its rows until the next explicit snapshot revision.
        #[qproperty(bool, stable_items)]
        #[qproperty(i32, snapshot_rev)]
        /// For "artists" and "all": only what holds every word of it -- the
        /// name, or the record's title or artist.
        #[qproperty(QString, filter)]
        #[qproperty(QString, filter_context)]
        /// The card whose quick view is open, or -1: one per grid.
        #[qproperty(i32, expanded)]
        /// The first card of what was just added to the end, or -1: a list
        /// that grew keeps its cards and only takes the new ones in.
        #[qproperty(i32, fresh)]
        /// The library's records beside a source's: they wear the player's badge.
        #[qproperty(bool, mixed)]
        #[qproperty(QString, group_index)]
        /// What a shelf's controls offer, as the facade says: JSON.
        #[qproperty(QString, choices)]
        type AlbumGridModel = super::AlbumGridRust;
        #[qinvokable]
        fn retry(self: Pin<&mut AlbumGridModel>);
        #[qinvokable] fn queue_collection(self: &AlbumGridModel, action: &QString, shuffled: bool, limit: i32, label: &QString);
        #[qinvokable]
        fn title(self: &AlbumGridModel, index: i32, rev: i32) -> QString;
        #[qinvokable]
        fn explicit_content(self: &AlbumGridModel, index: i32, rev: i32) -> bool;
        #[qinvokable]
        fn ai_generated(self: &AlbumGridModel, index: i32, rev: i32) -> bool;
        #[qinvokable]
        fn subtitle(self: &AlbumGridModel, index: i32, rev: i32) -> QString;
        #[qinvokable]
        fn year(self: &AlbumGridModel, index: i32, rev: i32) -> QString;
        /// The original plugin contract requests artwork for a displayed row.
        #[qinvokable]
        #[cxx_name = "art"]
        fn legacy_art(self: &AlbumGridModel, index: i32, rev: i32) -> QUrl;
        #[qinvokable]
        fn art(self: &AlbumGridModel, index: i32, rev: i32, visible: bool) -> QUrl;
        #[qinvokable]
        fn album_id(self: &AlbumGridModel, index: i32, rev: i32) -> i64;
        #[qinvokable]
        fn index_of_album(self: &AlbumGridModel, id: i64) -> i32;
        /// An artist's card of "artists": its name and the sources that hold its records.
        #[qinvokable]
        fn artist(self: &AlbumGridModel, index: i32, rev: i32) -> QString;
        #[qinvokable]
        fn prepare_open(self: &AlbumGridModel, index: i32);

        /// Selects on a click: 1 (Ctrl) flips one record, 2 (Shift) takes
        /// the records from the last one clicked (ADR-0007).
        #[qinvokable]
        fn select(self: Pin<&mut AlbumGridModel>, index: i32, modifiers: i32);
    }
    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginResetModel"]
        unsafe fn begin_reset_model(self: Pin<&mut AlbumGridModel>);
        #[inherit]
        #[cxx_name = "endResetModel"]
        unsafe fn end_reset_model(self: Pin<&mut AlbumGridModel>);
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(self: Pin<&mut AlbumGridModel>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut AlbumGridModel>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(self: Pin<&mut AlbumGridModel>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut AlbumGridModel>);
        #[inherit]
        #[cxx_name = "beginMoveRows"]
        unsafe fn begin_move_rows(self: Pin<&mut AlbumGridModel>, parent: &QModelIndex, first: i32, last: i32, destination: &QModelIndex, child: i32) -> bool;
        #[inherit]
        #[cxx_name = "endMoveRows"]
        unsafe fn end_move_rows(self: Pin<&mut AlbumGridModel>);
        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(self: Pin<&mut AlbumGridModel>, top_left: &QModelIndex, bottom_right: &QModelIndex, roles: &QVector_i32);
        #[inherit]
        fn index(self: &AlbumGridModel, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;
    }
    unsafe extern "RustQt" {
        #[qinvokable]
        #[cxx_override]
        fn data(self: &AlbumGridModel, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &AlbumGridModel) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &AlbumGridModel, parent: &QModelIndex) -> i32;
    }
    impl cxx_qt::Threading for AlbumGridModel {}
    impl cxx_qt::Initialize for AlbumGridModel {}
}
use crate::{app, page_query, registry, worker};
use chilpa_api::{list_changes::{self, Step}, Album};
use cxx_qt::{CxxQtType as _, Threading as _};
use cxx_qt_lib::{QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QUrl, QVariant, QVector};
use std::{pin::Pin, rc::Rc};

const USER_ROLE: i32 = 256;
use chilpa_qt_kit::album_rows::Albums;
#[derive(Default)]
pub struct AlbumGridRust {
    kind: QString,
    key: QString,
    order: QString,
    group: QString,
    limit: i32,
    columns: i32,
    max_rows: i32,
    albums: i32,
    ready: bool,
    error: QString,
    source_ready: bool,
    rev: i32,
    content_rev: i32,
    stable_items: bool,
    snapshot_rev: i32,
    filter: QString,
    filter_context: QString,
    expanded: i32,
    fresh: i32,
    mixed: bool,
    anchor: Option<i32>,
    /// The artists of "artists", kept so the filter needs no query.
    artists: Vec<chilpa_api::ListedArtist>,
    /// The card of each artist the filter leaves, in the order of `list`.
    artist_cards: Vec<String>,
    list: Albums,
    /// Where each group starts, and the rows that leaves at this width.
    groups: Vec<(usize, String)>,
    /// Where each letter starts among the artists; their rows have no groups.
    letters: Vec<(usize, String)>,
    group_index: QString,
    choices: QString,
    rows: Vec<chilpa_api::GridRow>,
    pending: bool,
    generation: u64,
    loaded: Option<Identity>,
}
/// Kind, key, order, group, filter and filter context: what a load is of.
type Identity = (String, String, String, String, String, QString);

impl AlbumGridRust {
    fn identity(&self) -> Identity { (self.kind.to_string(), self.key.to_string(), self.order.to_string(), self.group.to_string(), self.filter.to_string(), crate::browse::grid_context(&self.kind, &self.filter_context)) }
    fn get<R>(&self, index: i32, f: impl FnOnce(&Album) -> R) -> Option<R> {
        self.list.with(usize::try_from(index).ok()?, f)
    }

    fn laid_out(&self) -> Vec<chilpa_api::GridRow> {
        list_changes::album_rows(self.list.len(), self.columns.max(0) as usize, self.max_rows.max(0) as usize, &self.groups)
    }
}

impl qobject::AlbumGridModel {
    pub fn retry(self: Pin<&mut Self>) { self.schedule(); }
    pub fn queue_collection(&self, action: &QString, shuffled: bool, limit: i32, label: &QString) {
        if !*self.ready() || !self.error().is_empty() { return; }
        let action = action.to_string();
        if !matches!((self.kind().to_string().as_str(), action.as_str()), ("all" | "discovery", _) | ("library", "random-album")) { return; }
        let Albums::Snapshot { ids, .. } = &self.rust().list else { return; };
        let action = chilpa_api::CollectionQueueAction::new(action, shuffled, limit, label.to_string());
        chilpa_qt_kit::bridge::queue_activity::collection(ids.clone(), true, action);
    }

    pub fn prepare_open(&self, index: i32) {
        if !matches!(self.rust().kind.to_string().as_str(), "artist" | "appearsOn") { return; }
        if let Some(id) = self.rust().get(index, |album| album.id) {
            app::with(|api| {
                if !api.group_artist_versions() { api.select_album_version(id, id); }
            });
        }
    }

    pub fn title(&self, index: i32, _rev: i32) -> QString {
        self.rust().get(index, |a| QString::from(&a.title)).unwrap_or_default()
    }
    pub fn explicit_content(&self, index: i32, _rev: i32) -> bool {
        self.rust().get(index, |album| album.explicit == Some(true)).unwrap_or(false)
    }
    pub fn ai_generated(&self, index: i32, _rev: i32) -> bool {
        self.rust().get(index, |album| album.ai_generated == Some(true)).unwrap_or(false)
    }
    pub fn subtitle(&self, index: i32, _rev: i32) -> QString {
        self.rust().get(index, |a| QString::from(&a.artist)).unwrap_or_default()
    }
    pub fn year(&self, index: i32, _rev: i32) -> QString {
        self.rust().get(index, |a| a.year.map(|year| QString::from(&year.to_string())).unwrap_or_default()).unwrap_or_default()
    }
    pub fn legacy_art(&self, index: i32, rev: i32) -> QUrl {
        self.art(index, rev, true)
    }
    pub fn art(&self, index: i32, _rev: i32, visible: bool) -> QUrl {
        self.rust().get(index, |album| chilpa_qt_kit::album_rows::artwork(album, visible)).unwrap_or_default()
    }
    pub fn artist(&self, index: i32, _rev: i32) -> QString {
        self.rust().artist_cards.get(index.max(0) as usize).map(QString::from).unwrap_or_default()
    }
    pub fn album_id(&self, index: i32, _rev: i32) -> i64 {
        self.rust().get(index, |a| a.id).unwrap_or(0)
    }
    pub fn index_of_album(&self, id: i64) -> i32 {
        self.rust().list.position(id).and_then(|index| i32::try_from(index).ok()).unwrap_or(-1)
    }

    pub fn select(mut self: Pin<&mut Self>, index: i32, modifiers: i32) {
        let (ids, toggle, anchor) = self.rust().list.selection(self.rust().anchor, index, modifiers);
        self.as_mut().rust_mut().anchor = anchor;
        registry::album_actions(move |actions| actions.select(ids, toggle));
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(row) = self.rust().rows.get(index.row().max(0) as usize) else { return QVariant::default() };
        match role - USER_ROLE {
            0 => QVariant::from(&(row.first as i32)),
            1 => QVariant::from(&(row.span as i32)),
            2 => QVariant::from(&QString::from(&row.label)),
            3 => QVariant::from(&self.rust().rev),
            _ => QVariant::default(),
        }
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        crate::format::roles(USER_ROLE, &["first", "span", "group", "revision"])
    }

    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.rust().rows.len() as i32
    }

    fn schedule(mut self: Pin<&mut Self>) {
        let identity = self.rust().identity();
        if self.rust().loaded.as_ref() != Some(&identity) || !self.error().is_empty() {
            self.as_mut().set_ready(false);
        }
        self.as_mut().set_error(QString::default());
        self.as_mut().rust_mut().generation = self.rust().generation.wrapping_add(1);
        if self.rust().pending {
            return;
        }
        self.as_mut().rust_mut().pending = true;
        let _ = self.qt_thread().queue(|model| model.reload());
    }

    fn reload(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().pending = false;
        let limit = self.rust().limit.max(1) as usize;
        let kind = self.rust().kind.to_string();
        // What this load is of, worked out once: the rows and the identity
        // `show` keeps agree even if the controls move when the choices land.
        let identity = self.rust().identity();
        if kind == "source" && *self.stable_items() && *self.ready() && self.rust().loaded.as_ref() == Some(&identity) {
            if let Albums::Loaded(rows) = &self.rust().list {
                let mut rows = rows.clone();
                app::with(|api| api.refresh_source_album_artwork(&mut rows));
                return self.show(Albums::Loaded(rows));
            }
        }
        if matches!(kind.as_str(), "sameArtist" | "related") {
            let generation = self.rust().generation.wrapping_add(1);
            self.as_mut().rust_mut().generation = generation;
            let (thread, id) = (self.qt_thread(), self.rust().key.to_string().parse().unwrap_or_default());
            worker::submit(move |reader| {
                let albums = reader.album_shelf(&kind, id, limit);
                let _ = thread.queue(move |model| {
                    if model.rust().generation == generation { model.show(Albums::Loaded(albums)); }
                });
            });
            return;
        }
        if matches!(kind.as_str(), "recentlyPlayed" | "recentlyPlayedEverywhere" | "recentlyAdded") {
            let generation = self.rust().generation.wrapping_add(1);
            self.as_mut().rust_mut().generation = generation;
            let (thread, revision, asked) = (self.qt_thread(), self.rust().content_rev, identity.clone());
            let cached = app::with(|api| api.home_section(&kind, limit, revision, move |rows| {
                let _ = thread.queue(move |model| model.home_arrived(&asked, limit, rows));
            }));
            if let Some(rows) = cached { self.home_arrived(&identity, limit, rows); }
            return;
        }
        let mut choices = None;
        let list = match self.rust().kind.to_string().as_str() {
            "all" | "discovery" => {
                // Sorting the whole library does not fit in a frame: the
                // worker takes the snapshot and the rows follow.
                let generation = self.rust().generation + 1;
                self.as_mut().rust_mut().generation = generation;
                let (order, group, text) = (self.rust().order.to_string(), self.rust().group.to_string(), self.rust().filter.to_string());
                let extras = crate::browse::read(|s| s.filter.clone());
                let scope = self.rust().key.to_string();
                page_query::query(self.qt_thread(),
                    move |reader| reader.collection_albums(&kind, &order, &group, &text, &extras, &scope),
                    move |model, found| model.arrive(generation, found),
                    move |model, error| model.failed(generation, error));
                return;
            }
            "artistLatest" => { let name = self.rust().key.to_string(); app::with(|api| api.cached_artist_releases(&name, false)).into_iter().take(1).collect::<Vec<_>>() }
            "artist" | "appearsOn" => {
                let shelf = app::with(|api| api.artist_shelf(&identity.1, kind == "appearsOn", &identity.2, &identity.3, &identity.4));
                choices = Some(shelf.choices);
                self.as_mut().rust_mut().groups = shelf.groups; shelf.albums
            }
            "source" => {
                let snapshot = chilpa_qt_kit::album_rows::source_snapshot(&identity.1, &identity.2, &identity.3, &identity.4, self.rust().limit);
                let ready = snapshot.ready();
                self.as_mut().rust_mut().source_ready = ready;
                if !ready { self.as_mut().set_ready(false); }
                choices = Some(snapshot.choices);
                self.as_mut().rust_mut().groups = snapshot.groups; snapshot.albums
            }
            "artists" | "discoveryArtists" => {
                // An artist is drawn as a card too: its name where a record's
                // title goes, how many records it has under it.
                let generation = self.rust().generation + 1;
                self.as_mut().rust_mut().generation = generation;
                let role = self.rust().key.to_string();
                let extras = crate::browse::read(|s| s.filter.clone());
                page_query::query(self.qt_thread(),
                    move |reader| if kind == "discoveryArtists" { reader.discovery_artists(&role) } else { reader.listed_artists(&role, &extras) },
                    move |model, artists| model.arrive_artists(generation, artists),
                    move |model, error| model.failed(generation, error));
                return;
            }
            "library" => {
                // Unlike the facet, this includes the album choice itself
                // and follows the result's requested order.
                let (ids, pages, order) = crate::browse::read(|s| (s.snapshot.album_ids.clone(), s.album_pages.clone(), s.order));
                let group = self.rust().group.to_string();
                if group.is_empty() { self.as_mut().rust_mut().groups.clear(); return self.show(Albums::Snapshot { ids, pages }); }
                let (generation, thread) = (self.rust().generation, self.qt_thread());
                worker::submit(move |reader| {
                    let found = reader.library_album_groups(ids, &group, order);
                    let _ = thread.queue(move |model| model.arrive(generation, found));
                });
                return;
            }
            "folder" | "ids" => {
                let ids = if kind == "ids" { serde_json::from_str(&self.rust().key.to_string()).unwrap_or_default() } else { chilpa_qt_folders::bridge::folder_view::album_ids() };
                return self.show(Albums::Snapshot { ids, pages: Rc::default() });
            }
            _ => Vec::new(),
        };
        // Published after the rows: a changed order reloads once, from them.
        self.as_mut().show_as(Albums::Loaded(list), identity);
        if let Some(choices) = choices { self.set_choices(QString::from(&choices)); }
    }

    /// Taken also when it was asked again since: the newer rows follow.
    fn home_arrived(self: Pin<&mut Self>, asked: &Identity, limit: usize, rows: chilpa_api::HomeRows) {
        if self.rust().identity() == *asked && self.rust().limit.max(1) as usize == limit {
            if let chilpa_api::HomeRows::Albums(rows) = rows { self.show(Albums::Loaded(rows)); }
        }
    }

    fn arrive_artists(mut self: Pin<&mut Self>, generation: u64, artists: Vec<chilpa_api::ListedArtist>) {
        if generation != self.rust().generation {
            return;
        }
        self.as_mut().rust_mut().artists = artists;
        self.show_artists();
    }

    fn failed(mut self: Pin<&mut Self>, generation: u64, error: String) {
        if generation != self.rust().generation { return; }
        self.as_mut().set_error(QString::from(error));
        self.as_mut().set_ready(true);
    }

    /// The artists the filter leaves, as cards.
    fn show_artists(mut self: Pin<&mut Self>) {
        let order = self.rust().order.to_string();
        let (cards, shown, letters) = chilpa_api::artist_cards_ordered(&self.rust().artists, &self.rust().filter.to_string(), &order);
        self.as_mut().rust_mut().artist_cards = shown;
        self.as_mut().rust_mut().letters = letters;
        self.show(Albums::Loaded(cards));
    }

    fn arrive(mut self: Pin<&mut Self>, generation: u64, found: chilpa_api::AlbumsFound) {
        if generation == self.rust().generation {
            self.as_mut().rust_mut().groups = found.groups;
            self.show(Albums::Snapshot { ids: found.ids, pages: Rc::default() });
        }
    }

    fn show(self: Pin<&mut Self>, list: Albums) { let identity = self.rust().identity(); self.show_as(list, identity); }

    fn show_as(mut self: Pin<&mut Self>, mut list: Albums, identity: Identity) {
        self.as_mut().set_error(QString::default());
        let artists = matches!(self.rust().kind.to_string().as_str(), "artists" | "discoveryArtists");
        let groups = serde_json::to_string(if artists { &self.rust().letters } else { &self.rust().groups }).unwrap_or_else(|_| "[]".into());
        self.as_mut().set_group_index(QString::from(groups));
        let same = self.rust().loaded.as_ref() == Some(&identity);
        let rows = list_changes::album_rows(list.len(), self.rust().columns.max(0) as usize, self.rust().max_rows.max(0) as usize, &self.rust().groups);
        if same && rows == self.rust().rows && matches!((&self.rust().list, &list), (Albums::Loaded(a), Albums::Loaded(b)) if a == b) { let ready = self.rust().kind.to_string() != "source" || self.rust().source_ready; self.as_mut().set_ready(ready); return; }
        self.as_mut().rust_mut().rev = self.rev().wrapping_add(1);
        let plan = if same && !self.rust().rows.is_empty() { match (&self.rust().list, &list) {
            (Albums::Loaded(old), Albums::Loaded(new)) => list_changes::albums(old, new, &self.rust().rows, &rows),
            _ => None,
        } } else { None };
        self.as_mut().set_fresh(-1);
        let expanded = list.retained_index(&self.rust().list, Some(self.rust().expanded), true).unwrap_or(-1);
        let count = list.len() as i32;
        self.as_mut().set_mixed(list.mixed());
        self.as_mut().rust_mut().anchor = list.retained_index(&self.rust().list, self.rust().anchor, false);
        let offset = list.stage(&mut self.as_mut().rust_mut().list, plan.as_ref());
        self.as_mut().rust_mut().list = list;
        self.as_mut().set_expanded(expanded);
        if let Some(plan) = plan {
            let parent = QModelIndex::default();
            let staged: Vec<_> = rows.iter().cloned().map(|mut row| { row.first += offset; row }).collect();
            let mut refused = false;
            for &step in &plan.steps {
                // SAFETY: each planned edit brackets its storage mutation; a move Qt refuses changes nothing, ends nothing and becomes a reset.
                let begun = unsafe { match step {
                    Step::Remove(at) => { self.as_mut().begin_remove_rows(&parent, at as i32, at as i32); true }
                    Step::Insert(at) => { self.as_mut().begin_insert_rows(&parent, at as i32, at as i32); true }
                    Step::Move { from, .. } => self.as_mut().begin_move_rows(&parent, from as i32, from as i32, &parent, step.destination() as i32),
                } };
                if !begun { refused = list_changes::refused(step); unsafe { self.as_mut().begin_reset_model() }; break; }
                step.apply(&mut self.as_mut().rust_mut().rows, &staged);
                unsafe { match step {
                    Step::Remove(_) => self.as_mut().end_remove_rows(), Step::Insert(_) => self.as_mut().end_insert_rows(), Step::Move { .. } => self.as_mut().end_move_rows(),
                } }
            }
            self.as_mut().rust_mut().list.finish(offset);
            self.as_mut().rust_mut().rows = rows;
            if refused { unsafe { self.as_mut().end_reset_model() } } else { for row in plan.published() { let at = self.index(row as i32, 0, &parent); self.as_mut().data_changed(&at, &at, &QVector::<i32>::default()); } }
        } else if same && rows.is_empty() == self.rust().rows.is_empty() && matches!(self.rust().list, Albums::Snapshot { .. }) {
            let (parent, old, new) = (QModelIndex::default(), self.rust().rows.len() as i32, rows.len() as i32);
            // SAFETY: the list grows or shrinks at its end, and each edit brackets the swap.
            unsafe { if new > old { self.as_mut().begin_insert_rows(&parent, old, new - 1) } else if new < old { self.as_mut().begin_remove_rows(&parent, new, old - 1) } };
            self.as_mut().rust_mut().rows = rows;
            unsafe { if new > old { self.as_mut().end_insert_rows() } else if new < old { self.as_mut().end_remove_rows() } };
            if new > 0 {
                let (first, last) = (self.index(0, 0, &parent), self.index(old.min(new) - 1, 0, &parent));
                self.as_mut().data_changed(&first, &last, &QVector::<i32>::default());
            }
        } else {
            // SAFETY: a new context or a large edit replaces all rows at once.
            unsafe { self.as_mut().begin_reset_model() };
            self.as_mut().rust_mut().rows = rows;
            unsafe { self.as_mut().end_reset_model() };
        }
        self.as_mut().rust_mut().loaded = Some(identity);
        self.as_mut().set_albums(count);
        let ready = self.rust().kind.to_string() != "source" || self.rust().source_ready;
        self.as_mut().set_ready(ready);
        self.as_mut().rev_changed();
    }

    /// Reflows cached albums without querying their data again.
    fn split_rows(mut self: Pin<&mut Self>) {
        let rows = self.rust().laid_out();
        // A refreshed snapshot or a width within the same column count
        // changes card bindings through rev, without tearing down the grid.
        if rows == self.rust().rows { return; }
        // SAFETY: the reset is begun and ended around the swap, as Qt asks.
        unsafe { self.as_mut().begin_reset_model() };
        self.as_mut().rust_mut().rows = rows;
        unsafe { self.as_mut().end_reset_model() };
    }
}

impl cxx_qt::Initialize for qobject::AlbumGridModel {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().set_expanded(-1);
        self.as_mut().set_fresh(-1);
        // Another kind's or key's choices are not this one's: unknown until it loads.
        self.as_mut().on_kind_changed(|mut m| { m.as_mut().set_ready(false); m.as_mut().set_choices(QString::default()); m.schedule(); }).release();
        self.as_mut().on_key_changed(|mut m| { m.as_mut().set_ready(false); m.as_mut().set_choices(QString::default()); m.schedule(); }).release();
        self.as_mut().on_order_changed(|m| m.schedule()).release();
        self.as_mut().on_group_changed(|m| m.schedule()).release();
        self.as_mut().on_limit_changed(|m| m.schedule()).release();
        self.as_mut().on_content_rev_changed(|m| m.schedule()).release();
        self.as_mut().on_filter_context_changed(|m| m.schedule()).release();
        self.as_mut().on_stable_items_changed(|mut m| { m.as_mut().rust_mut().loaded = None; m.schedule(); }).release();
        self.as_mut().on_snapshot_rev_changed(|mut m| {
            if *m.stable_items() { m.as_mut().rust_mut().loaded = None; m.schedule(); }
        }).release();
        self.as_mut()
            .on_filter_changed(|m| match m.kind().to_string().as_str() {
                "artists" | "discoveryArtists" if *m.ready() && m.error().is_empty() => m.show_artists(),
                "artists" | "discoveryArtists" => m.schedule(),
                "all" | "source" | "discovery" | "artist" | "appearsOn" => m.schedule(),
                _ => {}
            })
            .release();
        self.as_mut().on_columns_changed(|m| m.split_rows()).release();
        self.as_mut().on_max_rows_changed(|m| m.split_rows()).release();
    }
}
