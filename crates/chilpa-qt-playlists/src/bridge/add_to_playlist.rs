//! Asks the window's one add-to-playlist picker to open. It is mounted once
//! and outlives the menus that ask for it, as QBZ's is: a menu is closed by
//! the time somebody picks a playlist.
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
        type AddToPlaylist = super::AddToPlaylistRust;

        /// Opens the picker for those library track ids (JSON); with none,
        /// it is "New playlist".
        #[qinvokable]
        fn show(self: Pin<&mut AddToPlaylist>, tracks: &QString);

        /// Those tracks were dropped on that playlist: they go to it, and the
        /// picker opens only when something has to be asked or said.
        #[qinvokable]
        fn give(self: Pin<&mut AddToPlaylist>, tracks: &QString, playlist: i64);

        #[qsignal]
        fn given(self: Pin<&mut AddToPlaylist>, tracks: QString, playlist: i64);

        #[qinvokable]
        fn finish(self: Pin<&mut AddToPlaylist>);

        #[qsignal]
        fn asked(self: Pin<&mut AddToPlaylist>, tracks: QString);

        /// Opens "Save queue as playlist": the whole form, its name given, for
        /// `queue`, a tab of the Queues screen; 0 is the live queue.
        #[qinvokable]
        fn save_queue(self: Pin<&mut AddToPlaylist>, name: &QString, queue: i64);

        #[qsignal]
        fn queue_asked(self: Pin<&mut AddToPlaylist>, name: QString, queue: i64);
    }
}

use cxx_qt_lib::QString;
use cxx_qt::CxxQtType as _;
use std::pin::Pin;

#[derive(Default)]
pub struct AddToPlaylistRust {
    /// One for each selection shown or dropped, until all are answered.
    holds: Vec<chilpa_api::SelectionHold>,
}

impl qobject::AddToPlaylist {
    pub fn show(mut self: Pin<&mut Self>, tracks: &QString) {
        self.as_mut().keep(tracks);
        self.asked(tracks.clone());
    }
    pub fn give(mut self: Pin<&mut Self>, tracks: &QString, playlist: i64) {
        self.as_mut().keep(tracks);
        self.given(tracks.clone(), playlist);
    }
    /// The tracks stay known until the answer, whatever page they came from.
    fn keep(self: Pin<&mut Self>, tracks: &QString) {
        let ids: Vec<i64> = serde_json::from_str(&tracks.to_string()).unwrap_or_default();
        let hold = chilpa_qt_kit::app::with(|api| api.hold_playlist_tracks(&ids));
        self.rust_mut().holds.push(hold);
    }
    pub fn finish(self: Pin<&mut Self>) { self.rust_mut().holds.clear(); }
    pub fn save_queue(self: Pin<&mut Self>, name: &QString, queue: i64) { self.queue_asked(name.clone(), queue); }
}
