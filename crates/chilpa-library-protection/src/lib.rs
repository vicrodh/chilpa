//! Protect my library (Settings > Library): one switch, off by default,
//! that keeps Chilpa from changing the music files and the servers, so an
//! accident cannot.
//!
//! On, every place that writes a file's tags or artwork, deletes from a
//! server, changes a server's playlist or syncs into a library folder
//! refuses, and the window greys those actions out. Hearts, stars and
//! their sync, adding sources and folders, Chilpa's own playlists and the
//! caches are untouched. Its child lets metadata edits go to sidecars: a
//! `.chilpa.json` beside the music, or Chilpa's own copy for a record on a
//! server. With sidecars not allowed, a third switch leaves the sidecars
//! already written unread.

pub const ENABLED: &str = "library.protect";
pub const SIDECARS: &str = "library.protect.sidecars";
pub const IGNORE: &str = "library.protect.ignoreSidecars";

const REFUSED: &str = chilpa_i18n::mark("Protect my library is on. Turn it off in Settings > Library to change your files or servers.");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Protection {
    pub on: bool,
    /// Sidecars are allowed while it is on.
    pub sidecars: bool,
    /// The sidecars already written are left unread while they are not
    /// allowed.
    pub ignore: bool,
}

impl Protection {
    /// As kept, read from the preferences so a worker answers as the
    /// window does.
    pub fn kept() -> Self {
        let window = chilpa_core::settings::load().window;
        let on = |key: &str| window.get(key).is_some_and(|value| value == "true");
        Protection { on: on(ENABLED), sidecars: on(SIDECARS), ignore: on(IGNORE) }
    }

    /// Whether the sidecars on disk are left unread now.
    pub fn ignores_sidecars(self) -> bool {
        self.on && !self.sidecars && self.ignore
    }

    /// Why a write to a file or a server is refused; empty when it is not.
    pub fn writes_refused(self) -> String {
        if self.on { chilpa_i18n::t(REFUSED) } else { String::new() }
    }

    /// Why a sidecar is refused; empty when it is not.
    pub fn sidecar_refused(self) -> String {
        if self.on && !self.sidecars { chilpa_i18n::t(REFUSED) } else { String::new() }
    }
}
