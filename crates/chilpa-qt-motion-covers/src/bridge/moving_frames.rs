//! One moving cover as QML drives it: opened for a record, held while the
//! window is not in use, closed when it is not seen. Each frame arrives as a
//! signal, in the window's thread, one at a time.
#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qimage.h");
        type QImage = cxx_qt_lib::QImage;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        type MovingFrames = super::MovingFramesRust;

        /// Looks for the moving cover of a record, to be drawn `side` device
        /// pixels wide. The first time it is seen this takes seconds, in a
        /// thread of its own. Whatever was open is closed. `false` when its
        /// threads are all held by a disk that does not answer: ask later.
        #[qinvokable]
        fn open(self: Pin<&mut MovingFrames>, album: i32, side: i32) -> bool;
        #[qinvokable]
        fn close(self: Pin<&mut MovingFrames>);
        /// Holds the frame that is shown, or goes on from it.
        #[qinvokable]
        fn hold(self: Pin<&mut MovingFrames>, held: bool);
        /// The frame that arrived was drawn: the next one may come.
        #[qinvokable]
        fn taken(self: &MovingFrames);

        /// A frame to draw, or a null one when there is nothing to show.
        #[qsignal]
        fn arrived(self: Pin<&mut MovingFrames>, frame: QImage);
    }

    impl cxx_qt::Threading for MovingFrames {}
}

use chilpa_api::{MovingFrame, MovingReel};
use chilpa_qt_kit::app;
use cxx_qt::{CxxQtType as _, Threading as _};
use cxx_qt_lib::{QImage, QImageFormat};
use std::pin::Pin;

#[derive(Default)]
pub struct MovingFramesRust {
    reel: Option<MovingReel>,
    held: bool,
    /// Which opening a frame is of: one of an earlier opening may still be
    /// on its way when the next begins.
    turn: u64,
}

impl qobject::MovingFrames {
    pub fn open(mut self: Pin<&mut Self>, album: i32, side: i32) -> bool {
        self.as_mut().close();
        // Said too when there is nowhere to look: a frame of what was open
        // may still be drawn.
        let (Ok(side), Some(cover)) = (u32::try_from(side), app::with(|api| api.moving_cover(album.into()))) else {
            self.arrived(QImage::default());
            return true;
        };
        let (thread, turn) = (self.qt_thread(), self.turn);
        let reel = cover.start(side, move |frame| {
            // An error means that the window closed it meanwhile.
            let _ = thread.queue(move |mut frames| {
                if frames.turn == turn {
                    frames.as_mut().arrived(frame.map(image).unwrap_or_default());
                }
            });
        });
        match &reel {
            Some(reel) => reel.pause(self.held),
            None => self.as_mut().arrived(QImage::default()),
        }
        let opened = reel.is_some();
        self.rust_mut().reel = reel;
        opened
    }

    pub fn close(mut self: Pin<&mut Self>) {
        let mut own = self.as_mut().rust_mut();
        own.turn += 1;
        own.reel = None;
    }

    pub fn hold(mut self: Pin<&mut Self>, held: bool) {
        self.as_mut().rust_mut().held = held;
        if let Some(reel) = &self.reel {
            reel.pause(held);
        }
    }

    pub fn taken(&self) {
        if let Some(reel) = &self.reel {
            reel.taken();
        }
    }
}

fn image(frame: MovingFrame) -> QImage {
    let Ok(side) = i32::try_from(frame.side) else { return QImage::default() };
    if frame.pixels.len() as u64 != u64::from(frame.side) * u64::from(frame.side) * 4 {
        return QImage::default();
    }
    // SAFETY: four bytes for each of side by side pixels, as just checked,
    // and a line of four byte pixels needs no padding.
    unsafe { QImage::from_raw_bytes(frame.pixels, side, side, QImageFormat::Format_RGBX8888) }
}
