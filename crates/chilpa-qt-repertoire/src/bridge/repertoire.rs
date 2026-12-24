//! One page of periods, performers or instruments, read once on the queries thread. A
//! section opened whole keeps its rows here, and the view takes them by
//! index. A page that was read is not read again while it stays open.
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
        #[qproperty(QString, document, READ, NOTIFY)]
        #[qproperty(bool, loading, READ, NOTIFY)]
        #[qproperty(i32, count, READ, NOTIFY)]
        #[qproperty(i32, revision, READ, NOTIFY)]
        type RepertoireModel = super::RepertoireRust;
        /// "periods", "performers" or "instruments", and the section to open whole.
        #[qinvokable]
        fn request(self: Pin<&mut RepertoireModel>, kind: &QString, only: &QString);
        /// A row of the section opened whole, as JSON.
        #[qinvokable]
        fn entry(self: &RepertoireModel, index: i32, revision: i32) -> QString;
        /// Plays the work of that key.
        #[qinvokable]
        fn play(self: &RepertoireModel, key: &QString);
    }
    impl cxx_qt::Threading for RepertoireModel {}
}
use chilpa_qt_kit::{app, bridge::queue_activity, worker};
use cxx_qt::{CxxQtType as _, Threading as _};
use cxx_qt_lib::{QString, QUrl};
use serde_json::{json, Value};
use std::pin::Pin;

const KEY: usize = 65_536;

#[derive(Default)]
pub struct RepertoireRust {
    document: QString,
    loading: bool,
    count: i32,
    revision: i32,
    asked: Option<(String, String)>,
    rows: Vec<String>,
    generation: chilpa_qt_kit::album_pages::Generation,
}

impl qobject::RepertoireModel {
    pub fn request(mut self: Pin<&mut Self>, kind: &QString, only: &QString) {
        let asked = (kind.to_string(), only.to_string());
        if asked.1.len() > KEY || self.rust().asked.as_ref() == Some(&asked) { return; }
        self.as_mut().rust_mut().asked = Some(asked.clone());
        self.as_mut().rust_mut().loading = true;
        self.as_mut().loading_changed();
        let ticket = self.rust().generation.next();
        let thread = self.qt_thread();
        worker::submit_checked(move |reader| {
            if !ticket.current() { return; }
            let mut page = match reader {
                Ok(reader) => reader.repertoire_page(&asked.0, &asked.1),
                Err(error) => json!({"error": error, "sections": []}),
            };
            let rows = shown(&mut page, !asked.1.is_empty());
            let _ = thread.queue(move |model| if ticket.current() { model.arrived(page, rows) });
        });
    }

    fn arrived(mut self: Pin<&mut Self>, page: Value, rows: Vec<String>) {
        // A page that failed can be asked for again.
        if page.get("error").is_some() { self.as_mut().rust_mut().asked = None; }
        let next = self.rust().revision.wrapping_add(1);
        {
            let mut state = self.as_mut().rust_mut();
            state.count = rows.len().min(i32::MAX as usize) as i32;
            state.rows = rows;
            state.document = QString::from(page.to_string());
            state.revision = next;
            state.loading = false;
        }
        self.as_mut().document_changed();
        self.as_mut().revision_changed();
        self.as_mut().count_changed();
        self.as_mut().loading_changed();
    }

    pub fn entry(&self, index: i32, _revision: i32) -> QString {
        usize::try_from(index).ok().and_then(|index| self.rust().rows.get(index)).map_or_else(|| QString::from("{}"), |row| QString::from(row.as_str()))
    }

    pub fn play(&self, key: &QString) {
        let key = key.to_string();
        if key.is_empty() || key.len() > KEY { return; }
        worker::submit(move |reader| {
            let paths = reader.paths(&reader.discovery_snapshot(&key).ids);
            if paths.is_empty() { return; }
            queue_activity::post(move || { app::with(|api| api.play_from(&paths, 0)); });
        });
    }
}

/// Portraits as addresses, and the rows of a section opened whole apart
/// from its document.
fn shown(page: &mut Value, whole: bool) -> Vec<String> {
    let mut rows = Vec::new();
    for section in page["sections"].as_array_mut().into_iter().flatten() {
        for list in ["composers", "people", "works"] {
            let Some(entries) = section.get_mut(list).and_then(Value::as_array_mut) else { continue };
            for entry in entries.iter_mut() {
                if let Some(path) = entry["portrait"].as_str().filter(|path| !path.is_empty() && !path.contains("://")) {
                    entry["portrait"] = QUrl::from_local_file(&QString::from(path)).to_string().to_string().into();
                }
            }
            if whole { rows.extend(std::mem::take(entries).into_iter().map(|entry| entry.to_string())); }
        }
    }
    rows
}
