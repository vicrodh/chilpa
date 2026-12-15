//! The timer that stops playback, infinite play and the A-B loop, as the
//! queue's foot, the playback options and the seek bar read them.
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
        /// What is left of the timer, ready to show. Empty while it is off.
        #[qproperty(QString, sleep_left)]
        /// 0 with no loop, 1 with a start waiting for its end, 2 looping.
        #[qproperty(i32, loop_state)]
        #[qproperty(f64, loop_start)]
        #[qproperty(f64, loop_end)]
        /// The queue goes on by itself when it runs out.
        #[qproperty(bool, infinite)]
        type Controls = super::ControlsRust;
        #[qinvokable]
        fn refresh(self: Pin<&mut Controls>);
        /// Stops playback after that many minutes; zero turns the timer off.
        #[qinvokable]
        fn sleep_in(self: Pin<&mut Controls>, minutes: i32);
        /// The start of the loop, then its end, then lets it go.
        #[qinvokable]
        fn choose_infinite(self: Pin<&mut Controls>, on: bool);
        #[qinvokable]
        fn mark_loop(self: Pin<&mut Controls>);
        #[qinvokable]
        fn clear_loop(self: Pin<&mut Controls>);
        /// Whether closing the window should hide it to the tray instead.
        #[qinvokable]
        fn closes_to_tray(self: &Controls) -> bool;
        /// Whether quitting asks first.
        #[qinvokable]
        fn confirms_quit(self: &Controls) -> bool;
        /// The question's "Don't ask again".
        #[qinvokable]
        fn stop_confirming_quit(self: &Controls);
        /// The tray's menu, in the language chosen now.
        #[qinvokable]
        fn relabel_tray(self: &Controls);
        /// Holds back the system's own Quit and asks the interface about it,
        /// on a Mac; elsewhere it does nothing.
        #[qinvokable]
        fn watch_quit(self: Pin<&mut Controls>);
        /// Volume normalization's targets for the playback options, as JSON:
        /// `value`, `values` and their `options`.
        #[qinvokable]
        fn normalize_targets(self: &Controls) -> QString;
        #[qinvokable]
        fn choose_normalize_target(self: &Controls, value: &QString) -> bool;
        /// The next quit goes through: the interface has decided.
        #[qinvokable]
        fn allow_quit(self: &Controls);
        /// The system asked to quit and the interface has not decided yet.
        #[qsignal]
        fn quit_asked(self: Pin<&mut Controls>);
    }
    impl cxx_qt::Threading for Controls {}
}
#[cfg(target_os = "macos")]
use cxx_qt::Threading;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn chilpa_install_quit_filter(swallow: extern "C" fn() -> bool);
}

/// Set once the interface has decided to quit, so the quit it then causes is
/// not held back again.
static QUIT_ALLOWED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static QUIT_THREAD: std::sync::OnceLock<cxx_qt::CxxQtThread<qobject::Controls>> = std::sync::OnceLock::new();

#[cfg(target_os = "macos")]
extern "C" fn quit_held_back() -> bool {
    if QUIT_ALLOWED.load(Ordering::SeqCst) {
        return false;
    }
    if let Some(thread) = QUIT_THREAD.get() {
        let _ = thread.queue(|controls| controls.quit_asked());
    }
    true
}
use chilpa_qt_kit::app;
use cxx_qt_lib::QString;
use std::pin::Pin;

#[derive(Default)]
pub struct ControlsRust {
    sleep_left: QString,
    loop_state: i32,
    loop_start: f64,
    loop_end: f64,
    infinite: bool,
}

impl qobject::Controls {
    pub fn refresh(mut self: Pin<&mut Self>) {
        let (left, (state, start, end), infinite) = app::with(|api| (api.sleep_left(), api.ab_state(), api.infinite()));
        self.as_mut().set_sleep_left(QString::from(&left));
        self.as_mut().set_infinite(infinite);
        self.as_mut().set_loop_state(state);
        self.as_mut().set_loop_start(start);
        self.set_loop_end(end);
    }

    pub fn sleep_in(mut self: Pin<&mut Self>, minutes: i32) {
        app::with(|api| if minutes > 0 { api.sleep_in_minutes(minutes) } else { api.set_sleep_timer(None) });
        self.as_mut().refresh();
    }

    pub fn choose_infinite(mut self: Pin<&mut Self>, on: bool) {
        app::with(|api| api.set_infinite(on));
        self.as_mut().refresh();
    }

    pub fn mark_loop(mut self: Pin<&mut Self>) {
        app::with(|api| api.ab_mark());
        self.as_mut().refresh();
    }

    pub fn clear_loop(mut self: Pin<&mut Self>) {
        app::with(|api| api.ab_clear());
        self.as_mut().refresh();
    }

    pub fn confirms_quit(&self) -> bool {
        app::with(|api| api.confirms_quit())
    }

    pub fn stop_confirming_quit(&self) {
        app::with(|api| api.stop_confirming_quit())
    }

    pub fn closes_to_tray(&self) -> bool {
        app::with(|api| api.closes_to_tray())
    }

    pub fn relabel_tray(&self) {
        app::with(|api| api.relabel_tray());
    }

    pub fn watch_quit(self: Pin<&mut Self>) {
        #[cfg(target_os = "macos")]
        if QUIT_THREAD.set(self.qt_thread()).is_ok() {
            // SAFETY: the window's thread installs it after the application exists.
            unsafe { chilpa_install_quit_filter(quit_held_back) };
        }
        #[cfg(not(target_os = "macos"))]
        let _ = self;
    }

    pub fn normalize_targets(&self) -> QString {
        QString::from(&app::with(|api| api.normalize_targets().to_string()))
    }

    pub fn choose_normalize_target(&self, value: &QString) -> bool {
        app::with(|api| api.choose_normalize_target(&value.to_string()))
    }

    pub fn allow_quit(&self) {
        QUIT_ALLOWED.store(true, Ordering::SeqCst);
    }
}
