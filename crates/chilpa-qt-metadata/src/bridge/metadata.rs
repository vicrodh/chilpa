//! The metadata editor as QML sees it (frontend ADR-0004).
//!
//! The form lives in the facade. Every invokable here is one call into it,
//! and `document` is what the facade says, as JSON. While a record is open
//! a thread queues a poll four times a second, which is how what the
//! worker finishes reaches the window.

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
        /// Moves with every change: `document(rev)` is read again.
        #[qproperty(i32, rev)]
        #[qproperty(bool, open)]
        /// Opening, saving, or waiting for something it asked for.
        #[qproperty(bool, busy)]
        #[qproperty(bool, discogs_quota)]
        #[qproperty(bool, choosing_beets_runtime)]
        type MetadataEditor = super::MetadataEditorRust;

        /// Zero as the track opens the record on its first.
        #[qinvokable] fn open_album(self: Pin<&mut MetadataEditor>, album_id: i64, focus_track: i64) -> bool;
        /// Opens several records, a JSON list of ids, as the discs of one.
        #[qinvokable] fn open_albums(self: Pin<&mut MetadataEditor>, ids_json: &QString) -> bool;
        #[qinvokable] fn close(self: Pin<&mut MetadataEditor>);
        /// The whole view, as JSON.
        #[qinvokable] fn document(self: &MetadataEditor, rev: i32) -> QString;
        #[qinvokable] fn set_album(self: Pin<&mut MetadataEditor>, name: &QString, value: &QString) -> bool;
        #[qinvokable] fn set_track(self: Pin<&mut MetadataEditor>, track_id: i64, name: &QString, value: &QString) -> bool;
        #[qinvokable] fn revert(self: Pin<&mut MetadataEditor>);
        #[qinvokable] fn finish_edit(self: Pin<&mut MetadataEditor>);
        /// "sidecar" | "files" | "xml" | "server"
        #[qinvokable] fn set_mode(self: Pin<&mut MetadataEditor>, mode: &QString) -> bool;
        /// "2.4" | "2.3"
        #[qinvokable] fn set_id3(self: Pin<&mut MetadataEditor>, version: &QString) -> bool;
        #[qinvokable] fn set_secondary_layers(self: Pin<&mut MetadataEditor>, on: bool);
        #[qinvokable] fn set_fill_empty_only(self: Pin<&mut MetadataEditor>, on: bool);
        /// "musicbrainz" | "discogs"
        #[qinvokable] fn set_provider(self: Pin<&mut MetadataEditor>, provider: &QString) -> bool;
        #[qinvokable] fn set_engine(self: Pin<&mut MetadataEditor>, engine: &QString) -> bool;
        #[qinvokable] fn set_beets_runtime(self: Pin<&mut MetadataEditor>, runtime: &QString) -> bool;
        #[qinvokable] fn choose_beets_runtime(self: Pin<&mut MetadataEditor>);
        #[qinvokable] fn probe_beets(self: Pin<&mut MetadataEditor>) -> bool;
        #[qinvokable] fn cancel_lookup(self: Pin<&mut MetadataEditor>);
        #[qinvokable] fn choose_change(self: Pin<&mut MetadataEditor>, key: &QString, selected: bool) -> bool;
        /// Marks every work and credit proposed.
        #[qinvokable] fn mark_classical(self: Pin<&mut MetadataEditor>) -> i32;
        #[qinvokable] fn search(self: Pin<&mut MetadataEditor>) -> bool;
        #[qinvokable] fn load(self: Pin<&mut MetadataEditor>, hit: i32) -> bool;
        #[qinvokable] fn select_disc(self: Pin<&mut MetadataEditor>, disc: i32) -> bool;
        /// How many tracks found their pair.
        #[qinvokable] fn apply(self: Pin<&mut MetadataEditor>) -> i32;
        #[qinvokable] fn set_artwork_provider(self: Pin<&mut MetadataEditor>, provider: &QString) -> bool;
        #[qinvokable] fn search_artwork(self: Pin<&mut MetadataEditor>) -> bool;
        #[qinvokable] fn choose_artwork(self: Pin<&mut MetadataEditor>, candidate: i32) -> bool;
        /// Opens the system's file picker and takes what is chosen.
        #[qinvokable] fn artwork_from_file(self: Pin<&mut MetadataEditor>);
        #[qinvokable] fn clear_artwork(self: Pin<&mut MetadataEditor>);
        #[qinvokable] fn save(self: Pin<&mut MetadataEditor>) -> bool;
        /// Stops the check a save waits for; nothing is saved.
        #[qinvokable] fn cancel_save(self: Pin<&mut MetadataEditor>);
        /// Deletes what the record's sidecars say of it.
        #[qinvokable] fn drop_sidecar(self: Pin<&mut MetadataEditor>) -> bool;
        /// Replaces a text in one field: `key` is one of the view's `replaceable`.
        #[qinvokable] fn substitute(self: Pin<&mut MetadataEditor>, key: &QString, find: &QString, replace: &QString, whole: bool, match_case: bool) -> i32;
        #[qinvokable] fn take_discogs_quota(self: Pin<&mut MetadataEditor>) -> bool;
    }

    impl cxx_qt::Threading for MetadataEditor {}
    impl cxx_qt::Initialize for MetadataEditor {}
}

