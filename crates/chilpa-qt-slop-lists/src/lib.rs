//! AI Lists: playlists and recommendations a model makes, from the library
//! and the sources. The work is the facade's and its plugin's
//! (`chilpa_api::Chilpa::slop_lists_json` and its neighbours); this crate
//! draws it.

pub mod bridge {
    pub mod slop_lists;
}
