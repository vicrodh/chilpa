//! The AI Lists document as its screen reads it, one JSON from the facade,
//! and the listener's commands. The screen's timer calls `refresh` only
//! while it shows and a request is under way (ADR-018).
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
        #[qproperty(QString, snapshot)]
        type SlopLists = super::SlopListsRust;

        /// Reads the document again: `{installed, plugin, name, options,
        /// sources, folders, folder, state, error, pending}`.
        #[qinvokable]
        fn refresh(self: Pin<&mut SlopLists>);

        /// The listener's command (`start`, `choose`, `create`...) with its
        /// JSON payload; the document is read again after it.
        #[qinvokable]
        fn command(self: Pin<&mut SlopLists>, action: &QString, payload: &QString);

        /// Whether an approved AI Lists plugin runs, for the sidebar.
        #[qinvokable]
        fn available(self: &SlopLists) -> bool;

        /// Plays the list on the screen in its order, or adds it to the queue.
        #[qinvokable]
        fn play(self: &SlopLists, queue_only: bool) -> bool;
    }
}

use chilpa_qt_kit::app;
use cxx_qt_lib::QString;
use std::pin::Pin;

#[derive(Default)]
pub struct SlopListsRust {
    snapshot: QString,
}

impl qobject::SlopLists {
    pub fn refresh(self: Pin<&mut Self>) {
        let snapshot = app::with(|api| api.slop_lists_json());
        self.set_snapshot(QString::from(&snapshot));
    }

    pub fn command(mut self: Pin<&mut Self>, action: &QString, payload: &QString) {
        let (action, payload) = (action.to_string(), payload.to_string());
        app::with(|api| api.slop_lists_command(&action, &payload));
        self.as_mut().refresh();
    }

    pub fn available(&self) -> bool {
        app::with(|api| api.slop_lists_available())
    }

    pub fn play(&self, queue_only: bool) -> bool {
        app::with(|api| api.slop_lists_play(queue_only))
    }
}
