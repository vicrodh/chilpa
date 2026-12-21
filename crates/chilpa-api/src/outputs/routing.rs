//! Output profiles: each device keeps the output and the options it was last
//! chosen with. The rules live in `chilpa-output-routing`; this composes
//! them with the outputs as listed and the setters that already apply a
//! choice.
//!
//! A device that comes or goes is followed: the router compares each new
//! listing with the profiles, and its decision goes through the same
//! setters. The machine's device events only ask for a listing.
//!
//! What it costs (ADR-018): the profiles file is read once, the first time
//! a profile is needed, and written only when a profile changes. At most
//! `DEFAULT_MAX_PROFILES` profiles are kept. The poll compares two numbers
//! when nothing happened; one thread waits on the machine's device events
//! where the platform has them, and lists nothing itself.

use super::listing::Found;
use super::offered;
use chilpa_output_routing::{
    device_key_from_output_id, options_for_route, Decision, Event, Profile, ProfileStore, RouteContext, Router, Watcher,
    FILE_NAME, OPTION_DSD_MODE, OPTION_EXCLUSIVE, OPTION_FORCE_RATE, OPTION_RESERVE,
};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// The profiles and the router that reads them.
#[derive(Default)]
pub(crate) struct Routing {
    /// Read from disk the first time it is needed.
    router: Option<Router>,
    /// Where the profiles are kept; the configuration folder unless a test
    /// says otherwise.
    path: Option<PathBuf>,
    /// Whether outputs coming and going are followed.
    follows: bool,
    /// Whether the machine's device events are listened to.
    watches: bool,
    /// The listener, from the first listing on.
    watcher: Option<Watcher>,
    /// The watcher's count of settled bursts, as last seen.
    settled: u64,
    /// The listing revision the router last judged; 0 before the first.
    routed: u64,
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

impl crate::Chilpa {
    /// The profile of an output with the options in force, each one whole:
    /// an option never set is saved with the value it plays with, so a
    /// route back to the device puts that value in force again. File
    /// capture is a developer's output and keeps none.
    fn profile_of(&self, output: &str) -> Option<Profile> {
        if output.starts_with("file:") {
            return None;
        }
        Profile::from_choice(output, |key| self.option_in_force(key))
    }

    /// The value a per-device option plays with now; `None` for a key that
    /// is not one of them.
    fn option_in_force(&self, key: &str) -> Option<String> {
        match key {
            OPTION_EXCLUSIVE => Some(self.exclusive().to_string()),
            OPTION_RESERVE => Some(self.reserving().to_string()),
            OPTION_FORCE_RATE => Some(self.forcing_rate().to_string()),
            OPTION_DSD_MODE => Some(self.dsd_mode().key().to_string()),
            _ => None,
        }
    }

    /// The user chose this output: its profile is saved with the options in
    /// force, and it becomes the most recent choice.
    pub(crate) fn profile_chosen(&mut self, output: &str) {
        let Some(profile) = self.profile_of(output) else { return };
        self.routing.changing(|router| {
            let _ = router.handle(Event::UserChose(profile), RouteContext::default(), now_ms());
        });
    }

    /// The user changed an option of the output in use: its profile follows,
    /// without becoming a more recent choice.
    pub(crate) fn profile_option_changed(&mut self) {
        let (output, _) = self.chosen_output();
        let Some(profile) = self.profile_of(&output) else { return };
        self.routing.changing(|router| router.store_mut().keep_options(profile));
    }

    /// The refresh button beside the output device: the outputs are listed
    /// again now, so a device that came in unwatched shows up.
    pub fn refresh_outputs(&mut self) {
        self.outputs_listing.ask();
    }
}

/// The output devices one listing names, without their stacks: what the
/// router compares with its profiles.
fn devices_of(found: &Found) -> BTreeSet<String> {
    found
        .outputs
        .iter()
        .filter(|output| offered(output) && !output.id.starts_with("file:"))
        .filter_map(|output| device_key_from_output_id(&output.id))
        .map(str::to_string)
        .collect()
}

impl Routing {
    /// Outputs coming and going are followed from now on, and the machine's
    /// devices watched: what `Chilpa::new` asks. A Chilpa a test made with
    /// its own listing follows nothing unless the test says so.
    pub(crate) fn follow_the_machine(&mut self) {
        self.follows = true;
        self.watches = true;
    }

    /// Whether a burst of device events settled since this was last asked.
    fn heard(&mut self) -> bool {
        let Some(watcher) = &self.watcher else { return false };
        let settled = watcher.settled();
        std::mem::replace(&mut self.settled, settled) != settled
    }
}

impl crate::Chilpa {
    /// From the poll: a device event asks for a new listing, and a listing
    /// that changed is judged by the router, whose decision is applied with
    /// the setters a choice uses. Two loads and a comparison when nothing
    /// happened.
    pub(crate) fn advance_output_routing(&mut self) {
        if !self.routing.follows {
            return;
        }
        if self.routing.heard() {
            self.outputs_listing.ask();
        }
        let revision = self.outputs_listing.revision();
        let now = now_ms();
        let held = self.routing.router.as_ref().and_then(Router::recheck_at).is_some_and(|at| now >= at);
        if revision == 0 || (revision == self.routing.routed && !held) {
            return;
        }
        let first = self.routing.routed == 0;
        self.routing.routed = revision;
        let found = self.outputs_listing.found();
        if !found.listed {
            return;
        }
        if first {
            self.start_routing();
        }
        let (devices, context) = (devices_of(&found), self.route_context());
        let mut decision = None;
        self.routing.changing(|router| {
            decision = if first {
                router.start(devices, context, now)
            } else {
                router.handle(Event::DevicesSeen(devices), context, now)
            };
        });
        if let Some(decision) = decision {
            self.apply_route(decision, &found);
        }
    }

