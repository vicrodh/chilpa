//! My servers in Settings: adding, editing and removing one, and deleting
//! its media. The work is the facade's (`chilpa_api` `server_setup_json`
//! and the `setup_*` steps); this crate is the surface.

pub(crate) use chilpa_qt_kit::app;
pub mod bridge {
    pub mod servers;
}
