//! What the logos of record labels borrow from the application. They are
//! looked for on the terms of the portraits, with an index of their own.
use super::Lent;
use chilpa_portraits::{Answer, Host, Portraits, Search};
use std::{path::PathBuf, sync::OnceLock};

struct Labels;
impl Host for Labels {
    fn allowed(&self) -> bool { Lent.allowed() }
    fn proxied(&self) -> bool { Lent.proxied() }
    fn http(&self) -> Box<dyn chilpa_meta::Http> { Lent.http() }
    fn kept(&self, address: &str) -> Option<String> { Lent.kept(address) }
    fn keep(&self, address: &str, domains: &[String]) -> Option<String> { crate::pictures::keep_logo(address, domains) }
    fn index(&self) -> PathBuf { chilpa_core::artwork_cache().join("label-index.db") }
    fn find(&self, search: &Search) -> (Option<chilpa_meta::portrait::Portrait>, Answer) {
        chilpa_label_logos::find(search, &|| {
            chilpa_library::Library::open_read_only(&chilpa_library::Library::default_path())
                .and_then(|library| library.records_of_label(search.name, 2)).unwrap_or_default()
        })
    }
}

/// The logo of a record label; `done` gets it off the caller's thread.
/// Dropping the request cancels it.
pub fn request_label_logo(name: &str, done: impl FnOnce(super::PortraitImage) + Send + 'static) -> Option<super::PortraitRequest> {
    static LOGOS: OnceLock<Portraits> = OnceLock::new();
    LOGOS.get_or_init(|| Portraits::new(Box::new(Labels))).request(name, "", false, done)
}
