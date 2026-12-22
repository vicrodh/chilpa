//! Which track the player's heart is about. The heart itself reads the
//! marks every surface shares; this only turns what plays into its id, once
//! per track, so a heart on screen asks the library nothing while it plays.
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
        /// The id of what plays as the marks take it, "0" for none.
        #[qproperty(QString, key)]
        type PlayingMark = super::PlayingMarkRust;
        /// What plays changed, or a list that may know it arrived.
        #[qinvokable]
        fn refresh(self: Pin<&mut PlayingMark>);
    }
    impl cxx_qt::Initialize for PlayingMark {}
}
use chilpa_qt_kit::app;
use cxx_qt_lib::QString;
use std::pin::Pin;

#[derive(Default)]
pub struct PlayingMarkRust {
    key: QString,
}

impl qobject::PlayingMark {
    pub fn refresh(self: Pin<&mut Self>) {
        let id = app::with(|api| api.playing_track_id());
        self.set_key(QString::from(&id.to_string()));
    }
}

impl cxx_qt::Initialize for qobject::PlayingMark {
    fn initialize(self: Pin<&mut Self>) {
        self.refresh();
    }
}
