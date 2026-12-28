//! What the logos of record labels borrow from the application. They are
//! looked for on the terms of the portraits, with an index of their own.
use super::Lent;
use chilpa_label_logos::{Choice, Chosen, Refused};
use chilpa_portraits::{Answer, Host, Portraits, Reach, Search};
use std::{path::{Path, PathBuf}, sync::OnceLock};

struct Labels;
impl Host for Labels {
    fn allowed(&self) -> bool { Lent.allowed() }
    fn proxied(&self) -> bool { Lent.proxied() }
    fn http(&self) -> Box<dyn chilpa_meta::Http> { Lent.http() }
    fn kept(&self, address: &str) -> Option<String> { crate::pictures::kept_for_good(crate::pictures::LABELS, address) }
    fn keep(&self, address: &str, domains: &[String]) -> Option<String> { crate::pictures::keep_logo(address, domains) }
    fn index(&self) -> PathBuf { crate::pictures::for_good(crate::pictures::LABELS).join("index.db") }
    fn lasting(&self) -> bool { true }
    fn known(&self, key: &str) -> Option<Option<chilpa_meta::portrait::Portrait>> {
        static BEFORE: OnceLock<Option<chilpa_portraits::Before>> = OnceLock::new();
        BEFORE.get_or_init(|| chilpa_portraits::Before::open(&chilpa_core::artwork_cache().join("label-index.db"))).as_ref()?.get(key)
    }
    fn find(&self, search: &Search) -> (Option<chilpa_meta::portrait::Portrait>, Answer) {
        chilpa_label_logos::find(search, &|| {
            chilpa_library::Library::open_read_only(&chilpa_library::Library::default_path())
                .and_then(|library| library.records_of_label(search.name, 2)).unwrap_or_default()
        })
    }
}

/// The logo of a record label, looked for as far as `reach` goes; `done` gets
/// it off the caller's thread. Dropping the request cancels it.
pub fn request_label_logo(name: &str, reach: Reach, done: impl FnOnce(super::PortraitImage) + Send + 'static) -> Option<super::PortraitRequest> {
    logos().request(name, "", reach, done)
}

pub(super) fn logos() -> &'static Portraits {
    static LOGOS: OnceLock<Portraits> = OnceLock::new();
    LOGOS.get_or_init(|| Portraits::new(Box::new(Labels)))
}

/// Whether a label has no logo, chosen or found, and none was taken away.
pub(super) fn lacks(name: &str) -> bool { chosen().get(name).is_none() && logos().held(name, "").is_none() }

/// The listener's own logos live with their data, never with the caches.
fn chosen() -> &'static Chosen {
    static CHOSEN: OnceLock<Chosen> = OnceLock::new();
    CHOSEN.get_or_init(|| Chosen::new(chilpa_dirs::data().join("label-logos")))
}

impl crate::Chilpa {
    /// The logo chosen for a label, or empty.
    pub fn label_logo(&self, name: &str) -> String {
        match chosen().get(name) { Some(Choice::Logo(path)) => path.display().to_string(), _ => String::new() }
    }

    /// Whether the listener took the label's logo away, so none is looked for.
    pub fn label_logo_removed(&self, name: &str) -> bool { chosen().get(name) == Some(Choice::Removed) }

    /// Gives a label the picture picked, or with `None` takes its logo away.
    pub fn choose_label_logo(&mut self, name: &str, picked: Option<&Path>) -> bool {
        self.label_logo_said(picked.map_or_else(|| chosen().remove(name), |picked| chosen().choose(name, picked)))
    }

    /// Lets a label's logo be looked for again.
    pub fn restore_label_logo(&mut self, name: &str) -> bool { self.label_logo_said(chosen().forget(name)) }

