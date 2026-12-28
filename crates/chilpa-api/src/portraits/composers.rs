//! The pictures of composers, which are kept for good: what is found stays
//! with the listener's data, and only who has none is asked for again.
use super::{Host, Lent, PortraitImage, Portraits};
use chilpa_meta::portrait::Portrait;
use std::{path::PathBuf, sync::OnceLock};

struct Composers;
impl Host for Composers {
    fn allowed(&self) -> bool { Lent.allowed() }
    fn proxied(&self) -> bool { Lent.proxied() }
    fn http(&self) -> Box<dyn chilpa_meta::Http> { Lent.http() }
    fn kept(&self, address: &str) -> Option<String> { crate::pictures::kept_for_good(crate::pictures::COMPOSERS, address) }
    fn keep(&self, address: &str, domains: &[String]) -> Option<String> { crate::pictures::keep_portrait_in(crate::pictures::for_good(crate::pictures::COMPOSERS), address, domains) }
    fn index(&self) -> PathBuf { crate::pictures::for_good(crate::pictures::COMPOSERS).join("index.db") }
    fn lasting(&self) -> bool { true }
    /// What was found of them as artists is not asked again.
    fn known(&self, key: &str) -> Option<Option<Portrait>> { super::portraits().known(key) }
    fn wrote(&self, name: &str) -> Vec<(String, String)> { wrote(name) }
    fn asked_anew(&self) -> fn() -> Option<Vec<String>> { names }
}

pub(crate) fn found() -> &'static Portraits {
    static COMPOSERS: OnceLock<Portraits> = OnceLock::new();
    COMPOSERS.get_or_init(|| Portraits::new(Box::new(Composers)))
}

fn read<T>(work: impl FnOnce(&chilpa_library::Library) -> rusqlite::Result<T>) -> Option<T> {
    chilpa_library::Library::open_read_only(&chilpa_library::Library::default_path()).and_then(|library| work(&library)).ok()
}

/// Tracks of a composer, which say who they are when their name does not.
pub(super) fn wrote(name: &str) -> Vec<(String, String)> { read(|library| library.tracks_written_by(name, 2)).unwrap_or_default() }

/// Everybody that new way of looking can find.
pub(super) fn names() -> Option<Vec<String>> { read(|library| library.composers_without_picture()) }

/// Keeps for good the picture just found of somebody, if they are a composer.
pub(super) fn settle(name: &str, image: &PortraitImage) {
    if read(|library| library.is_composer(name)).unwrap_or(false) { found().remember(name, &image.info); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_of_a_composer_outlives_the_cache_it_was_found_in() {
        if !crate::test_support::in_own_profile("portraits::composers::tests::a_picture_of_a_composer_outlives_the_cache_it_was_found_in") { return; }
        let api = &mut crate::Chilpa::new();
        api.library().unwrap().connection().execute("INSERT INTO composers(id, name) VALUES (1, 'Bach')", []).unwrap();
        let cache = chilpa_core::artwork_cache().join(crate::pictures::PORTRAITS);
        for name in ["Bach", "Singer"] {
            let address = format!("https://upload.wikimedia.org/{name}.jpg");
            let cached = crate::pictures::store_in(cache.clone(), &address, "jpg", name.as_bytes()).unwrap();
            settle(name, &PortraitImage { path: cached, info: Portrait { image: address, ..Default::default() }, ..Default::default() });
        }
        std::fs::remove_dir_all(&cache).unwrap();
        let kept = found().held("bach", "").expect("kept for good");
        assert_eq!(std::fs::read(&kept.path).unwrap(), b"Bach");
        assert!(PathBuf::from(&kept.path).starts_with(chilpa_dirs::data()));
        assert!(found().held("Singer", "").is_none(), "only composers");
        assert!(found().held("Bach", "ca891d65-d9b0-4258-89f7-e6ba29d83767").is_none(), "somebody else of that name");
    }
}
