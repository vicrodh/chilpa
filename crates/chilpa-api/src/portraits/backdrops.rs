//! What the pictures behind a person's page borrow from the application:
//! its network and policy, its picture folder and what its library knows.
use crate::Chilpa;
use chilpa_backdrops::{Backdrops, Host};
pub use chilpa_backdrops::Request as BackdropRequest;
use std::{path::PathBuf, sync::OnceLock};

/// The toggle under Appearance. On until it is turned off.
pub(crate) const SHOWN: &str = "appearance.artistBackgrounds";

struct Lent;
impl Host for Lent {
    fn allowed(&self) -> bool {
        let policy = chilpa_core::network::current();
        !policy.offline && policy.proxy
    }
    fn identifies(&self) -> bool { super::allowed() }
    fn known(&self, name: &str) -> Option<String> {
        let library = chilpa_library::Library::open_existing(&chilpa_library::Library::default_path()).ok()?;
        library.person_mbid(name).ok().flatten()
    }
    fn found(&self, name: &str) -> Option<String> { super::portraits().identity(name).or_else(|| super::composers::found().identity(name)) }
    fn http(&self) -> Box<dyn chilpa_meta::Http> { Box::new(crate::metadata::worker::Network::new()) }
    fn kept(&self, address: &str) -> Option<String> { crate::pictures::kept_for_good(crate::pictures::BACKDROPS, address) }
    fn keep(&self, address: &str) -> Option<String> { crate::pictures::keep_backdrop(address, &["fanart.tv".into()]) }
    fn records(&self, name: &str) -> Vec<String> { super::records(name) }
    fn index(&self) -> PathBuf { crate::pictures::for_good(crate::pictures::BACKDROPS).join("index.json") }
    fn before(&self) -> Option<PathBuf> { Some(chilpa_core::artwork_cache().join("backdrop-index.json")) }
}

/// The picture behind the page of `name`, which is of the library when `own`
/// says so; `done` gets its path on disk, off
/// the caller's thread. Dropping the request cancels it.
pub fn request_backdrop(name: &str, id: &str, own: bool, done: impl FnOnce(String) + Send + 'static) -> Option<BackdropRequest> {
    static BACKDROPS: OnceLock<Backdrops> = OnceLock::new();
    BACKDROPS.get_or_init(|| Backdrops::new(Box::new(Lent))).request(name, id, own, done)
}

impl Chilpa {
    pub(crate) fn backdrops_setting(&mut self, key: &str, value: &str) -> bool {
        if key != SHOWN || !matches!(value, "true" | "false") { return false; }
        self.remember_preference(key, value);
        true
    }
}