    /// Whatever shows a logo reads again; why it could not be goes to the toast.
    fn label_logo_said(&mut self, said: Result<bool, Refused>) -> bool {
        let changed = said.unwrap_or_else(|refused| {
            self.now.error = chilpa_i18n::t(match refused {
                Refused::Unreadable => "The image could not be read",
                Refused::TooLarge => "The image is too large",
                Refused::NotAPicture => "That file is not a JPEG, PNG or WebP image",
                Refused::NotKept => "The image could not be kept",
            });
            false
        });
        if changed { self.artwork_changed(); }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_logo_is_the_listener_s_and_every_place_reads_it_again() {
        if !crate::test_support::in_own_profile("portraits::labels::tests::a_chosen_logo_is_the_listener_s_and_every_place_reads_it_again") { return; }
        let folder = tempfile::tempdir().unwrap();
        let picked = folder.path().join("logo.png");
        image::RgbImage::from_pixel(30, 20, image::Rgb([200, 0, 0])).save_with_format(&picked, image::ImageFormat::Png).unwrap();
        let mut api = crate::Chilpa::new();
        let before = api.artwork_rev();
        assert!(api.choose_label_logo("Blue Note", Some(&picked)), "{}", api.now.error);
        assert_eq!(api.artwork_rev(), before + 1);
        let logo = PathBuf::from(api.label_logo("BLUE NOTE"));
        assert!(logo.is_file() && logo.starts_with(chilpa_dirs::data()), "with their data, not the caches: {}", logo.display());
        assert!(!api.label_logo_removed("Blue Note"));

        std::fs::write(&picked, b"not a picture").unwrap();
        assert!(!api.choose_label_logo("Blue Note", Some(&picked)));
        assert_eq!(api.now.error, chilpa_i18n::t("That file is not a JPEG, PNG or WebP image"));
        image::RgbImage::new(8193, 1).save_with_format(&picked, image::ImageFormat::Png).unwrap();
        assert!(!api.choose_label_logo("Blue Note", Some(&picked)));
        assert_eq!(api.now.error, chilpa_i18n::t("The image is too large"));
        assert_eq!((api.artwork_rev(), PathBuf::from(api.label_logo("Blue Note"))), (before + 1, logo));

        assert!(api.choose_label_logo("Blue Note", None));
        assert_eq!((api.label_logo("Blue Note").as_str(), api.label_logo_removed("Blue Note"), api.artwork_rev()), ("", true, before + 2));
        assert!(api.restore_label_logo("Blue Note"));
        assert!(!api.label_logo_removed("Blue Note"));
        assert!(!api.restore_label_logo("Blue Note"), "nothing to bring back");
        assert_eq!(api.artwork_rev(), before + 3);
    }

    #[test]
    fn a_logo_kept_before_is_not_downloaded_again_and_only_an_approved_place_is_read() {
        if !crate::test_support::in_own_profile("portraits::labels::tests::a_logo_kept_before_is_not_downloaded_again_and_only_an_approved_place_is_read") { return; }
        let (address, domains) = ("https://logos.example.invalid/blue-note.png", ["logos.example.invalid".to_string()]);
        assert_eq!(Labels.kept(address), None);
        let kept = crate::pictures::keep_as_logo(address, b"kept before").unwrap();
        assert_eq!(Labels.kept(address).as_ref(), Some(&kept));
        assert_eq!(Labels.keep(address, &domains).as_ref(), Some(&kept));
        assert_eq!(std::fs::read(&kept).unwrap(), b"kept before");
        assert_eq!(Labels.keep(address, &["elsewhere.example.invalid".to_string()]), None);
        assert!(Path::new(&kept).starts_with(chilpa_dirs::data()), "no cache is emptied of it");

        let older = "https://logos.example.invalid/ecm.png";
        let cached = crate::pictures::store_in(chilpa_core::artwork_cache().join(crate::pictures::PORTRAITS), older, "jpg", b"from the cache").unwrap();
        let taken = Labels.kept(older).unwrap();
        std::fs::remove_file(cached).unwrap();
        assert_eq!((Labels.kept(older).as_ref(), std::fs::read(&taken).unwrap().as_slice()), (Some(&taken), b"from the cache".as_slice()));
    }
}
