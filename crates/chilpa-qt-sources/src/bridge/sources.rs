//! I expose the sources that are browsed: where the window stands and what it sees.
#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
    }
    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(QString, snapshot)]
        #[qproperty(i32, revision)]
        type Sources = super::SourcesRust;
        #[qinvokable]
        fn refresh(self: Pin<&mut Sources>);
        #[qinvokable]
        fn command(self: Pin<&mut Sources>, action: &QString, id: &QString, text: &QString);
        /// A listing's page as JSON: title, state, folders, memberships.
        #[qsignal]
        fn server_media_requested(self: Pin<&mut Sources>, kind: &QString, id: i64);
        #[qinvokable]
        fn server_media_info(self: &Sources, kind: &QString, id: i64) -> QString;
        #[qinvokable]
        fn server_media_delete(self: &Sources, kind: &QString, id: i64, reference: &QString, source: i64) -> QString;
        #[qinvokable]
        fn server_media_status(self: &Sources, request: &QString) -> QString;
        #[qinvokable]
        fn art(self: &Sources, plugin: &QString, image: &QString, rev: i32) -> QUrl;
        #[qinvokable]
        fn track_art(self: &Sources, id: i64, rev: i32) -> QUrl;
        #[qinvokable]
        fn artist_key(self: &Sources, id: i64, path: &QString) -> QString;
        #[qinvokable]
        fn track_artist(self: &Sources, path: &QString, credit: &QString) -> QString;
        #[qinvokable] fn credit_document(self: &Sources, id: i64, path: &QString, rev: i32) -> QString;
        #[qinvokable] fn artist_link(self: &Sources, id: i64, name: &QString) -> QString;
        #[qinvokable]
        fn reference_card(self: &Sources, plugin: &QString, reference: &QString) -> i64;
        #[qinvokable]
        fn card(self: &Sources, id: i64, rev: i32) -> QString;
        #[qinvokable] fn card_header(self: &Sources, id: i64, rev: i32) -> QString;
        #[qinvokable] fn card_page(self: &Sources, id: i64, rev: i32) -> QString;
        #[qinvokable]
        fn favorite_pending(self: &Sources, plugin: &QString, reference: &QString, rev: i32) -> bool;
        #[qinvokable]
        fn art_colors(self: &Sources, id: i64, rev: i32) -> QString;
        #[qinvokable]
        fn album_libraries(self: &Sources, rev: i32) -> QString;
        #[qinvokable]
        fn track_libraries(self: &Sources, rev: i32) -> QString;
        #[qinvokable]
        fn home_libraries(self: &Sources, rev: i32) -> QString;
        #[qinvokable]
        fn page(self: &Sources, key: &QString, rev: i32) -> QString;
        /// Explicitly approved trusted QML. Empty for ordinary or disabled plugins.
        #[qinvokable]
        fn display(self: &Sources, plugin: &QString, rev: i32) -> QUrl;
        /// What MusicBrainz and Last.fm know of an artist by name, for the
        /// page's Network sidebar; `loading` until it is read.
        #[qinvokable]
        fn network(self: &Sources, name: &QString, rev: i32) -> QString;
        #[qinvokable]
        fn network_allowed(self: &Sources, name: &QString, rev: i32) -> bool;
        #[qinvokable]
        fn scene(self: &Sources, rev: i32) -> QString;
        #[qinvokable]
        fn scene_open(self: Pin<&mut Sources>, name: &QString, include_sources: bool);
        #[qinvokable]
        fn scene_more(self: Pin<&mut Sources>);
        #[qinvokable]
        fn scene_retry(self: Pin<&mut Sources>);
        #[qinvokable]
        fn scene_close(self: Pin<&mut Sources>);
    }
}
use cxx_qt_lib::{QString, QUrl};
use std::pin::Pin;
#[derive(Default)]
pub struct SourcesRust { snapshot: QString, revision: i32 }
impl qobject::Sources {
    pub fn server_media_info(&self, kind: &QString, id: i64) -> QString {
        QString::from(crate::app::with(|api| api.server_media_info(&kind.to_string(), id)))
    }
    pub fn server_media_delete(&self, kind: &QString, id: i64, reference: &QString, source: i64) -> QString {
        QString::from(crate::app::with(|api| api.server_media_delete(&kind.to_string(), id, &reference.to_string(), source)))
    }
    pub fn server_media_status(&self, request: &QString) -> QString {
        QString::from(crate::app::with(|api| api.server_media_status(&request.to_string())))
    }
    pub fn display(&self, plugin: &QString, _rev: i32) -> QUrl {
        crate::app::with(|api| api.plugin_display(&plugin.to_string()))
            .map(|(path, epoch)| {
                let mut url = QUrl::from_local_file(&QString::from(path.to_string_lossy().as_ref()));
                url.set_query(&QString::from(format!("revision={epoch}")));
                url
            })
            .unwrap_or_default()
    }
    pub fn refresh(mut self: Pin<&mut Self>) {
        let snapshot = QString::from(crate::app::with(|api| api.sources_json()));
        if self.snapshot() != &snapshot {
            let next = self.revision().wrapping_add(1);
            self.as_mut().set_snapshot(snapshot);
            self.set_revision(next);
        }
    }
    pub fn art(&self, plugin: &QString, image: &QString, _rev: i32) -> QUrl {
        let path = crate::app::with(|api| api.native_image(&plugin.to_string(), &image.to_string()));
        if path.is_empty() { QUrl::default() } else { QUrl::from_local_file(&QString::from(path)) }
    }
    pub fn track_art(&self, id: i64, _rev: i32) -> QUrl {
        let path = crate::app::with(|api| api.source_track_artwork(id));
        if path.is_empty() { QUrl::default() } else { QUrl::from_local_file(&QString::from(path)) }
    }
    pub fn artist_key(&self, id: i64, path: &QString) -> QString { QString::from(crate::app::with(|api| api.source_artist_key(id, &path.to_string()).unwrap_or_default())) }
    pub fn track_artist(&self, path: &QString, credit: &QString) -> QString { QString::from(crate::app::with(|api| api.source_track_artist(&path.to_string(), &credit.to_string(), 0).unwrap_or_default())) }
    pub fn credit_document(&self, id: i64, path: &QString, _rev: i32) -> QString { QString::from(crate::app::with(|api| api.source_credit_document(id, &path.to_string()))) }
    pub fn artist_link(&self, id: i64, name: &QString) -> QString { QString::from(crate::app::with(|api| api.album_artist_link(id, &name.to_string()))) }
    pub fn reference_card(&self, plugin: &QString, reference: &QString) -> i64 { crate::app::with(|api| api.native_reference_card(&plugin.to_string(), &reference.to_string())) }
    pub fn card(&self, id: i64, _rev: i32) -> QString { QString::from(crate::app::with(|api| api.native_card_summary(id))) }
    pub fn card_header(&self, id: i64, _rev: i32) -> QString { QString::from(crate::app::with(|api| api.native_card_header(id))) }
    pub fn card_page(&self, id: i64, _rev: i32) -> QString { QString::from(crate::app::with(|api| api.native_card_info(id))) }
    pub fn favorite_pending(&self, plugin: &QString, reference: &QString, _rev: i32) -> bool {
        crate::app::with(|api| api.source_favorite_pending(&plugin.to_string(), &reference.to_string()))
    }
    pub fn art_colors(&self, id: i64, _rev: i32) -> QString { QString::from(crate::app::with(|api| api.native_card_art_colors(id))) }
    pub fn track_libraries(&self, _rev: i32) -> QString { QString::from(crate::app::with(|api| api.track_libraries())) }
    pub fn home_libraries(&self, _rev: i32) -> QString { QString::from(crate::app::with(|api| api.home_libraries())) }
    pub fn album_libraries(&self, _rev: i32) -> QString { QString::from(crate::app::with(|api| api.album_libraries())) }
    pub fn page(&self, key: &QString, _rev: i32) -> QString { QString::from(crate::app::with(|api| api.source_page(&key.to_string()))) }
    pub fn network(&self, name: &QString, _rev: i32) -> QString { QString::from(crate::app::with(|api| api.artist_network(&name.to_string()))) }
    pub fn network_allowed(&self, _name: &QString, _rev: i32) -> bool { crate::app::with(|api| api.artist_network_allowed()) }
    pub fn scene(&self, _rev: i32) -> QString { QString::from(crate::app::with(|api| api.artist_scene_json())) }
    pub fn scene_open(self: Pin<&mut Self>, name: &QString, include_sources: bool) {
        crate::app::with(|api| api.artist_scene_open(&name.to_string(), include_sources));
    }
    pub fn scene_more(self: Pin<&mut Self>) { crate::app::with(|api| api.artist_scene_more()); }
    pub fn scene_retry(self: Pin<&mut Self>) { crate::app::with(|api| api.artist_scene_retry()); }
    pub fn scene_close(self: Pin<&mut Self>) { crate::app::with(|api| api.artist_scene_close()); }
    pub fn command(mut self: Pin<&mut Self>, action: &QString, id: &QString, text: &QString) {
        crate::app::with(|api| api.sources_command(&action.to_string(), &id.to_string(), &text.to_string()));
        self.as_mut().refresh();
    }
}