use chilpa_qt_kit::app;
use cxx_qt::{CxxQtType as _, Threading as _};
use cxx_qt_lib::QString;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const POLL: std::time::Duration = std::time::Duration::from_millis(250);

#[derive(Default)]
pub struct MetadataEditorRust {
    rev: i32,
    open: bool,
    busy: bool,
    discogs_quota: bool,
    choosing_beets_runtime: bool,
    saving: bool,
    /// Cleared by the poll that sees the editor closed, which stops its thread.
    polling: Option<Arc<AtomicBool>>,
}

impl qobject::MetadataEditor {
    pub fn open_album(self: Pin<&mut Self>, album_id: i64, focus_track: i64) -> bool { self.then(|api| api.metadata_open(album_id, focus_track)) }
    pub fn open_albums(self: Pin<&mut Self>, ids_json: &QString) -> bool {
        let ids: Vec<i64> = serde_json::from_str(&ids_json.to_string()).unwrap_or_default();
        self.then(|api| api.metadata_open_set(&ids, 0))
    }
    pub fn close(self: Pin<&mut Self>) { self.then(|api| api.metadata_close()) }
    pub fn document(&self, _rev: i32) -> QString { QString::from(&app::with(|api| serde_json::to_string(api.metadata_view()).unwrap_or_else(|_| "{}".into()))) }
    pub fn set_album(self: Pin<&mut Self>, name: &QString, value: &QString) -> bool { let (name, value) = (name.to_string(), value.to_string()); self.then(|api| api.metadata_set_album(&name, &value)) }
    pub fn set_track(self: Pin<&mut Self>, track_id: i64, name: &QString, value: &QString) -> bool { let (name, value) = (name.to_string(), value.to_string()); self.then(|api| api.metadata_set_track(track_id, &name, &value)) }
    pub fn revert(self: Pin<&mut Self>) { self.then(|api| api.metadata_revert()) }
    pub fn finish_edit(self: Pin<&mut Self>) { self.then(|api| api.metadata_finish_edit()) }
    pub fn set_mode(self: Pin<&mut Self>, mode: &QString) -> bool { let mode = mode.to_string(); self.then(|api| api.metadata_set_mode(&mode)) }
    pub fn set_id3(self: Pin<&mut Self>, version: &QString) -> bool { let version = version.to_string(); self.then(|api| api.metadata_set_id3(&version)) }
    pub fn set_secondary_layers(self: Pin<&mut Self>, on: bool) { self.then(|api| api.metadata_set_secondary_layers(on)) }
    pub fn set_fill_empty_only(self: Pin<&mut Self>, on: bool) { self.then(|api| api.metadata_set_fill_empty_only(on)) }
    pub fn set_provider(self: Pin<&mut Self>, provider: &QString) -> bool { let provider = provider.to_string(); self.then(|api| api.metadata_set_provider(&provider)) }
    pub fn set_engine(self: Pin<&mut Self>, engine: &QString) -> bool { let engine = engine.to_string(); self.then(|api| api.metadata_set_engine(&engine)) }
    pub fn set_beets_runtime(self: Pin<&mut Self>, runtime: &QString) -> bool { let runtime = runtime.to_string(); self.then(|api| api.metadata_set_beets_runtime(&runtime)) }
    pub fn probe_beets(self: Pin<&mut Self>) -> bool { self.then(|api| api.metadata_probe_beets()) }
    pub fn cancel_lookup(self: Pin<&mut Self>) { self.then(|api| api.metadata_cancel_lookup()) }
    pub fn choose_change(self: Pin<&mut Self>, key: &QString, selected: bool) -> bool { let key = key.to_string(); self.then(|api| api.metadata_choose_change(&key, selected)) }
    pub fn mark_classical(self: Pin<&mut Self>) -> i32 { self.then(|api| api.metadata_mark_classical() as i32) }
    pub fn search(self: Pin<&mut Self>) -> bool { self.then(|api| api.metadata_search()) }
    pub fn load(self: Pin<&mut Self>, hit: i32) -> bool { self.then(|api| api.metadata_load(hit.max(0) as usize)) }
    pub fn select_disc(self: Pin<&mut Self>, disc: i32) -> bool {
        let Ok(disc) = u16::try_from(disc) else { return false };
        self.then(|api| api.metadata_select_disc(disc))
    }
    pub fn apply(self: Pin<&mut Self>) -> i32 { self.then(|api| api.metadata_apply() as i32) }
    pub fn set_artwork_provider(self: Pin<&mut Self>, provider: &QString) -> bool { let provider = provider.to_string(); self.then(|api| api.metadata_set_artwork_provider(&provider)) }
    pub fn search_artwork(self: Pin<&mut Self>) -> bool { self.then(|api| api.metadata_search_artwork()) }
    pub fn choose_artwork(self: Pin<&mut Self>, candidate: i32) -> bool { self.then(|api| api.metadata_choose_artwork(candidate.max(0) as usize)) }
    pub fn clear_artwork(self: Pin<&mut Self>) { self.then(|api| api.metadata_clear_artwork()) }
    pub fn save(self: Pin<&mut Self>) -> bool { self.then(|api| api.metadata_save()) }
    pub fn cancel_save(self: Pin<&mut Self>) { self.then(|api| api.metadata_cancel_save()) }
    pub fn drop_sidecar(self: Pin<&mut Self>) -> bool { self.then(|api| api.metadata_drop_sidecar()) }
    pub fn substitute(self: Pin<&mut Self>, key: &QString, find: &QString, replace: &QString, whole: bool, match_case: bool) -> i32 {
        let (key, find, replace) = (key.to_string(), find.to_string(), replace.to_string());
        self.then(|api| api.metadata_substitute(&key, &find, &replace, whole, match_case) as i32)
    }
    pub fn take_discogs_quota(self: Pin<&mut Self>) -> bool { self.then(|api|api.take_discogs_quota()) }

