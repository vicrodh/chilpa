//! The sources the shown lyrics can be taken from.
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
        type LyricsSources = super::LyricsSourcesRust;
        /// Asks every source for the lyrics shown at that revision.
        #[qinvokable]
        fn look(self: &LyricsSources, revision: &QString) -> bool;
        /// The sources found so far, and whether some are still to answer.
        #[qinvokable]
        fn found(self: &LyricsSources) -> QString;
        /// Shows the lyrics one of them has.
        #[qinvokable]
        fn choose(self: &LyricsSources, revision: &QString, source: &QString) -> bool;
    }
}
use chilpa_qt_kit::app;
use cxx_qt_lib::QString;

#[derive(Default)]
pub struct LyricsSourcesRust;

impl qobject::LyricsSources {
    pub fn look(&self, revision: &QString) -> bool {
        app::with(|api| api.look_for_lyrics_sources(&revision.to_string()))
    }
    pub fn found(&self) -> QString {
        QString::from(&app::with(|api| api.lyrics_sources_json()))
    }
    pub fn choose(&self, revision: &QString, source: &QString) -> bool {
        app::with(|api| api.choose_lyrics_source(&revision.to_string(), &source.to_string()))
    }
}
