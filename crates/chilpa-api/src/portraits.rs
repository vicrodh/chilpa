//! What the pictures of people borrow from the application: its network and
//! policy, its picture cache and what its library knows. Finding them is
//! `chilpa-portraits` and `chilpa-backdrops`; a label's logo is
//! `chilpa-label-logos`.
pub(crate) mod backdrops;
mod composers;
mod labels;
pub(crate) mod searches;
pub use backdrops::{request_backdrop, BackdropRequest};
pub use labels::request_label_logo;
use chilpa_portraits::{Host, Portraits};
pub use chilpa_portraits::{Outcome as PortraitOutcome, PortraitImage, PortraitRequest, Reach as PortraitReach};
pub(crate) use chilpa_portraits::Sweep;
use std::sync::OnceLock;

fn allowed() -> bool {
    let policy = chilpa_core::network::current();
    !policy.offline && policy.musicbrainz
}

struct Lent;
impl Host for Lent {
    fn allowed(&self) -> bool { allowed() }
    fn proxied(&self) -> bool { chilpa_core::network::current().proxy }
    fn http(&self) -> Box<dyn chilpa_meta::Http> { Box::new(crate::metadata::worker::Network::new()) }
    fn kept(&self, address: &str) -> Option<String> { crate::pictures::kept_portrait(address) }
    fn keep(&self, address: &str, domains: &[String]) -> Option<String> { crate::pictures::keep_portrait(address, domains) }
    fn held(&self, name: &str, id: &str) -> Option<PortraitImage> { composers::found().held(name, id) }
    fn settled(&self, name: &str, image: &PortraitImage) { composers::settle(name, image); }
    fn wrote(&self, name: &str) -> Vec<(String, String)> { composers::wrote(name) }
    fn records(&self, name: &str) -> Vec<String> { records(name) }
    fn index(&self) -> std::path::PathBuf { chilpa_core::artwork_cache().join("portrait-index.db") }
}

/// Titles of the listener's records of an artist, which tell them from others of that name.
pub(crate) fn records(name: &str) -> Vec<String> {
    chilpa_library::Library::open_read_only(&chilpa_library::Library::default_path())
        .and_then(|library| library.titles_of_artist(name, chilpa_meta::namesake::RECORDS)).unwrap_or_default()
}

/// The portrait of an artist; `done` gets it off the caller's thread.
/// Dropping the request cancels it.
pub fn request_artist_portrait(name: &str, id: &str, reach: PortraitReach, done: impl FnOnce(PortraitImage) + Send + 'static) -> Option<PortraitRequest> {
    portraits().request(name, id, reach, done)
}

fn portraits() -> &'static Portraits {
    static PORTRAITS: OnceLock<Portraits> = OnceLock::new();
    PORTRAITS.get_or_init(|| Portraits::new(Box::new(Lent)))
}

/// Looks for the missing portraits of the library's people, or only of
/// those in `folder`; nothing when MusicBrainz may not be asked.
pub(crate) fn sweep(folder: Option<String>) -> Option<Sweep> {
    allowed().then(|| portraits().sweep(move || {
        let library = chilpa_library::Library::open_read_only(&chilpa_library::Library::default_path());
        library.map_err(|error| error.to_string())
            .and_then(|library| library.people_without_picture(folder.as_deref()).map_err(|error| error.to_string()))
            .unwrap_or_else(|error| { eprintln!("chilpa-portraits: the library's people could not be read: {error}"); Vec::new() })
    }))
}
