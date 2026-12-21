//! The switch rules, without a clock or a platform: the caller hands in each
//! listing as an [`Inventory`] of physical devices and the time.
//!
//! A listing is judged once it is settled: the same devices in a listing
//! made at least the debounce after the first that showed them. So nothing
//! moves on one listing, the first after start included, and a path of a
//! device that stays (a server's node while its card is reserved) neither
//! arrives nor leaves: the device is still reached by its other paths.

use crate::identity::{is_provisional, is_server_stack, stack_of, Inventory, PROVISIONAL};
use crate::{options_for_route, Profile, ProfileStore};
use std::collections::{BTreeMap, BTreeSet};

/// How long a change of devices has to stand before it is judged.
pub const DEFAULT_DEBOUNCE_MS: u64 = 1_500;

/// What the caller says about the play and the lock when a listing is judged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RouteContext {
    /// Something plays that a switch would cut.
    pub playing: bool,
    /// The output is locked (`audio.lockDevice`).
    pub locked: bool,
}

/// What the router decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// A device with a profile came in, or the locked one came back: move to
    /// `to` with its own options.
    Switch {
        device: String,
        to: String,
        options: BTreeMap<String, String>,
        pause: bool,
    },
    /// The device in use left: move to `to`, the first other output listed,
    /// with that output's own options, or the safe ones.
    FallBack {
        to: String,
        options: BTreeMap<String, String>,
        pause: bool,
    },
    /// The device in use left and stays the output: it is locked, or there
    /// is nothing else to go to. What plays pauses.
    Hold { pause: bool },
}

/// The device the remembered output reaches.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Active {
    device: String,
    output: String,
    /// Its leaving was judged; it is waited for.
    gone: bool,
}

/// The switch rules and the profiles they read.
#[derive(Clone, Debug)]
pub struct Router {
    store: ProfileStore,
    active: Option<Active>,
    /// The devices of the last settled listing; `None` before the first.
    settled: Option<BTreeSet<String>>,
    /// Devices that differ from the settled ones, and when they were first
    /// seen.
    pending: Option<(BTreeSet<String>, u64)>,
    /// A device with a profile that came in while its stack listed none of
    /// its paths yet.
    awaiting: Option<String>,
    debounce_ms: u64,
}

impl Router {
    /// A router over `store`, with [`DEFAULT_DEBOUNCE_MS`].
    pub fn new(store: ProfileStore) -> Self {
        Self { store, active: None, settled: None, pending: None, awaiting: None, debounce_ms: DEFAULT_DEBOUNCE_MS }
    }

    /// The same, with another debounce.
    pub fn with_debounce(mut self, debounce_ms: u64) -> Self {
        self.debounce_ms = debounce_ms;
        self
    }

    pub fn store(&self) -> &ProfileStore {
        &self.store
    }

    pub fn store_mut(&mut self) -> &mut ProfileStore {
        &mut self.store
    }

    /// The device of the remembered output; `None` when none is remembered.
    pub fn active_device(&self) -> Option<&str> {
        self.active.as_ref().map(|active| active.device.as_str())
    }

    /// The device the remembered output was chosen for, and that output.
    pub fn active(&self) -> Option<(&str, &str)> {
        self.active.as_ref().map(|active| (active.device.as_str(), active.output.as_str()))
    }

    /// The remembered output is now `output`, which reaches `device`: a
    /// choice, a move the router asked for, a lock pinned or a card reached
    /// another way. A device with a profile is opened by it from now on.
    pub fn set_active(&mut self, output: &str, device: Option<String>) {
        let Some(device) = device.filter(|_| !output.is_empty()) else {
            self.active = None;
            return;
        };
        self.store.set_output(&device, output);
        let gone = self.active.as_ref().is_some_and(|active| active.gone && active.device == device);
        self.active = Some(Active { device, output: output.to_string(), gone });
    }

    /// The user chose an output: its profile is the most recent choice, and
    /// no device fallen back from is wanted back any more.
    pub fn chose(&mut self, profile: Profile) {
        let output = profile.output_id.clone();
        let device = profile.device_key.clone();
        self.store.remember(profile);
        self.store.set_fallen_from(None);
        self.awaiting = None;
        self.active = None;
        self.set_active(&output, Some(device));
    }

