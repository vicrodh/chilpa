//! What each playlist does with the tracks dragged over the sidebar.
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
        type TrackDrop = super::TrackDropRust;
        /// "takes", "closed" or "source" by playlist id: it takes them all, it
        /// cannot be changed, or it holds only its own source's tracks; "files"
        /// for all when one of the tracks is a file the library does not have.
        #[qinvokable]
        fn playlists(self: &TrackDrop, tracks: &QString) -> QString;
    }
}
use chilpa_api::PlaylistTarget;
use cxx_qt_lib::QString;
use std::collections::BTreeMap;

#[derive(Default)]
pub struct TrackDropRust;

fn verdict(target: &PlaylistTarget) -> &'static str {
    match (target.accepts, target.playlist.writable) {
        (true, _) => "takes",
        (false, false) => "closed",
        (false, true) => "source",
    }
}

impl qobject::TrackDrop {
    pub fn playlists(&self, tracks: &QString) -> QString {
        let ids: Vec<i64> = serde_json::from_str(&tracks.to_string()).unwrap_or_default();
        let targets = chilpa_qt_kit::app::with(|api| api.playlist_targets(&ids, ""));
        let said: BTreeMap<String, &str> = targets.iter().map(|target| (target.playlist.id.to_string(), if ids.contains(&0) { "files" } else { verdict(target) })).collect();
        QString::from(&serde_json::to_string(&said).unwrap_or_default())
    }
}