    /// The first listing: the router learns the device in use, and a
    /// profiles file that does not exist yet starts with it. Then the
    /// machine's devices are watched.
    fn start_routing(&mut self) {
        let profile = self.profile_of(&chilpa_core::settings::load().output);
        self.routing.changing(|router| {
            let Some(profile) = profile else { return };
            router.set_active_device(Some(profile.device_key.clone()));
            if router.store().is_empty() {
                router.store_mut().keep_options(profile);
            }
        });
        if self.routing.watches && self.routing.watcher.is_none() {
            match Watcher::start() {
                Ok(watcher) => self.routing.watcher = Some(watcher),
                Err(error) => eprintln!("output devices are not watched, only listed when asked: {error}"),
            }
        }
    }

    /// Whether what plays here would be cut by a switch: it sounds, or the
    /// device that left failed it and it stopped on that error with its
    /// track still there. A cast is never touched.
    fn route_context(&self) -> RouteContext {
        let sounding = self.now.playing && !self.now.paused;
        let failed = !self.now.playing && !self.now.error.is_empty() && !self.queue.is_empty() && !self.now.path.is_empty();
        RouteContext { playing: !self.casting.active() && (sounding || failed), locked: self.device_locked() }
    }

    /// Before the output changes under a play: nothing keeps sounding on
    /// the old output or starts on the new one. A paused play lets go of
    /// its player and keeps its place, as for a plugin update; one the
    /// departed device failed is kept paused where it stopped. Play picks
    /// either up on the new output.
    fn hold_for_switch(&mut self, pause: bool) {
        if self.casting.active() || self.queue.is_empty() || (!self.now.playing && !pause) {
            return;
        }
        if self.now.playing && !self.now.paused {
            self.set_paused(true);
        }
        if self.now.playing && self.now.paused && self.player.is_some() {
            self.release_paused_play();
            return;
        }
        if pause {
            let seconds = self.now.seconds.max(0.0);
            self.now.playing = true;
            self.now.paused = true;
            self.restored_at = Some(seconds);
        }
    }