    pub fn artwork_from_file(self: Pin<&mut Self>) {
        let filters = vec![("JPEG, PNG".to_string(), vec!["jpg".to_string(), "jpeg".to_string(), "png".to_string()])];
        chilpa_qt_kit::dialogs::ask(self.qt_thread(), app::t("Choose a cover"), chilpa_qt_kit::dialogs::Ask::File { filters }, |editor, path| {
            editor.then(|api| api.metadata_artwork_from_file(&path));
        });
    }

    pub fn choose_beets_runtime(mut self: Pin<&mut Self>) {
        if *self.choosing_beets_runtime() { return; }
        self.as_mut().set_choosing_beets_runtime(true);
        let ask = chilpa_qt_kit::dialogs::Ask::File { filters: Vec::new() };
        chilpa_qt_kit::dialogs::ask_answered(self.qt_thread(), app::t("Choose the Python executable for beets"), ask, |mut editor, picked| {
            editor.as_mut().set_choosing_beets_runtime(false);
            if let Some(path) = picked {
                let runtime = path.to_string_lossy().into_owned();
                editor.then(|api| api.metadata_set_beets_runtime(&runtime));
            }
        });
    }

    /// Asks the facade for something and then shows what it says.
    fn then<R>(mut self: Pin<&mut Self>, ask: impl FnOnce(&mut chilpa_api::Chilpa) -> R) -> R {
        let answer = app::with(ask);
        self.as_mut().sync();
        answer
    }

