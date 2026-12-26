//! The details of one record: the one looked at, else the one that plays.
//! The panel makes it when it shows and drops it when it closes, so a closed
//! panel follows nothing. The library is read on the albums' thread and a
//! source's card in memory; nothing is asked of a source or a site.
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
        /// Records by id, zero for none.
        #[qproperty(i64, looked)]
        #[qproperty(i64, playing)]
        #[qproperty(i32, content_rev)]
        #[qproperty(i32, remote_rev)]
        /// `Reader::album_details` as JSON: empty until the first answer,
        /// "{}" when neither is a record.
        #[qproperty(QString, document, READ, NOTIFY)]
        type AlbumDetails = super::AlbumDetailsRust;

        /// Asks for the address of one of the document's sites.
        #[qinvokable]
        fn visit(self: Pin<&mut AlbumDetails>, site: &QString);
        /// The address to open, after `visit`.
        #[qsignal]
        fn visited(self: Pin<&mut AlbumDetails>, url: &QString);
    }

    impl cxx_qt::Threading for AlbumDetails {}
    impl cxx_qt::Initialize for AlbumDetails {}
}

use chilpa_qt_kit::album_pages::{Generation, Ticket};
use chilpa_qt_kit::{app, worker};
use cxx_qt::{CxxQtType as _, Threading as _};
use cxx_qt_lib::{QString, QUrl};
use serde_json::{json, Value};
use std::pin::Pin;

#[derive(Default)]
pub struct AlbumDetailsRust {
    looked: i64,
    playing: i64,
    content_rev: i32,
    remote_rev: i32,
    document: QString,
    held: Value,
    pending: bool,
    /// Where the sources' cards among the two stood when they were read.
    stamps: Vec<(i32, i32)>,
    generation: Generation,
}

/// The two records in the order they are tried, each once.
fn candidates(looked: i64, playing: i64) -> Vec<i64> {
    let mut ids = vec![looked, playing];
    ids.dedup();
    ids.retain(|id| *id != 0);
    ids
}

fn stamps(ids: &[i64]) -> Vec<(i32, i32)> {
    app::with(|api| ids.iter().filter(|id| **id < 0).map(|id| api.source_entity_revision(*id)).collect())
}

/// The pictures chosen for its people, as addresses.
fn addressed(mut found: Value) -> Value {
    for person in found["people"].as_array_mut().into_iter().flatten() {
        if let Some(path) = person["portrait"].as_str().filter(|path| !path.is_empty()) {
            person["portrait"] = QUrl::from_local_file(&QString::from(path)).to_string().to_string().into();
        }
    }
    found
}

impl qobject::AlbumDetails {
    /// The two records and the revisions often move together: one read.
    fn schedule(mut self: Pin<&mut Self>) {
        self.rust().generation.next();
        if self.rust().pending { return; }
        self.as_mut().rust_mut().pending = true;
        let _ = self.qt_thread().queue(|mut model| {
            model.as_mut().rust_mut().pending = false;
            let ids = candidates(*model.looked(), *model.playing());
            model.as_mut().rust_mut().stamps = stamps(&ids);
            let ticket = model.rust().generation.next();
            model.seek(ids, ticket);
        });
    }

    /// Reads the first of `ids` that is a record.
    fn seek(self: Pin<&mut Self>, ids: Vec<i64>, ticket: Ticket) {
        let mut rest = ids.into_iter();
        while let Some(id) = rest.next() {
            let thread = self.qt_thread();
            if id < 0 {
                let Some(mut found) = app::with(|api| api.source_album_details(id)) else { continue };
                worker::submit_album(move |reader| {
                    if !ticket.current() { return; }
                    reader.finish_album_details(&mut found);
                    let _ = thread.queue(move |model| if ticket.current() { model.arrived(addressed(found)) });
                });
            } else {
                let rest: Vec<i64> = rest.collect();
                worker::submit_album(move |reader| {
                    if !ticket.current() { return; }
                    let found = reader.album_details(id).map(addressed);
                    let _ = thread.queue(move |model| {
                        if !ticket.current() { return; }
                        match found { Some(found) => model.arrived(found), None => model.seek(rest, ticket) }
                    });
                });
            }
            return;
        }
        self.arrived(json!({}));
    }

    fn arrived(mut self: Pin<&mut Self>, found: Value) {
        if self.rust().held == found { return; }
        {
            let mut state = self.as_mut().rust_mut();
            state.document = QString::from(found.to_string());
            state.held = found;
        }
        self.document_changed();
    }

    pub fn visit(self: Pin<&mut Self>, site: &QString) {
        let name = site.to_string();
        let held = &self.rust().held;
        let Some(search) = held["sites"].as_array().into_iter().flatten().find(|site| site["name"] == name.as_str())
            .and_then(|site| site["url"].as_str()).map(str::to_string) else { return };
        if name != "MusicBrainz" { return self.visited(&QString::from(search)); }
        let id = held["id"].as_i64().unwrap_or_default();
        let thread = self.qt_thread();
        worker::submit_album(move |reader| {
            let url = reader.album_release_page(id).unwrap_or(search);
            let _ = thread.queue(move |model| model.visited(&QString::from(url)));
        });
    }
}

impl cxx_qt::Initialize for qobject::AlbumDetails {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().on_looked_changed(|model| model.schedule()).release();
        self.as_mut().on_playing_changed(|model| model.schedule()).release();
        self.as_mut().on_content_rev_changed(|model| model.schedule()).release();
        self.as_mut().on_remote_rev_changed(|model| {
            // Sources move all the time; only these cards are followed.
            if model.rust().stamps != stamps(&candidates(*model.looked(), *model.playing())) { model.schedule(); }
        }).release();
        self.schedule();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_record_looked_at_goes_before_the_one_that_plays() {
        assert_eq!(candidates(4, -7), [4, -7]);
        assert_eq!(candidates(0, 9), [9]);
        assert_eq!(candidates(9, 9), [9]);
        assert!(candidates(0, 0).is_empty());
    }

    #[test]
    fn a_chosen_picture_becomes_an_address() {
        let found = addressed(json!({"people": [{"portrait": "/p/a b.png"}, {"portrait": ""}]}));
        assert_eq!((found["people"][0]["portrait"].as_str(), found["people"][1]["portrait"].as_str()), (Some("file:///p/a b.png"), Some("")));
    }
}
