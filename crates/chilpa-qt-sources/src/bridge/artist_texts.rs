//! The biography the listener keeps for an artist, as the artist's page
//! reads and writes it, and the search for one.
#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" { include!("cxx-qt-lib/qstring.h"); type QString = cxx_qt_lib::QString; }
    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(i32, rev)]
        /// The search on screen: "looking", "found", "missing", "silent" or
        /// "off"; empty without one.
        #[qproperty(QString, search)]
        #[qproperty(QString, found)]
        #[qproperty(QString, address)]
        type ArtistTexts = super::ArtistTextsRust;
        /// `{"text", "source", "url"}`, or empty when the network's is shown.
        #[qinvokable]
        fn kept(self: &ArtistTexts, name: &QString, rev: i32) -> QString;
        #[qinvokable]
        fn keep(self: Pin<&mut ArtistTexts>, name: &QString, text: &QString, source: &QString, url: &QString) -> bool;
        #[qinvokable]
        fn forget(self: Pin<&mut ArtistTexts>, name: &QString) -> bool;
        #[qinvokable]
        fn look(self: Pin<&mut ArtistTexts>, name: &QString);
        #[qinvokable]
        fn cancel(self: Pin<&mut ArtistTexts>);
    }
    impl cxx_qt::Threading for ArtistTexts {}
}
use chilpa_api::BiographyAnswer;
use cxx_qt::{CxxQtType as _, Threading as _};
use cxx_qt_lib::QString;
use std::pin::Pin;

#[derive(Default)]
pub struct ArtistTextsRust {
    rev: i32, search: QString, found: QString, address: QString,
    request: Option<chilpa_api::BiographyRequest>,
    /// Which search an answer belongs to.
    turn: u64,
}

impl qobject::ArtistTexts {
    pub fn kept(&self, name: &QString, _rev: i32) -> QString {
        let kept = crate::app::with(|api| api.written_biography(&name.to_string()));
        kept.map(|(text, source, url)| QString::from(serde_json::json!({"text": text, "source": source, "url": url}).to_string())).unwrap_or_default()
    }
    pub fn keep(mut self: Pin<&mut Self>, name: &QString, text: &QString, source: &QString, url: &QString) -> bool {
        let kept = crate::app::with(|api| api.write_biography(&name.to_string(), &text.to_string(), &source.to_string(), &url.to_string()));
        let rev = self.rev().wrapping_add(1);
        self.as_mut().set_rev(rev);
        kept
    }
    pub fn forget(mut self: Pin<&mut Self>, name: &QString) -> bool {
        let kept = crate::app::with(|api| api.forget_biography(&name.to_string()));
        let rev = self.rev().wrapping_add(1);
        self.as_mut().set_rev(rev);
        kept
    }
    pub fn cancel(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().turn += 1;
        self.as_mut().rust_mut().request = None;
        self.as_mut().set_found(QString::default());
        self.as_mut().set_address(QString::default());
        self.set_search(QString::default());
    }
    pub fn look(mut self: Pin<&mut Self>, name: &QString) {
        self.as_mut().cancel();
        self.as_mut().set_search(QString::from("looking"));
        let (turn, thread) = (self.rust().turn, self.qt_thread());
        let request = crate::app::with(|api| api.look_for_biography(&name.to_string(), move |answer| {
            let _ = thread.queue(move |mut texts| {
                if texts.rust().turn != turn { return; }
                let search = match answer {
                    BiographyAnswer::Found { text, url } => {
                        texts.as_mut().set_address(QString::from(url));
                        texts.as_mut().set_found(QString::from(text));
                        "found"
                    }
                    BiographyAnswer::Missing => "missing",
                    BiographyAnswer::Silent => "silent",
                    BiographyAnswer::Off => "off",
                };
                texts.set_search(QString::from(search));
            });
        }));
        self.as_mut().rust_mut().request = Some(request);
    }
}
