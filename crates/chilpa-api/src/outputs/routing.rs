//! Output profiles: each device keeps the output and the options it was last
//! chosen with. The rules live in `chilpa-output-routing`; this composes
//! them with the outputs as listed and the setters that already apply a
//! choice.
//!
//! What it costs (ADR-018): the profiles file is read once, the first time
//! a profile is needed, and written only when a profile changes. At most
//! `DEFAULT_MAX_PROFILES` profiles are kept.

use chilpa_output_routing::{Event, Profile, ProfileStore, RouteContext, Router, FILE_NAME};
use std::path::PathBuf;

/// The profiles and the router that reads them.
#[derive(Default)]
pub(crate) struct Routing {
    /// Read from disk the first time it is needed.
    router: Option<Router>,
    /// Where the profiles are kept; the configuration folder unless a test
    /// says otherwise.
    path: Option<PathBuf>,
}

/// Milliseconds since the first call: the router's clock.
pub(crate) fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

impl Routing {
    fn path(&self) -> PathBuf {
        self.path.clone().unwrap_or_else(|| chilpa_dirs::config().join(FILE_NAME))
    }

    fn router(&mut self) -> &mut Router {
        if self.router.is_none() {
            self.router = Some(Router::new(ProfileStore::load(&self.path())));
        }
        self.router.as_mut().expect("the router was just made")
    }

    /// Runs `change` on the router and writes the profiles if they changed.
    fn changing(&mut self, change: impl FnOnce(&mut Router)) {
        let path = self.path();
        let router = self.router();
        let before = router.store().clone();
        change(router);
        if *router.store() != before {
            if let Err(error) = router.store().save(&path) {
                eprintln!("output profiles could not be saved: {error}");
            }
        }
    }
}

/// The profile of an output with the options as they stand. File capture is
/// a developer's output and keeps none.
fn profile_of(output: &str) -> Option<Profile> {
    if output.starts_with("file:") {
        return None;
    }
    let settings = chilpa_core::settings::load();
    Profile::from_choice(output, |key| settings.window.get(key).cloned())
}

impl crate::Chilpa {
    /// The user chose this output: its profile is saved with the options in
    /// force, and it becomes the most recent choice.
    pub(crate) fn profile_chosen(&mut self, output: &str) {
        let Some(profile) = profile_of(output) else { return };
        self.routing.changing(|router| {
            let _ = router.handle(Event::UserChose(profile), RouteContext::default(), now_ms());
        });
    }

    /// The user changed an option of the output in use: its profile follows,
    /// without becoming a more recent choice.
    pub(crate) fn profile_option_changed(&mut self) {
        let (output, _) = self.chosen_output();
        let Some(profile) = profile_of(&output) else { return };
        self.routing.changing(|router| router.store_mut().keep_options(profile));
    }

    /// The refresh button beside the output device: the outputs are listed
    /// again now, so a device that came in unwatched shows up.
    pub fn refresh_outputs(&mut self) {
        self.outputs_listing.ask();
    }
}

#[cfg(test)]
mod tests {
    use chilpa_output_routing::{ProfileStore, OPTION_DSD_MODE, OPTION_EXCLUSIVE};

    // Ids that name a stack and no device: no Mac has these uids and other
    // systems have no CoreAudio, so nothing a test does can reach a device.
    const DAC: &str = "coreaudio:uid:fixture-routing-dac";
    const SPEAKERS: &str = "coreaudio:uid:fixture-routing-speakers";

    fn option<'a>(store: &'a ProfileStore, device: &str, key: &str) -> Option<&'a str> {
        store.get(device)?.options.get(key).map(String::as_str)
    }

    #[test]
    fn the_refresh_button_lists_the_outputs_again() {
        use super::super::listing::tests::{answered, wait_until};
        use super::super::listing::Listing;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use std::time::Duration;
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        let mut api = crate::Chilpa::with_listing(Listing::with(Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            answered(Vec::new())
        })));
        assert!(wait_until(|| api.outputs_listed(), Duration::from_secs(5)));
        let before = calls.load(Ordering::SeqCst);
        api.refresh_outputs();
        assert!(wait_until(|| calls.load(Ordering::SeqCst) > before, Duration::from_secs(5)), "the outputs were not listed again");
    }

    #[test]
    fn choosing_an_output_and_its_options_saves_its_profile() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("output-profiles.json");
        let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
        api.routing.path = Some(path.clone());
        api.use_output_as_chosen(DAC);
        api.set_exclusive(true);
        api.set_dsd_mode("native");
        let store = ProfileStore::load(&path);
        assert_eq!(store.get("uid:fixture-routing-dac").map(|p| p.output_id.as_str()), Some(DAC), "the chosen output has no profile");
        assert_eq!(option(&store, "uid:fixture-routing-dac", OPTION_EXCLUSIVE), Some("true"));
        assert_eq!(option(&store, "uid:fixture-routing-dac", OPTION_DSD_MODE), Some("native"));
        // Another output chosen goes first, and each keeps its own options.
        api.use_output_as_chosen(SPEAKERS);
        api.set_exclusive(false);
        let store = ProfileStore::load(&path);
        assert_eq!(store.profiles().first().map(|p| p.output_id.as_str()), Some(SPEAKERS));
        assert_eq!(option(&store, "uid:fixture-routing-dac", OPTION_EXCLUSIVE), Some("true"));
        assert_eq!(option(&store, "uid:fixture-routing-speakers", OPTION_EXCLUSIVE), Some("false"));
        // File capture keeps no profile.
        api.use_output_as_chosen("file:capture");
        assert_eq!(ProfileStore::load(&path).len(), 2);
    }
}
