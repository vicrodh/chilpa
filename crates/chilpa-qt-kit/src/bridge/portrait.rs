//! A visible image owns one cancellable metadata request. Property changes
//! coalesce in one Qt event; no network or disk I/O runs on the GUI thread.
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
        #[qproperty(QString, name)]
        #[qproperty(QString, mbid)]
        /// The name is a record label's, and the picture its logo.
        #[qproperty(bool, label)]
        /// Only a picture found before is shown: the web waits for `look`.
        #[qproperty(bool, kept_only)]
        #[qproperty(bool, active)]
        #[qproperty(QString, source)]
        #[qproperty(QString, credit)]
        #[qproperty(QString, page)]
        /// How the search the listener asked for goes: "looking", "missing",
        /// "silent" or "off"; empty without one.
        #[qproperty(QString, search)]
        type PortraitModel = super::PortraitRust;
        #[qinvokable]
        fn cancel(self: Pin<&mut PortraitModel>);
        /// Looks for the picture now, even where none was found before.
        #[qinvokable]
        fn look(self: Pin<&mut PortraitModel>);
        /// Takes the word of the last search away.
        #[qinvokable]
        fn settle(self: Pin<&mut PortraitModel>);
    }
    impl cxx_qt::Threading for PortraitModel {}
    impl cxx_qt::Initialize for PortraitModel {}
}
use cxx_qt::{CxxQtType as _, Threading as _};
use chilpa_api::PortraitReach;
use cxx_qt_lib::{QString, QUrl};
use std::pin::Pin;

#[derive(Default)]
pub struct PortraitRust {
    name:QString, mbid:QString, label:bool, kept_only:bool, active:bool, source:QString, credit:QString, page:QString, search:QString,
    scheduled:bool, request:Option<chilpa_api::PortraitRequest>,
    generation:crate::album_pages::Generation,
}
impl qobject::PortraitModel {
    pub fn cancel(mut self: Pin<&mut Self>) {
        self.as_mut().clear();
        self.set_active(false);
    }
    pub fn look(mut self: Pin<&mut Self>) {
        self.as_mut().clear();
        self.as_mut().set_search(QString::from("looking"));
        self.ask(PortraitReach::Again);
    }
    pub fn settle(self: Pin<&mut Self>) { if self.search().to_string() != "looking" { self.set_search(QString::default()); } }
    fn clear(mut self: Pin<&mut Self>) {
        self.rust().generation.next();
        self.as_mut().rust_mut().request = None;
        self.as_mut().set_source(QString::default());
        self.as_mut().set_credit(QString::default());
        self.as_mut().set_search(QString::default());
        self.set_page(QString::default());
    }
    fn schedule(mut self: Pin<&mut Self>) {
        self.as_mut().clear();
        if !*self.active() { return; }
        if self.rust().scheduled { return; }
        self.as_mut().rust_mut().scheduled = true;
        let _ = self.qt_thread().queue(|mut model| {
            model.as_mut().rust_mut().scheduled = false;
            // A search the listener asked for meanwhile already reads it.
            if model.search().is_empty() { let reach = if *model.kept_only() { PortraitReach::Kept } else { PortraitReach::Asked }; model.ask(reach); }
        });
    }
    fn ask(mut self: Pin<&mut Self>, reach: PortraitReach) {
        let again = reach == PortraitReach::Again;
        if !*self.active() || self.name().to_string().trim().is_empty() { self.set_search(QString::default()); return; }
        let ticket = self.rust().generation.next();
        let thread = self.qt_thread();
        let show = move |image: chilpa_api::PortraitImage| {
            if !ticket.current() { return; }
            let _ = thread.queue(move |mut model| {
                if !ticket.current() || !*model.active() { return; }
                if again { model.as_mut().set_search(QString::from(match image.outcome {
                    chilpa_api::PortraitOutcome::Found => "",
                    chilpa_api::PortraitOutcome::Missing => "missing",
                    chilpa_api::PortraitOutcome::Silent => "silent",
                    chilpa_api::PortraitOutcome::Off => "off",
                })); }
                if image.path.is_empty() { return; }
                model.as_mut().set_source(QString::from(QUrl::from_local_file(&QString::from(image.path)).to_string()));
                let credit = [image.info.credit,image.info.license,image.info.license_url].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
                model.as_mut().set_credit(QString::from(credit));
                model.set_page(QString::from(image.info.page));
            });
        };
        let name = self.name().to_string();
        let request = if *self.label() { chilpa_api::request_label_logo(&name, reach, show) }
            else { chilpa_api::request_artist_portrait(&name, &self.mbid().to_string(), reach, show) };
        if again && request.is_none() { self.as_mut().set_search(QString::from("silent")); }
        self.as_mut().rust_mut().request = request;
    }
}
impl cxx_qt::Initialize for qobject::PortraitModel {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().on_name_changed(|model| model.schedule()).release();
        self.as_mut().on_mbid_changed(|model| model.schedule()).release();
        self.as_mut().on_label_changed(|model| model.schedule()).release();
        self.as_mut().on_kept_only_changed(|model| model.schedule()).release();
        self.as_mut().on_active_changed(|model| model.schedule()).release();
        self.schedule();
    }
}
