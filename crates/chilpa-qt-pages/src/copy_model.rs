//! One page's handle on its collection copy: column filters, choices, rows,
//! actions and whole-list play read from the copy. Every call returns at
//! once; answers come with `poll`, which QML calls only while `busy`.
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
        #[qproperty(QString, route, READ = route, WRITE = choose_route, NOTIFY = route_changed)]
        #[qproperty(bool, active, READ = active, WRITE = show, NOTIFY = active_changed)]
        #[qproperty(bool, filling, READ = filling, WRITE = fill, NOTIFY = filling_changed)]
        #[qproperty(QString, filters, READ = filters, WRITE = filter, NOTIFY = filters_changed)]
        #[qproperty(i32, count)]
        #[qproperty(i32, revision)]
        #[qproperty(i32, loaded)]
        #[qproperty(bool, complete)]
        #[qproperty(bool, limited)]
        #[qproperty(bool, updating)]
        #[qproperty(QString, column_result)]
        #[qproperty(QString, action)]
        #[qproperty(bool, busy)]
        #[qproperty(bool, filters_pending)]
        #[qproperty(QString, error)]
        type CollectionCopyModel = super::CopyRust;

        #[cxx_name = "route"]
        fn route(self: &CollectionCopyModel) -> QString;
        #[cxx_name = "setRoute"]
        fn choose_route(self: Pin<&mut CollectionCopyModel>, route: QString);
        #[qsignal]
        #[cxx_name = "routeChanged"]
        fn route_changed(self: Pin<&mut CollectionCopyModel>);
        #[cxx_name = "active"]
        fn active(self: &CollectionCopyModel) -> bool;
        #[cxx_name = "setActive"]
        fn show(self: Pin<&mut CollectionCopyModel>, active: bool);
        #[qsignal]
        #[cxx_name = "activeChanged"]
        fn active_changed(self: Pin<&mut CollectionCopyModel>);
        #[cxx_name = "filling"]
        fn filling(self: &CollectionCopyModel) -> bool;
        #[cxx_name = "setFilling"]
        fn fill(self: Pin<&mut CollectionCopyModel>, filling: bool);
        #[qsignal]
        #[cxx_name = "fillingChanged"]
        fn filling_changed(self: Pin<&mut CollectionCopyModel>);
        #[cxx_name = "filters"]
        fn filters(self: &CollectionCopyModel) -> QString;
        #[cxx_name = "setFilters"]
        fn filter(self: Pin<&mut CollectionCopyModel>, filters: QString);
        #[qsignal]
        #[cxx_name = "filtersChanged"]
        fn filters_changed(self: Pin<&mut CollectionCopyModel>);

        #[qinvokable] fn poll(self: Pin<&mut CollectionCopyModel>);
        #[qinvokable] fn seek(self: Pin<&mut CollectionCopyModel>, first: i32, last: i32);
        #[qinvokable] fn entry(self: &CollectionCopyModel, index: i32, revision: i32) -> QString;
        #[qinvokable] fn request_column(self: Pin<&mut CollectionCopyModel>, field: &QString, search: &QString, cursor: &QString);
        #[qinvokable] fn close_column(self: Pin<&mut CollectionCopyModel>);
        #[qinvokable] fn prepare_action(self: Pin<&mut CollectionCopyModel>, token: &QString) -> bool;
        #[qinvokable] fn pin_action(self: Pin<&mut CollectionCopyModel>) -> bool;
        #[qinvokable] fn release_action(self: Pin<&mut CollectionCopyModel>);
        #[qinvokable] fn release_preview(self: Pin<&mut CollectionCopyModel>);
        #[qinvokable] fn prepare_list_play(self: Pin<&mut CollectionCopyModel>, position: i32, reference: &QString) -> bool;
    }
    impl cxx_qt::Initialize for CollectionCopyModel {}
}
use crate::copy_state::{CopyState, ROWS};
use chilpa_api::{COPY_UNREAD, NativeCollectionCopy};
use cxx_qt::CxxQtType as _;
use cxx_qt_lib::QString;
use serde_json::{Value, json};
use std::pin::Pin;

/// Longest route the facade takes, as the collection window allows.
const ROUTE: usize = 32768;

#[derive(Default)]
pub struct CopyRust {
    route: QString, active: bool, filling: bool, filters: QString,
    count: i32, revision: i32, loaded: i32, complete: bool, limited: bool, updating: bool,
    column_result: QString, action: QString, busy: bool, filters_pending: bool, error: QString,
    copy: Option<NativeCollectionCopy>, opened: String, wanted: Value, request: u64, state: CopyState,
}

