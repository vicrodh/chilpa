//! That a preference changed, said to whoever shows it.
//!
//! A setting a feature takes in the facade (frontend ADR-0015) is written
//! without the window's bridge knowing its name, so nothing on this side
//! can tell the feature's own objects to read it again. This says only
//! "something changed": each one reads its own keys back on the edge of
//! `rev`. A control that moves a value live before it is kept, like a
//! slider, says what it is showing in `previewKey` and `previewValue`, and
//! clears them when the value is kept.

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
        /// Bumped every time a preference is kept.
        #[qproperty(i32, rev)]
        /// The preference a control is moving live, and the value it shows;
        /// empty when none is.
        #[qproperty(QString, preview_key)]
        #[qproperty(QString, preview_value)]
        /// Whether the playing row's mark is the moving bars.
        #[qproperty(bool, animated_indicator)]
        /// Composers are separate from performing and featured artists.
        #[qproperty(bool, track_composers)]
        /// Whether star ratings show anywhere: off, every surface leaves
        /// them out.
        #[qproperty(bool, ratings)]
        /// The sidebar's destinations: ids in order, "-" on one that is off.
        #[qproperty(QString, sidebar)]
        /// The sidebar lists the playlists.
        #[qproperty(bool, playlists_in_sidebar)]
        /// And the collections with them.
        #[qproperty(bool, collections_in_sidebar)]
        /// Collections is there: it never changes while Chilpa runs.
        #[qproperty(bool, collections_on)]
        /// Moods is on. It is turned on and off while Chilpa runs.
        #[qproperty(bool, moods_on)]
        /// Protect my library is on: what writes files or servers is greyed out.
        #[qproperty(bool, protect_library)]
        /// While it is on, metadata may still go to sidecars.
        #[qproperty(bool, protected_sidecars)]
        type Prefs = super::PrefsRust;

        /// A control shows `value` for `key` before keeping it. Empty
        /// arguments end the preview.
        #[qinvokable]
        fn preview(self: Pin<&mut Prefs>, key: &QString, value: &QString);
    }

    impl cxx_qt::Threading for Prefs {}
    impl cxx_qt::Initialize for Prefs {}
}

use cxx_qt::Threading as _;
use cxx_qt_lib::QString;
use std::pin::Pin;

#[derive(Default)]
pub struct PrefsRust {
    rev: i32,
    preview_key: QString,
    preview_value: QString,
    animated_indicator: bool,
    track_composers: bool,
    ratings: bool,
    sidebar: QString,
    playlists_in_sidebar: bool,
    collections_in_sidebar: bool,
    collections_on: bool,
    moods_on: bool,
    protect_library: bool,
    protected_sidecars: bool,
}

impl qobject::Prefs {
    pub fn preview(mut self: Pin<&mut Self>, key: &QString, value: &QString) {
        self.as_mut().set_preview_key(key.clone());
        self.as_mut().set_preview_value(value.clone());
    }
}

impl cxx_qt::Initialize for qobject::Prefs {
    fn initialize(mut self: Pin<&mut Self>) {
        let animated = crate::app::with(|api| api.play_indicator_animated());
        self.as_mut().set_animated_indicator(animated);
        self.as_mut().set_track_composers(crate::app::with(|api| api.track_composers_shown()));
        self.as_mut().set_ratings(crate::app::with(|api| api.ratings_shown()));
        self.as_mut().set_playlists_in_sidebar(crate::app::with(|api| api.playlists_in_sidebar()));
        self.as_mut().set_collections_in_sidebar(crate::app::with(|api| api.collections_in_sidebar()));
        self.as_mut().set_collections_on(crate::app::with(|api| api.collections_on()));
        self.as_mut().set_moods_on(crate::app::with(|api| api.moods_on()));
        self.as_mut().set_sidebar(QString::from(crate::app::with(|api| api.sidebar_layout()).as_str()));
        self.as_mut().set_protect_library(crate::app::with(|api| api.library_protected()));
        self.as_mut().set_protected_sidecars(crate::app::with(|api| api.protected_sidecars()));
        let thread = self.qt_thread();
        THREAD.with(|slot| *slot.borrow_mut() = Some(thread));
    }
}

thread_local! {
    static THREAD: std::cell::RefCell<Option<cxx_qt::CxxQtThread<qobject::Prefs>>> = const { std::cell::RefCell::new(None) };
}

/// A preference was kept. Dropped before the window is up, when nobody is
/// showing anything yet.
pub fn changed() {
    THREAD.with(|slot| {
        if let Some(thread) = slot.borrow().as_ref() {
            let _ = thread.queue(|mut prefs| {
                let next = prefs.rev().wrapping_add(1);
                prefs.as_mut().set_rev(next);
                let animated = crate::app::with(|api| api.play_indicator_animated());
                prefs.as_mut().set_animated_indicator(animated);
                prefs.as_mut().set_track_composers(crate::app::with(|api| api.track_composers_shown()));
                prefs.as_mut().set_ratings(crate::app::with(|api| api.ratings_shown()));
                prefs.as_mut().set_playlists_in_sidebar(crate::app::with(|api| api.playlists_in_sidebar()));
                prefs.as_mut().set_moods_on(crate::app::with(|api| api.moods_on()));
                prefs.as_mut().set_collections_in_sidebar(crate::app::with(|api| api.collections_in_sidebar()));
                prefs.as_mut().set_sidebar(QString::from(crate::app::with(|api| api.sidebar_layout()).as_str()));
                prefs.as_mut().set_protect_library(crate::app::with(|api| api.library_protected()));
                prefs.as_mut().set_protected_sidecars(crate::app::with(|api| api.protected_sidecars()));
            });
        }
    });
}

thread_local! {
    static SEEN: std::cell::Cell<Option<(bool, bool)>> = const { std::cell::Cell::new(None) };
}

/// Called by the window's tick: Moods and infinite play are also turned on
/// and off by what goes on in Chilpa, and whoever shows them reads again.
pub fn publish() {
    let now = crate::app::with(|api| (api.moods_on(), api.infinite()));
    if SEEN.replace(Some(now)).is_some_and(|seen| seen != now) { changed(); }
}
