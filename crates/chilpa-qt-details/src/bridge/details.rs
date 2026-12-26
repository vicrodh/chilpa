//! What the panel keeps: whether it is open and how the height is shared
//! with the panels beside it, for the next time; which panel was asked for
//! by its title, for this one.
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
        #[qproperty(bool, open, READ, WRITE = turn, NOTIFY)]
        /// Shares of the height in thousandths, zero until a divider is
        /// moved: the panel above this one when two are open, and the first
        /// and the second when the three are.
        #[qproperty(i32, beside, READ, NOTIFY)]
        #[qproperty(i32, first, READ, NOTIFY)]
        #[qproperty(i32, second, READ, NOTIFY)]
        /// The panel that stays whole when the height cannot hold them all:
        /// "queue", "lyrics" or "details", empty until one is asked for.
        #[qproperty(QString, front)]
        /// The record the page on screen shows, zero while it is read: its
        /// edition or copy may be another than the one the page was asked for.
        #[qproperty(i64, shown)]
        type Details = super::DetailsRust;

        #[cxx_name = "setOpen"]
        fn turn(self: Pin<&mut Details>, on: bool);
        /// Opens it whole, whatever has to fold.
        #[qinvokable]
        fn show(self: Pin<&mut Details>);
        /// Keeps a share by its name: "beside", "first" or "second".
        #[qinvokable]
        fn share(self: Pin<&mut Details>, name: &QString, value: i32);
    }

    impl cxx_qt::Initialize for Details {}
}

use chilpa_qt_kit::app;
use cxx_qt::CxxQtType as _;
use cxx_qt_lib::QString;
use std::pin::Pin;

const OPEN: &str = "ui.details.open";

#[derive(Default)]
pub struct DetailsRust {
    open: bool,
    beside: i32,
    first: i32,
    second: i32,
    front: QString,
    shown: i64,
}

/// A share is a part of the height, never all of it.
fn share(value: i32) -> i32 { value.clamp(1, 999) }

fn key(name: &str) -> String { format!("ui.details.{name}") }

impl qobject::Details {
    pub fn turn(mut self: Pin<&mut Self>, on: bool) {
        if on == self.rust().open { return; }
        self.as_mut().rust_mut().open = on;
        app::with(|api| api.remember_preference(OPEN, if on { "true" } else { "false" }));
        // The next time it opens, it is the one that folds again.
        if !on { self.as_mut().set_front(QString::default()); }
        self.open_changed();
    }

    pub fn show(mut self: Pin<&mut Self>) {
        self.as_mut().set_front(QString::from("details"));
        self.turn(true);
    }

    pub fn share(mut self: Pin<&mut Self>, name: &QString, value: i32) {
        let (name, value) = (name.to_string(), share(value));
        {
            let mut state = self.as_mut().rust_mut();
            match name.as_str() {
                "beside" => state.beside = value,
                "first" => state.first = value,
                "second" => state.second = value,
                _ => return,
            }
        }
        app::with(|api| api.remember_preference(&key(&name), &value.to_string()));
        match name.as_str() {
            "beside" => self.beside_changed(),
            "first" => self.first_changed(),
            _ => self.second_changed(),
        }
    }
}

impl cxx_qt::Initialize for qobject::Details {
    fn initialize(mut self: Pin<&mut Self>) {
        let (open, [beside, first, second]) = app::with(|api| {
            let kept = ["beside", "first", "second"].map(|name| api.preference(&key(name)).and_then(|value| value.parse().ok()).map_or(0, share));
            (api.preference(OPEN).as_deref() == Some("true"), kept)
        });
        let mut state = self.as_mut().rust_mut();
        (state.open, state.beside, state.first, state.second) = (open, beside, first, second);
    }
}
