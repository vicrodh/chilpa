//! The genre, label and year of a queue's tracks, read on the shared worker
//! and only while the queue shows one of those columns.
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
        #[qproperty(i32, revision, READ, NOTIFY)]
        type QueueFacts = super::QueueFactsRust;
        /// Reads a queue's facts; `rev` is what changes when the library's
        /// tracks do. The same tracks at the same `rev` are not read again.
        #[qinvokable]
        fn show(self: Pin<&mut QueueFacts>, queue: &QString, rev: i32);
        /// No column shows them: lets go of what was read.
        #[qinvokable]
        fn forget(self: Pin<&mut QueueFacts>);
        /// A track's "genre", "label" or "year"; empty when it is not known.
        #[qinvokable]
        fn of(self: &QueueFacts, id: f64, name: &QString, revision: i32) -> QString;
    }
    impl cxx_qt::Threading for QueueFacts {}
}
use chilpa_api::CatalogFacts;
use chilpa_qt_kit::{app, page_query};
use cxx_qt::{CxxQtType as _, Threading as _};
use cxx_qt_lib::QString;
use std::collections::{HashMap, HashSet};
use std::pin::Pin;

#[derive(Default)]
pub struct QueueFactsRust {
    revision: i32,
    /// Counts the questions, so a late answer to an older one is dropped.
    asked: u64,
    /// The tracks of the last question and the library's revision then.
    held: Option<(i32, HashSet<String>)>,
    found: HashMap<i64, CatalogFacts>,
}

impl qobject::QueueFacts {
    pub fn show(mut self: Pin<&mut Self>, queue: &QString, rev: i32) {
        let paths: HashSet<String> = app::with(|api| api.listen_paths(queue.to_string().parse().unwrap_or(0))).into_iter().collect();
        if self.rust().held.as_ref().is_some_and(|(at, held)| *at == rev && paths.is_subset(held)) { return; }
        let wanted: Vec<String> = paths.iter().cloned().collect();
        let mut this = self.as_mut().rust_mut();
        this.held = Some((rev, paths));
        this.asked += 1;
        let asked = this.asked;
        page_query::query(self.qt_thread(), move |reader| reader.catalog_facts(&wanted),
            move |facts, found| facts.arrived(asked, found), move |facts, _| facts.arrived(asked, None));
    }

    fn arrived(mut self: Pin<&mut Self>, asked: u64, found: Option<HashMap<i64, CatalogFacts>>) {
        let mut this = self.as_mut().rust_mut();
        if this.asked != asked { return; }
        // What could not be read is asked for again at the next change.
        let Some(found) = found else { this.held = None; return };
        this.found = found;
        this.revision += 1;
        self.revision_changed();
    }

    pub fn forget(mut self: Pin<&mut Self>) {
        let mut this = self.as_mut().rust_mut();
        this.asked += 1;
        this.held = None;
        this.found = HashMap::new();
    }

    pub fn of(&self, id: f64, name: &QString, _revision: i32) -> QString {
        let Some(facts) = self.rust().found.get(&(id as i64)) else { return QString::default() };
        match name.to_string().as_str() {
            "genre" => QString::from(&facts.genre),
            "label" => QString::from(&facts.label),
            "year" => facts.year.filter(|year| *year > 0).map(|year| QString::from(&year.to_string())).unwrap_or_default(),
            _ => QString::default(),
        }
    }
}