impl qobject::CollectionCopyModel {
    pub fn route(&self) -> QString { self.rust().route.clone() }
    pub fn active(&self) -> bool { self.rust().active }
    pub fn filling(&self) -> bool { self.rust().filling }
    pub fn filters(&self) -> QString { self.rust().filters.clone() }

    pub fn choose_route(mut self: Pin<&mut Self>, route: QString) {
        if route == self.rust().route { return; }
        self.as_mut().rust_mut().route = route;
        self.as_mut().route_changed();
        self.sync();
    }
    pub fn show(mut self: Pin<&mut Self>, active: bool) {
        if active == self.rust().active { return; }
        self.as_mut().rust_mut().active = active;
        self.as_mut().active_changed();
        self.sync();
    }
    pub fn fill(mut self: Pin<&mut Self>, filling: bool) {
        if filling == self.rust().filling { return; }
        self.as_mut().rust_mut().filling = filling;
        self.as_mut().filling_changed();
        if self.rust().copy.is_some() {
            self.as_mut().walk(filling);
            self.publish();
        }
    }
    pub fn filter(mut self: Pin<&mut Self>, filters: QString) {
        if filters == self.rust().filters { return; }
        let wanted = serde_json::from_str::<Value>(&filters.to_string()).ok().filter(Value::is_object).unwrap_or_else(|| json!({}));
        self.as_mut().rust_mut().filters = filters;
        self.as_mut().filters_changed();
        if wanted == self.rust().wanted { return; }
        self.as_mut().rust_mut().wanted = wanted;
        if self.rust().copy.is_some() {
            self.as_mut().rust_mut().state.filters_changed();
            self.as_mut().select();
            self.publish();
        }
    }

    fn next_request(mut self: Pin<&mut Self>) -> u64 {
        let next = self.rust().request.wrapping_add(1).max(1);
        self.as_mut().rust_mut().request = next;
        next
    }

    /// Opens a copy for the route while the page is shown; closes it, and
    /// forgets what it read, when the page hides or the route changes.
    fn sync(mut self: Pin<&mut Self>) {
        let route = self.rust().route.to_string();
        let wanted = self.rust().active && !route.is_empty() && route.len() <= ROUTE;
        if self.rust().copy.is_some() && (!wanted || self.rust().opened != route) {
            // Dropping the handle closes its session: its replies go with it.
            self.as_mut().rust_mut().copy = None;
            self.as_mut().rust_mut().opened.clear();
            self.as_mut().rust_mut().state.reset();
        }
        if wanted && self.rust().copy.is_none() {
            let copy = crate::app::with(|api| api.native_collection_copy());
            self.as_mut().rust_mut().copy = Some(copy);
            self.as_mut().rust_mut().opened = route;
            self.as_mut().select();
            if self.rust().filling { self.as_mut().walk(true); }
        }
        self.publish();
    }

    fn select(mut self: Pin<&mut Self>) {
        let request = self.as_mut().next_request();
        let this = self.as_mut().rust_mut().get_mut();
        let Some(copy) = this.copy.as_mut() else { return };
        // The answer brings the first visible window, so a filter change
        // swaps count and rows in one poll.
        copy.select_at(&this.opened, &this.wanted, this.state.window_first(), request);
        this.state.asked_select(request);
    }

    fn walk(mut self: Pin<&mut Self>, on: bool) {
        let this = self.as_mut().rust_mut().get_mut();
        let Some(copy) = this.copy.as_mut() else { return };
        copy.fill(&this.opened, on);
        this.state.filling(on);
    }

    pub fn poll(mut self: Pin<&mut Self>) {
        let this = self.as_mut().rust_mut().get_mut();
        let Some(copy) = this.copy.as_mut() else { return };
        // Asked before draining: once the walk is over, its last progress is
        // already among the replies.
        let walking = copy.walking();
        for reply in copy.poll() {
            this.state.apply(reply, &this.opened);
        }
        if this.state.walking(walking) { self.as_mut().select(); }
        self.publish();
    }

    pub fn seek(mut self: Pin<&mut Self>, first: i32, last: i32) {
        self.as_mut().rust_mut().state.seek(first.max(0) as usize, last.max(0) as usize);
        self.publish();
    }

    pub fn entry(&self, index: i32, _revision: i32) -> QString {
        if index < 0 { return QString::from("{}"); }
        QString::from(self.rust().state.entry(index as usize))
    }

