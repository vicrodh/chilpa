//! One video cover as QML drives it: opened for a record, held while the
//! window is not in use, closed when it is not seen. Each picture arrives as
//! a signal, in the window's thread, one at a time.
#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        type FilmFrames = super::FilmFramesRust;

        /// Looks for the video beside a record's files and plays it on
        /// `card`. Whatever was open is closed. `false` when its threads are
        /// all held by a disk that does not answer: ask later.
        #[qinvokable]
        fn open(self: Pin<&mut FilmFrames>, album: i32, card: &QString) -> bool;
        #[qinvokable]
        fn close(self: Pin<&mut FilmFrames>);
        /// Holds the picture that is shown, or goes on from it.
        #[qinvokable]
        fn hold(self: Pin<&mut FilmFrames>, held: bool);
        /// The picture that arrived was drawn: the next one may come.
        #[qinvokable]
        fn taken(self: &FilmFrames);

        /// A picture to draw. `memory` is only good until this returns.
        #[qsignal]
        fn arrived(self: Pin<&mut FilmFrames>, memory: i32, shape: QList_i32, modern: bool, full: bool);
        /// There is nothing to show, or no more of it.
        #[qsignal]
        fn ended(self: Pin<&mut FilmFrames>);
    }

    impl cxx_qt::Threading for FilmFrames {}
}

use chilpa_api::MovingFilm;
use chilpa_qt_kit::app;
use cxx_qt::{CxxQtType as _, Threading as _};
use cxx_qt_lib::{QList, QString};
use std::pin::Pin;

#[derive(Default)]
pub struct FilmFramesRust {
    film: Option<MovingFilm>,
    held: bool,
    /// Which opening a picture is of: one of an earlier opening may still be
    /// on its way when the next begins.
    turn: u64,
}

impl qobject::FilmFrames {
    pub fn open(mut self: Pin<&mut Self>, album: i32, card: &QString) -> bool {
        self.as_mut().close();
        let Some(cover) = app::with(|api| api.moving_film(album.into())) else {
            self.ended();
            return true;
        };
        let (thread, turn) = (self.qt_thread(), self.turn);
        let film = cover.play(card.to_string().into(), move |picture| {
            // An error means that the window closed it meanwhile.
            let _ = thread.queue(move |mut frames| {
                if frames.turn != turn {
                    return;
                }
                let Some(picture) = picture else {
                    frames.as_mut().ended();
                    return;
                };
                let mut shape = QList::<i32>::default();
                for number in picture.shape() {
                    shape.append(number);
                }
                frames.as_mut().arrived(picture.memory(), shape, picture.modern(), picture.full());
            });
        });
        if let Some(film) = &film {
            film.pause(self.held);
        }
        let opened = film.is_some();
        self.rust_mut().film = film;
        opened
    }

    pub fn close(mut self: Pin<&mut Self>) {
        let mut own = self.as_mut().rust_mut();
        own.turn += 1;
        own.film = None;
    }

    pub fn hold(mut self: Pin<&mut Self>, held: bool) {
        self.as_mut().rust_mut().held = held;
        if let Some(film) = &self.film {
            film.pause(held);
        }
    }

    pub fn taken(&self) {
        if let Some(film) = &self.film {
            film.taken();
        }
    }
}
