//! A visible page owns one cancellable request. Property changes coalesce in
//! one Qt event; no network or disk I/O runs on the GUI thread.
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
        #[qproperty(bool, own)]
        #[qproperty(bool, active)]
        #[qproperty(QString, source)]
        type BackdropModel = super::BackdropRust;
    }
    impl cxx_qt::Threading for BackdropModel {}
    impl cxx_qt::Initialize for BackdropModel {}
}
use cxx_qt::{CxxQtType as _, Threading as _};
use cxx_qt_lib::{QString, QUrl};
use std::pin::Pin;

#[derive(Default)]
pub struct BackdropRust {
    name: QString, mbid: QString, own: bool, active: bool, source: QString,
    scheduled: bool, request: Option<chilpa_api::BackdropRequest>,
    generation: chilpa_qt_kit::album_pages::Generation,
}

impl qobject::BackdropModel {
    fn schedule(mut self: Pin<&mut Self>) {
        self.rust().generation.next();
        self.as_mut().rust_mut().request = None;
        self.as_mut().set_source(QString::default());
        if !*self.active() || self.rust().scheduled { return; }
        self.as_mut().rust_mut().scheduled = true;
        let _ = self.qt_thread().queue(|mut model| {
            model.as_mut().rust_mut().scheduled = false;
            model.read();
        });
    }
    fn read(mut self: Pin<&mut Self>) {
        if !*self.active() { return; }
        let ticket = self.rust().generation.next();
        let thread = self.qt_thread();
        let request = chilpa_api::request_backdrop(&self.name().to_string(), &self.mbid().to_string(), *self.own(), move |path| {
            if !ticket.current() { return; }
            let _ = thread.queue(move |model| {
                if !ticket.current() || !*model.active() { return; }
                model.set_source(QString::from(QUrl::from_local_file(&QString::from(path)).to_string()));
            });
        });
        self.as_mut().rust_mut().request = request;
    }
}

impl cxx_qt::Initialize for qobject::BackdropModel {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().on_name_changed(|model| model.schedule()).release();
        self.as_mut().on_mbid_changed(|model| model.schedule()).release();
        self.as_mut().on_own_changed(|model| model.schedule()).release();
        self.as_mut().on_active_changed(|model| model.schedule()).release();
        self.schedule();
    }
}
