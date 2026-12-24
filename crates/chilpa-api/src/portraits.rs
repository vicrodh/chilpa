//! What the pictures of people borrow from the application: its network and
//! policy, its picture cache and what its library knows. Finding them is
//! `chilpa-portraits` and `chilpa-backdrops`.
pub(crate) mod backdrops;
use chilpa_portraits::{Host, Portraits};
pub use chilpa_portraits::{PortraitImage, PortraitRequest};
use std::sync::OnceLock;

fn allowed() -> bool {
    let policy = chilpa_core::network::current();
    !policy.offline && policy.musicbrainz
}

struct Lent;
impl Host for Lent {
    fn allowed(&self) -> bool { allowed() }
    fn http(&self) -> Box<dyn chilpa_meta::Http> { Box::new(crate::metadata::worker::Network::new()) }
    fn kept(&self, address: &str) -> Option<String> { crate::pictures::kept(address) }
    fn keep(&self, address: &str, domains: &[String]) -> Option<String> { crate::pictures::keep_approved(address, domains) }
    fn index(&self) -> std::path::PathBuf { chilpa_core::artwork_cache().join("portrait-index.json") }
}

/// The portrait of an artist; `done` gets it off the caller's thread.
/// Dropping the request cancels it.
pub fn request_artist_portrait(name: &str, id: &str, done: impl FnOnce(PortraitImage) + Send + 'static) -> Option<PortraitRequest> {
    static PORTRAITS: OnceLock<Portraits> = OnceLock::new();
    PORTRAITS.get_or_init(|| Portraits::new(Box::new(Lent))).request(name, id, done)
}