    fn poll(self: Pin<&mut Self>) {
        self.then(|api| {
            api.metadata_poll();
        });
    }

    fn sync(mut self: Pin<&mut Self>) {
        let (rev, state, waiting) = app::with(|api| {
            let view = api.metadata_view();
            (view.rev as i32, view.state, view.state != "closed" && (view.lookup.searching || view.lookup.loading || view.lookup.completing || view.lookup.beets_busy || view.artwork.searching || view.artwork.loading))
        });
        let (open, saving) = (state != "closed", state == "saving");
        let was_saving = std::mem::replace(&mut self.as_mut().rust_mut().saving, saving);
        self.as_mut().set_open(open);
        self.as_mut().set_busy(state == "opening" || state == "checking" || saving || waiting);
        self.as_mut().set_discogs_quota(app::with(|api|api.discogs_quota_pending()));
        self.as_mut().set_rev(rev);
        if was_saving && !saving {
            // What a save left changes what every list shows: the facade
            // says so to whoever draws them.
            app::with(|api| api.mark_library_changed());
        }
        if !open {
            if let Some(active) = self.as_mut().rust_mut().polling.take() {
                active.store(false, Ordering::Relaxed);
            }
        } else if self.rust().polling.is_none() {
            let active = Arc::new(AtomicBool::new(true));
            self.as_mut().rust_mut().polling = Some(active.clone());
            let thread = self.qt_thread();
            std::thread::spawn(move || {
                while active.load(Ordering::Relaxed) {
                    std::thread::sleep(POLL);
                    if thread.queue(|editor| editor.poll()).is_err() {
                        break;
                    }
                }
            });
        }
    }
}

impl cxx_qt::Initialize for qobject::MetadataEditor {
    fn initialize(self: Pin<&mut Self>) {
        let thread = self.qt_thread();
        THREAD.with(|slot| *slot.borrow_mut() = Some(thread));
    }
}

thread_local! {
    /// The editor's thread, for whoever has to ask it something.
    static THREAD: std::cell::RefCell<Option<cxx_qt::CxxQtThread<qobject::MetadataEditor>>> = const { std::cell::RefCell::new(None) };
}

/// Opens the editor on a track of a record before its screen shows. A
/// record already open keeps what was typed into it; the screen asks before
/// another's changes are lost.
pub fn open_on(album: i64, track: i64) {
    ask(move |editor| {
        let kept = app::with(|api| {
            let view = api.metadata_view();
            view.state != "closed" && (view.album_id == album || view.dirty)
        });
        if !kept {
            editor.open_album(album, track);
        }
    });
}

/// Queues `f` on the editor, from another object: a list of tracks opening
/// it on one of them. Dropped if the editor has not started, which only
/// happens before the window is up.
pub fn ask(f: impl FnOnce(Pin<&mut qobject::MetadataEditor>) + Send + 'static) {
    THREAD.with(|slot| {
        if let Some(thread) = slot.borrow().as_ref() {
            let _ = thread.queue(f);
        }
    });
}
