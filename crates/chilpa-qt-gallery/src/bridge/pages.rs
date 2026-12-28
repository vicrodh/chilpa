//! Which pages the Gallery shows besides its own: one per shell crate that
//! brings pieces of its own. A crate that joins adds its page here.
//!
//! cxx-qt builds a QML module only around at least one type, and this is
//! the Gallery's.
#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }
    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type GalleryPages = super::GalleryPagesRust;
        /// Where each crate's page is, in the binary's resources.
        #[qinvokable]
        fn pages(self: &GalleryPages) -> QStringList;
    }
}
use cxx_qt_lib::{QList, QString, QStringList};

/// The module of each crate that has a page, and the page's file.
const PAGES: [(&str, &str); 37] = [
    ("dsp", "GalleryDsp"),
    ("metadata", "GalleryMetadata"),
    ("sources", "GalleryPlugins"),
    ("sources", "GalleryDisplay"),
    ("controls", "GalleryControls"),
    ("queues", "GalleryQueues"),
    ("lyrics", "GalleryLyrics"),
    ("ambient", "GalleryAmbient"),
    ("mini", "GalleryMini"),
    ("immersive", "GalleryImmersive"),
    ("waveform", "GalleryWaveform"),
    ("drag", "GalleryDrag"),
    ("player", "GalleryPlayer"),
    ("artwork", "GalleryArtwork"),
    ("about", "GalleryAbout"),
    ("stats", "GalleryStats"),
    ("graphics", "GalleryGraphics"),
    ("link", "GalleryLink"),
    ("query", "GalleryQuery"),
    ("playlists", "GalleryPlaylists"),
    ("wizard", "GalleryWizard"),
    ("themes", "GalleryThemes"),
    ("devices", "GalleryDevices"),
    ("offline", "GalleryOffline"),
    ("server/playback", "GalleryServerPlayback"),
    ("servers", "GalleryServers"),
    ("tags", "GalleryTags"),
    ("slop/lists", "GallerySlopLists"),
    ("blacklist", "GalleryBlacklist"),
    ("smart/lists", "GallerySmartLists"),
    ("mixtapes", "GalleryMixtapes"),
    ("repertoire", "GalleryRepertoire"),
    ("details", "GalleryDetails"),
    ("backdrops", "GalleryBackdrops"),
    ("cover/maker", "GalleryCoverMaker"),
    ("motion/covers", "GalleryMovingCovers"),
    ("sonic", "GalleryMoods"),
];

#[derive(Default)]
pub struct GalleryPagesRust;

impl qobject::GalleryPages {
    pub fn pages(&self) -> QStringList {
        let mut pages = QList::<QString>::default();
        for (module, page) in PAGES {
            pages.append(QString::from(&format!("qrc:/qt/qml/app/chilpa/{module}/qml/Gallery/{page}.qml")));
        }
        QStringList::from(&pages)
    }
}