    pub fn request_column(mut self: Pin<&mut Self>, field: &QString, search: &QString, cursor: &QString) {
        let (field, search, cursor) = (field.to_string(), search.to_string(), cursor.to_string());
        let request = self.as_mut().next_request();
        let this = self.as_mut().rust_mut().get_mut();
        this.state.asked_column(request, &field, &search, &cursor);
        match this.copy.as_mut() {
            Some(copy) => copy.column(&field, &search, &cursor, request),
            None => this.state.apply(json!({"request":request,"kind":"error","message":COPY_UNREAD}), ""),
        }
        self.publish();
    }

    pub fn close_column(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().state.close_column();
        self.publish();
    }

    /// Acts on the row read at `copy:<position>`; the facade answers
    /// "stale" when another item took that position since.
    pub fn prepare_action(self: Pin<&mut Self>, token: &QString) -> bool {
        let Some(position) = token.to_string().strip_prefix("copy:").and_then(|at| at.parse::<usize>().ok()) else { return false };
        let Some(reference) = self.rust().state.reference(position) else { return false };
        self.ask(|copy, request| copy.action(position, &reference, NativeCollectionCopy::lease_id(), request))
    }

    /// Plays the filtered tracks from `position`; false while nothing of
    /// the copy is stored, so QML plays the page instead.
    pub fn prepare_list_play(self: Pin<&mut Self>, position: i32, reference: &QString) -> bool {
        let reference = reference.to_string();
        if position < 0 || reference.is_empty() || self.rust().state.loaded == 0 { return false; }
        self.ask(|copy, request| copy.list_play(position as usize, &reference, NativeCollectionCopy::lease_id(), request))
    }

    fn ask(mut self: Pin<&mut Self>, send: impl FnOnce(&mut NativeCollectionCopy, u64)) -> bool {
        if self.rust().copy.is_none() || self.rust().state.action_waiting() { return false; }
        let request = self.as_mut().next_request();
        let this = self.as_mut().rust_mut().get_mut();
        let copy = this.copy.as_mut().expect("an open copy");
        copy.release_action();
        send(copy, request);
        this.state.asked_action(request);
        self.publish();
        true
    }

    pub fn pin_action(mut self: Pin<&mut Self>) -> bool {
        let this = self.as_mut().rust_mut().get_mut();
        let lease = this.state.lease;
        if lease == 0 || !this.copy.as_mut().is_some_and(|copy| copy.pin_action(lease)) { return false; }
        this.state.preview = lease;
        this.state.lease = 0;
        true
    }

    pub fn release_action(mut self: Pin<&mut Self>) {
        let this = self.as_mut().rust_mut().get_mut();
        if let Some(copy) = this.copy.as_mut() { copy.release_action(); }
        this.state.clear_action();
        self.publish();
    }

    pub fn release_preview(mut self: Pin<&mut Self>) {
        let this = self.as_mut().rust_mut().get_mut();
        if let Some(copy) = this.copy.as_mut() { copy.release_preview(); }
        this.state.preview = 0;
    }

    /// Asks the rows the visible window lacks, then copies the state to the
    /// properties; each setter signals only a real change.
    fn publish(mut self: Pin<&mut Self>) {
        let this = self.as_mut().rust_mut().get_mut();
        if let Some(copy) = this.copy.as_mut() {
            while let Some(first) = this.state.next_rows() {
                let request = this.request.wrapping_add(1).max(1);
                this.request = request;
                copy.rows(first, ROWS, request);
                this.state.asked_rows(request, first);
            }
        }
        let state = &self.rust().state;
        let (count, loaded, complete, limited, updating, busy, pending) =
            (state.count, state.loaded, state.complete, state.limited, state.updating, state.busy(), state.filters_pending());
        let (column, action, error) = (QString::from(state.column_result.as_str()), QString::from(state.action()), QString::from(state.error()));
        self.as_mut().set_count(count);
        self.as_mut().set_loaded(loaded);
        self.as_mut().set_complete(complete);
        self.as_mut().set_limited(limited);
        self.as_mut().set_updating(updating);
        self.as_mut().set_column_result(column);
        self.as_mut().set_action(action);
        self.as_mut().set_error(error);
        if self.as_mut().rust_mut().state.take_rows_changed() {
            let next = self.revision().wrapping_add(1);
            self.as_mut().set_revision(next);
        }
        // After the revision: the list waits for the new set's rows until this drops.
        self.as_mut().set_filters_pending(pending);
        self.set_busy(busy);
    }
}

impl cxx_qt::Initialize for qobject::CollectionCopyModel {
    /// `action` starts as `{}`, so QML can parse it before any route.
    fn initialize(self: Pin<&mut Self>) {
        self.publish();
    }
}
