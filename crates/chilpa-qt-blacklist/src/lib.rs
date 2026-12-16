//! The blacklist: the artists, albums and genres the listener hid, the
//! manager that lists them, and what the artist page, the album menu, the
//! search menu and the genre pages offer to hide or show again. The work is
//! the facade's (`chilpa_api::Chilpa::blacklist_json` and its neighbours);
//! this crate draws it.

pub mod bridge {
    pub mod blacklist;
}