    /// When a listing should be made and handed in again: a change waits to
    /// be confirmed. `None` with nothing waiting.
    pub fn recheck_at(&self) -> Option<u64> {
        self.pending.as_ref().map(|(_, since)| since.saturating_add(self.debounce_ms))
    }

    /// One listing, made at `now_ms`.
    pub fn observe(&mut self, inventory: &Inventory, ctx: RouteContext, now_ms: u64) -> Option<Decision> {
        if !inventory.is_complete() {
            return None;
        }
        self.rekey(inventory);
        let devices = inventory.keys();
        if self.settled.as_ref() != Some(&devices) {
            match &self.pending {
                Some((waiting, since)) if *waiting == devices => {
                    if now_ms < since.saturating_add(self.debounce_ms) {
                        return None;
                    }
                }
                _ => {
                    self.pending = Some((devices, now_ms));
                    return None;
                }
            }
            self.pending = None;
            let previous = self.settled.replace(devices);
            if let Some(decision) = self.arrival(previous.as_ref(), inventory, ctx) {
                return Some(decision);
            }
            return self.departure(inventory, ctx);
        }
        self.pending = None;
        if let Some(device) = self.awaiting.clone() {
            if !inventory.contains(&device) {
                self.awaiting = None;
            } else if let Some(decision) = self.switch_to(&device, inventory, ctx) {
                return Some(decision);
            }
        }
        self.departure(inventory, ctx)
    }

    /// A device with a profile that is in the settled listing and was not in
    /// the one before. The locked device that comes back goes first, then the
    /// one fallen back from, then the most recently chosen. At start nothing
    /// arrived, and only the device fallen back from is gone back to.
    fn arrival(&mut self, previous: Option<&BTreeSet<String>>, inventory: &Inventory, ctx: RouteContext) -> Option<Decision> {
        let arrived = |device: &str| previous.is_some_and(|before| !before.contains(device)) && inventory.contains(device);
        let back = self.active.as_ref().filter(|active| active.gone && inventory.contains(&active.device)).map(|active| active.device.clone());
        let fallen = self.store.fallen_from().filter(|device| inventory.contains(device) && (previous.is_none() || arrived(device))).map(str::to_string);
        let active = self.active_device().map(str::to_string);
        let newest = self
            .store
            .profiles()
            .iter()
            .map(|profile| profile.device_key.clone())
            .find(|device| arrived(device) && Some(device) != active.as_ref() && !is_provisional(device));
        let device = back.or(fallen).or(newest)?;
        self.switch_to(&device, inventory, ctx)
    }

    /// Moves to a device with a profile, by its own path or another of its
    /// paths in the same stack; waits for one when its stack lists none yet.
    fn switch_to(&mut self, device: &str, inventory: &Inventory, ctx: RouteContext) -> Option<Decision> {
        let profile = self.store.get(device)?.clone();
        let Some(to) = inventory.path_for(device, &profile.output_id).map(str::to_string) else {
            self.awaiting = Some(device.to_string());
            return None;
        };
        self.awaiting = None;
        self.store.touch(device);
        self.store.set_fallen_from(None);
        self.active = None;
        self.set_active(&to, Some(device.to_string()));
        Some(Decision::Switch { device: device.to_string(), to, options: options_for_route(Some(&profile.options)), pause: ctx.playing })
    }

    /// The device in use is in no path of the settled listing. A sound
    /// server that listed nothing has not answered, which says nothing about
    /// its devices.
    fn departure(&mut self, inventory: &Inventory, ctx: RouteContext) -> Option<Decision> {
        let active = self.active.as_mut()?;
        if active.gone || inventory.contains(&active.device) {
            return None;
        }
        let stack = stack_of(&active.output);
        if is_server_stack(stack) && !inventory.stack_answered(stack) {
            return None;
        }
        active.gone = true;
        let device = active.device.clone();
        if ctx.locked {
            return Some(Decision::Hold { pause: ctx.playing });
        }
        let Some(to) = inventory.first_other(&device).map(str::to_string) else {
            return Some(Decision::Hold { pause: ctx.playing });
        };
        self.store.set_fallen_from(Some(&device));
        let reached = inventory.key_of(&to).map(str::to_string);
        let options = options_for_route(reached.as_deref().and_then(|key| self.store.get(key)).map(|profile| &profile.options));
        self.active = None;
        self.set_active(&to, reached);
        Some(Decision::FallBack { to, options, pause: ctx.playing })
    }