    /// Applies what the router decided, and says it. The device moved to
    /// gets its saved options, and the safe value of each one it has none
    /// for: a device with no profile plays shared and at the sound server's
    /// rate, never with the options of the DAC it replaces.
    fn apply_route(&mut self, decision: Decision, found: &Found) {
        let (output, options, pause, said) = match decision {
            Decision::Switch { to, options, pause } => {
                let label = self.output_names(&to).0;
                let said = chilpa_i18n::t_args("Output switched to {}.", &[&label]);
                (to, options_for_route(Some(&options)), pause, said)
            }
            Decision::FallBackToSystemDefault { pause } => {
                let (gone, _) = self.chosen_output();
                let Some(to) = found.outputs.iter().find(|o| offered(o) && o.id != gone) else { return };
                let key = device_key_from_output_id(&to.id).map(str::to_string);
                let saved = key.as_deref().and_then(|key| self.routing.router.as_ref()?.store().get(key)).map(|p| p.options.clone());
                // The output fallen back to is the one in use: if it goes too, the router falls back again.
                if let Some(router) = self.routing.router.as_mut() {
                    router.set_active_device(key);
                }
                let said = chilpa_i18n::t_args("The output was disconnected; switched to {}.", &[&to.label]);
                (to.id.clone(), options_for_route(saved.as_ref()), pause, said)
            }
        };
        chilpa_core::trace_playback("facade", "output_routed", format_args!("to={output:?} pause={pause}"));
        self.hold_for_switch(pause);
        self.use_output(&output, false);
        for (key, value) in &options {
            if self.option_in_force(key).as_deref() == Some(value.as_str()) {
                continue;
            }
            match key.as_str() {
                OPTION_EXCLUSIVE => self.set_exclusive(value == "true"),
                OPTION_RESERVE => self.set_reserving(value == "true"),
                OPTION_FORCE_RATE => self.set_forcing_rate(value == "true"),
                OPTION_DSD_MODE => self.set_dsd_mode(value),
                _ => {}
            }
        }
        self.now.error = said;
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
    fn a_device_that_goes_falls_back_paused_and_comes_back_with_its_options() {
        use super::super::listing::tests::{answered, output, wait_until};
        use super::super::listing::Listing;
        use chilpa_output_routing::Router;
        use std::sync::{Arc, Mutex};
        use std::time::Duration;
        const DEFAULT: &str = "coreaudio:uid:fixture-routing-default";
        let listed = Arc::new(Mutex::new(vec![output(DEFAULT, "Default"), output(DAC, "Fixture DAC")]));
        let answering = Arc::clone(&listed);
        let mut api = crate::Chilpa::with_listing(Listing::with(Arc::new(move || answered(answering.lock().unwrap().clone()))));
        let folder = tempfile::tempdir().unwrap();
        api.routing.path = Some(folder.path().join("output-profiles.json"));
        api.routing.router = Some(Router::new(ProfileStore::new()).with_debounce(0));
        api.routing.follows = true;
        assert!(wait_until(|| api.outputs_listed(), Duration::from_secs(5)));
        api.use_output_as_chosen(DAC);
        api.set_exclusive(true);
        api.advance_output_routing();
        assert_eq!(api.chosen_output().0, DAC, "the first listing moved the output");
        // A track the departed device failed: stopped on its error, where it was.
        api.queue = vec!["/music/fixture.flac".into()];
        api.now.path = "/music/fixture.flac".into();
        (api.now.playing, api.now.paused, api.now.seconds) = (false, false, 12.5);
        api.now.error = "the device is gone".into();
        let plug = |api: &mut crate::Chilpa, outputs: Vec<chilpa_core::Output>| {
            let revision = api.outputs_revision();
            *listed.lock().unwrap() = outputs;
            api.outputs_listing.ask();
            assert!(wait_until(|| api.outputs_revision() > revision, Duration::from_secs(5)), "the outputs were not listed again");
            api.advance_output_routing();
        };
        plug(&mut api, vec![output(DEFAULT, "Default")]);
        assert_eq!(api.chosen_output().0, DEFAULT, "the departed output was kept");
        assert!(api.now.playing && api.now.paused, "the failed play was not left paused");
        assert_eq!(api.restored_at, Some(12.5), "the paused track lost its place");
        assert!(api.now.error.contains("disconnected"), "{}", api.now.error);
        // An option chosen while on the default is the default's.
        api.set_exclusive(false);
        plug(&mut api, vec![output(DEFAULT, "Default"), output(DAC, "Fixture DAC")]);
        assert_eq!(api.chosen_output().0, DAC, "the DAC that came back was not chosen");
        assert!(api.exclusive(), "the DAC came back without its options");
        assert!(api.now.playing && api.now.paused && api.restored_at == Some(12.5), "the paused track moved");
        assert!(api.now.error.contains("Fixture DAC"), "{}", api.now.error);
        plug(&mut api, vec![output(DEFAULT, "Default")]);
        assert_eq!(api.chosen_output().0, DEFAULT);
        assert!(!api.exclusive(), "the default lost the option chosen for it");
    }

    #[test]
    fn a_device_with_no_profile_plays_shared_after_a_switch() {
        use super::super::listing::tests::{answered, output, wait_until};
        use super::super::listing::Listing;
        use chilpa_output_routing::Router;
        use std::sync::{Arc, Mutex};
        use std::time::Duration;
        const DEFAULT: &str = "coreaudio:uid:fixture-routing-unknown";
        let listed = Arc::new(Mutex::new(vec![output(DEFAULT, "Default"), output(DAC, "Fixture DAC")]));
        let answering = Arc::clone(&listed);
        let mut api = crate::Chilpa::with_listing(Listing::with(Arc::new(move || answered(answering.lock().unwrap().clone()))));
        let folder = tempfile::tempdir().unwrap();
        api.routing.path = Some(folder.path().join("output-profiles.json"));
        api.routing.router = Some(Router::new(ProfileStore::new()).with_debounce(0));
        api.routing.follows = true;
        assert!(wait_until(|| api.outputs_listed(), Duration::from_secs(5)));
        api.use_output_as_chosen(DAC);
        api.set_exclusive(true);
        api.set_reserving(true);
        api.set_forcing_rate(true);
        api.set_dsd_mode("native");
        api.advance_output_routing();
        let revision = api.outputs_revision();
        *listed.lock().unwrap() = vec![output(DEFAULT, "Default")];
        api.outputs_listing.ask();
        assert!(wait_until(|| api.outputs_revision() > revision, Duration::from_secs(5)), "the outputs were not listed again");
        api.advance_output_routing();
        assert_eq!(api.chosen_output().0, DEFAULT, "the departed output was kept");
        let kept = (api.exclusive(), api.reserving(), api.forcing_rate(), api.dsd_mode().key());
        assert_eq!(kept, (false, false, false, "pcm"), "the output with no profile kept the DAC's options");
        // The DAC's own options were not lost: they are its profile's.
        let store = ProfileStore::load(&folder.path().join("output-profiles.json"));
        assert_eq!(option(&store, "uid:fixture-routing-dac", OPTION_EXCLUSIVE), Some("true"));
        assert_eq!(option(&store, "uid:fixture-routing-dac", OPTION_DSD_MODE), Some("native"));
        // The output fallen back to keeps these as its own.
        assert_eq!(option(&store, "uid:fixture-routing-unknown", OPTION_EXCLUSIVE), Some("false"));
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