    /// Keys that named a path take the device's own once a listing tells it.
    fn rekey(&mut self, inventory: &Inventory) {
        let provisional: Vec<(String, String)> = self
            .store
            .profiles()
            .iter()
            .map(|profile| profile.device_key.clone())
            .chain(self.active.as_ref().map(|active| active.device.clone()))
            .chain(self.awaiting.clone())
            .filter_map(|key| {
                let output = key.strip_prefix(PROVISIONAL)?;
                let device = inventory.key_of(output).filter(|device| !is_provisional(device))?;
                Some((key.clone(), device.to_string()))
            })
            .collect();
        for (from, to) in provisional {
            self.store.rekey(&from, &to);
            if let Some(active) = self.active.as_mut().filter(|active| active.device == from) {
                active.device = to.clone();
            }
            if self.awaiting.as_deref() == Some(from.as_str()) {
                self.awaiting = Some(to);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OPTION_DSD_MODE, OPTION_EXCLUSIVE, OPTION_RESERVE, SAFE_OPTIONS};

    const DEFAULT: &str = "system:default";
    const DAC: &str = "hw:CARD=DAC,DEV=0;usb=1234:5678";
    const SPEAKERS: &str = "hw:CARD=PCH,DEV=0";
    const HEADSET: &str = "hw:CARD=Headset,DEV=0;usb=0d8c:0014";
    const DAC_HW: &str = "alsa:hw:1,0";
    const DAC_NODE: &str = "pipewire:dac-node";
    const PLAYING: RouteContext = RouteContext { playing: true, locked: false };
    const IDLE: RouteContext = RouteContext { playing: false, locked: false };
    const LOCKED: RouteContext = RouteContext { playing: true, locked: true };

    fn inventory(paths: &[(&str, &str)]) -> Inventory {
        Inventory::from_paths(paths.iter().map(|(path, key)| ((*path).to_string(), (*key).to_string())).collect(), true)
    }

    /// The system default, the speakers, and the DAC by its card and node.
    fn with_dac() -> Inventory {
        inventory(&[(DEFAULT, DEFAULT), ("alsa:hw:0,0", SPEAKERS), (DAC_HW, DAC), (DAC_NODE, DAC)])
    }

    fn without_dac() -> Inventory {
        inventory(&[(DEFAULT, DEFAULT), ("alsa:hw:0,0", SPEAKERS)])
    }

    fn dac_profile(output: &str) -> Profile {
        Profile::new(DAC, output, BTreeMap::new()).with_option(OPTION_EXCLUSIVE, "true").with_option(OPTION_RESERVE, "true").with_option(OPTION_DSD_MODE, "native")
    }

    /// A router on the DAC, settled on `listing` with debounce 0.
    fn on_the_dac(listing: &Inventory) -> Router {
        let mut router = Router::new(ProfileStore::new()).with_debounce(0);
        router.chose(dac_profile(DAC_HW));
        settle(&mut router, listing, IDLE, 0);
        router
    }

    /// The same listing twice: the second confirms it.
    fn settle(router: &mut Router, listing: &Inventory, ctx: RouteContext, at: u64) -> Option<Decision> {
        let first = router.observe(listing, ctx, at);
        assert_eq!(first, None, "one listing decided something");
        router.observe(listing, ctx, at.saturating_add(router.recheck_at().map_or(0, |due| due.saturating_sub(at))))
    }

    #[test]
    fn nothing_moves_on_one_listing_and_a_change_waits_for_the_debounce() {
        let mut router = Router::new(ProfileStore::new()).with_debounce(1_500);
        router.chose(dac_profile(DAC_HW));
        assert_eq!(router.observe(&without_dac(), PLAYING, 0), None, "the first listing moved the output");
        assert_eq!(router.recheck_at(), Some(1_500));
        assert_eq!(router.observe(&without_dac(), PLAYING, 1_000), None, "judged inside the debounce");
        let decision = router.observe(&without_dac(), PLAYING, 1_500);
        assert!(matches!(decision, Some(Decision::FallBack { ref to, pause: true, .. }) if to == DEFAULT), "{decision:?}");
        assert_eq!(router.recheck_at(), None);
    }

    #[test]
    fn a_change_that_does_not_stand_is_never_judged() {
        let mut router = Router::new(ProfileStore::new()).with_debounce(1_500);
        router.chose(dac_profile(DAC_HW));
        settle(&mut router, &with_dac(), IDLE, 0);
        assert_eq!(router.observe(&without_dac(), PLAYING, 5_000), None);
        assert_eq!(router.observe(&with_dac(), PLAYING, 5_200), None, "a flap moved the output");
        assert_eq!(router.recheck_at(), None);
        assert_eq!(router.observe(&with_dac(), PLAYING, 9_000), None);
    }

    #[test]
    fn a_reserved_card_whose_node_leaves_and_comes_back_is_no_arrival() {
        // Playing on the card itself, with the card taken from the server:
        // the server's node of the same DAC leaves and comes back.
        let mut router = on_the_dac(&with_dac());
        let reserved = inventory(&[(DEFAULT, DEFAULT), ("alsa:hw:0,0", SPEAKERS), (DAC_HW, DAC)]);
        assert_eq!(settle(&mut router, &reserved, PLAYING, 10), None, "the node leaving moved the output");
        assert_eq!(settle(&mut router, &with_dac(), PLAYING, 20), None, "the node coming back moved the output");
        assert_eq!(router.active_device(), Some(DAC));
    }

    #[test]
    fn a_device_with_a_profile_that_comes_in_wins_and_pauses_what_plays() {
        let mut router = Router::new(ProfileStore::new()).with_debounce(0);
        router.store_mut().remember(dac_profile(DAC_HW));
        router.chose(Profile::new(SPEAKERS, "alsa:hw:0,0", BTreeMap::new()));
        settle(&mut router, &without_dac(), IDLE, 0);
        // The DAC is back as card 2.
        let back = inventory(&[(DEFAULT, DEFAULT), ("alsa:hw:0,0", SPEAKERS), ("alsa:hw:2,0", DAC), (DAC_NODE, DAC)]);
        let decision = settle(&mut router, &back, PLAYING, 10);
        let Some(Decision::Switch { device, to, options, pause }) = decision else { panic!("{decision:?}") };
        assert_eq!((device.as_str(), to.as_str(), pause), (DAC, "alsa:hw:2,0", true));
        assert_eq!(options.get(OPTION_DSD_MODE).map(String::as_str), Some("native"));
        assert_eq!(router.store().get(DAC).unwrap().output_id, "alsa:hw:2,0", "the profile kept the old card number");
    }

    #[test]
    fn a_device_never_chosen_only_appears() {
        let mut router = on_the_dac(&with_dac());
        let headset = inventory(&[(DEFAULT, DEFAULT), ("alsa:hw:0,0", SPEAKERS), (DAC_HW, DAC), ("alsa:hw:2,0", HEADSET)]);
        assert_eq!(settle(&mut router, &headset, PLAYING, 10), None);
        assert_eq!(router.active_device(), Some(DAC));
    }

    #[test]
    fn a_card_renumbered_after_an_unplug_is_not_the_dac() {
        // The DAC was card 1 and left; a headset is card 1 now.
        let mut router = on_the_dac(&with_dac());
        let renumbered = inventory(&[(DEFAULT, DEFAULT), ("alsa:hw:0,0", SPEAKERS), (DAC_HW, HEADSET)]);
        let decision = settle(&mut router, &renumbered, PLAYING, 10);
        let Some(Decision::FallBack { to, options, .. }) = decision else { panic!("{decision:?}") };
        assert_eq!(to, DEFAULT, "the headset on card 1 was taken for the DAC");
        let safe: BTreeMap<String, String> = SAFE_OPTIONS.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect();
        assert_eq!(options, safe, "the output fallen back to took the DAC's options");
        assert_eq!(router.store().fallen_from(), Some(DAC));
    }

    #[test]
    fn the_device_fallen_back_from_is_gone_back_to_also_after_a_restart() {
        let mut router = on_the_dac(&with_dac());
        assert!(matches!(settle(&mut router, &without_dac(), PLAYING, 10), Some(Decision::FallBack { .. })));
        // Chilpa restarts on the default with the DAC plugged in.
        let mut restarted = Router::new(router.store().clone()).with_debounce(0);
        restarted.set_active(DEFAULT, Some(DEFAULT.into()));
        let decision = settle(&mut restarted, &with_dac(), IDLE, 0);
        assert!(matches!(decision, Some(Decision::Switch { ref to, pause: false, .. }) if to == DAC_HW), "{decision:?}");
        assert_eq!(restarted.store().fallen_from(), None);
    }

    #[test]
    fn at_start_a_missing_output_is_judged_only_once_settled() {
        let mut router = Router::new(ProfileStore::new()).with_debounce(1_500);
        router.store_mut().remember(dac_profile(DAC_NODE));
        router.set_active(DAC_NODE, Some(DAC.into()));
        // The server has not answered yet: its stack lists nothing.
        let early = inventory(&[(DEFAULT, DEFAULT), ("alsa:hw:0,0", SPEAKERS)]);
        assert_eq!(router.observe(&early, IDLE, 0), None);
        assert_eq!(router.observe(&early, IDLE, 1_600), None, "a server that had not answered was taken as the DAC gone");
        // It answers, and the DAC's node is not among its sinks.
        let answered = inventory(&[(DEFAULT, DEFAULT), ("alsa:hw:0,0", SPEAKERS), ("pipewire:speakers-node", SPEAKERS)]);
        assert!(matches!(router.observe(&answered, IDLE, 2_000), Some(Decision::FallBack { .. })));
    }

    #[test]
    fn a_locked_device_that_leaves_holds_and_is_gone_back_to() {
        let mut router = on_the_dac(&with_dac());
        assert_eq!(settle(&mut router, &without_dac(), LOCKED, 10), Some(Decision::Hold { pause: true }));
        assert_eq!(router.active_device(), Some(DAC), "the lock moved");
        assert_eq!(router.observe(&without_dac(), LOCKED, 30), None, "judged twice");
        let decision = settle(&mut router, &with_dac(), LOCKED, 40);
        assert!(matches!(decision, Some(Decision::Switch { ref to, pause: true, .. }) if to == DAC_HW), "{decision:?}");
    }

    #[test]
    fn a_device_back_before_its_node_waits_for_the_node() {
        let mut router = Router::new(ProfileStore::new()).with_debounce(0);
        router.store_mut().remember(dac_profile(DAC_NODE));
        router.chose(Profile::new(SPEAKERS, "alsa:hw:0,0", BTreeMap::new()));
        settle(&mut router, &without_dac(), IDLE, 0);
        let card_only = inventory(&[(DEFAULT, DEFAULT), ("alsa:hw:0,0", SPEAKERS), (DAC_HW, DAC)]);
        assert_eq!(settle(&mut router, &card_only, PLAYING, 10), None, "moved to a path the DAC was not chosen by");
        // The node shows up: the DAC is not a new device, so it is moved to
        // without waiting for another listing.
        let decision = router.observe(&with_dac(), PLAYING, 20);
        assert!(matches!(decision, Some(Decision::Switch { ref to, .. }) if to == DAC_NODE), "{decision:?}");
    }

    #[test]
    fn a_profile_kept_for_a_path_takes_its_device_once_listed() {
        let mut router = Router::new(ProfileStore::new()).with_debounce(0);
        router.chose(Profile::new(format!("{PROVISIONAL}{DAC_HW}"), DAC_HW, BTreeMap::new()).with_option(OPTION_EXCLUSIVE, "true"));
        settle(&mut router, &with_dac(), IDLE, 0);
        assert_eq!(router.active_device(), Some(DAC));
        assert_eq!(router.store().get(DAC).and_then(|p| p.options.get(OPTION_EXCLUSIVE)).map(String::as_str), Some("true"));
    }

    #[test]
    fn an_unjudged_listing_changes_nothing() {
        let mut router = on_the_dac(&with_dac());
        let unsure = Inventory::from_paths(vec![(DEFAULT.into(), DEFAULT.into())], false);
        assert_eq!(router.observe(&unsure, PLAYING, 10), None);
        assert_eq!(router.observe(&unsure, PLAYING, 20), None);
        assert_eq!(router.recheck_at(), None);
    }
}
