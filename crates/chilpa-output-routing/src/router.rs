//! The switch rules, without a clock or a platform: the caller hands in each
//! listing as an [`Inventory`] of physical devices and the time.
//!
//! Two outputs are kept apart. The wanted one is the user's: a choice, the
//! lock pinned, the migration, or a chosen device that came in unlocked; it
//! is persisted, and nothing that leaves writes it. The effective one is in
//! memory only: what stands in while the wanted device is away. So a device
//! that leaves never moves what the user wants, and the lock counts in one
//! rule only, the arrival of another chosen device.
//!
//! A listing is judged once it is settled: the same devices in a listing
//! made at least the debounce after the first that showed them. So nothing
//! moves on one listing, the first after start included, and a path of a
//! device that stays (a server's node while its card is reserved) neither
//! arrives nor leaves: the device is still reached by its other paths.

use crate::identity::{is_server_stack, stack_of, Inventory};
use crate::{options_for_route, Profile, ProfileStore, Route};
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

/// Where a play goes when the device `leaving` cannot be used: the wanted
/// output when the listing has it on another device, else the first output
/// of another device. The router's departure and the facade's fallback
/// after a play that did not open both choose with it.
pub(crate) fn stand_in_for<'a>(inventory: &'a Inventory, leaving: &str, wanted: Option<&Route>) -> Option<&'a str> {
    wanted
        .filter(|wanted| wanted.device != leaving)
        .and_then(|wanted| inventory.path_for(&wanted.device, &wanted.output))
        .or_else(|| inventory.first_other(leaving))
}

/// What the router decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// The wanted device is back, or a chosen device came in unlocked: move
    /// to `to` with its own options.
    Switch {
        device: String,
        to: String,
        options: BTreeMap<String, String>,
        pause: bool,
    },
    /// The device in use left, unlocked: move to `to`, the first other
    /// output listed, with that output's own options, or the safe ones.
    FallBack {
        to: String,
        options: BTreeMap<String, String>,
        pause: bool,
    },
    /// The device in use left, and nothing moves now: it is locked, and the
    /// next play goes to the stand-in and says so, or there is nothing else.
    /// What plays pauses.
    Hold { pause: bool },
}

/// The switch rules and the profiles they read.
#[derive(Clone, Debug)]
pub struct Router {
    store: ProfileStore,
    /// What stands in while the wanted device is away.
    effective: Option<Route>,
    /// The device a play opened, when the caller said so: what the options
    /// in force belong to, what every decision is weighed against, and what
    /// leaves when nothing is wanted.
    in_use: Option<Route>,
    /// The device in use left and a hold let go of the play on it: its
    /// options stay in force, but nothing is open on it.
    released: bool,
    /// The devices of the last settled listing; `None` before the first.
    settled: Option<BTreeSet<String>>,
    /// Devices that differ from the settled ones, and when they were first
    /// seen.
    pending: Option<(BTreeSet<String>, u64)>,
    /// A device to switch to whose stack listed none of its paths yet, and
    /// whether it becomes the wanted one by arriving.
    awaiting: Option<Route>,
    /// The device a hold was said for with nothing else listed, so a
    /// listing that changes nothing says it once.
    held: Option<String>,
    debounce_ms: u64,
}

impl Router {
    /// A router over `store`, with [`DEFAULT_DEBOUNCE_MS`].
    pub fn new(store: ProfileStore) -> Self {
        Self { store, effective: None, in_use: None, released: false, settled: None, pending: None, awaiting: None, held: None, debounce_ms: DEFAULT_DEBOUNCE_MS }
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

    /// The output the user wants, and its device.
    pub fn wanted(&self) -> Option<&Route> {
        self.store.wanted()
    }

    /// What stands in while the wanted device is away.
    pub fn effective(&self) -> Option<&Route> {
        self.effective.as_ref()
    }

    /// The output plays go to: the stand-in, else the wanted one.
    pub fn chosen(&self) -> Option<&Route> {
        self.effective.as_ref().or(self.store.wanted())
    }

    /// The device a play opened, as the caller last said.
    pub fn in_use(&self) -> Option<&Route> {
        self.in_use.as_ref()
    }

    pub fn set_in_use(&mut self, in_use: Option<Route>) {
        self.in_use = in_use;
        self.released = false;
    }

    /// Whether a play holds `device` open: nothing to switch to it.
    fn open_on(&self, device: &str) -> bool {
        !self.released && self.in_use.as_ref().is_some_and(|in_use| in_use.device == device)
    }

    /// The user chose an output, or the lock pinned the one in use: it is
    /// the wanted one and the most recent choice. A device with a profile
    /// keeps its options; one without gets `profile`'s.
    pub fn chose(&mut self, profile: Profile) {
        let route = Route::new(profile.device_key.clone(), profile.output_id.clone());
        let mut profile = self.store.get(&route.device).cloned().map_or(profile, |mut kept| {
            kept.output_id = route.output.clone();
            kept
        });
        profile.chosen = true;
        self.store.remember(profile);
        self.store.set_wanted(Some(route.clone()));
        self.effective = None;
        self.awaiting = None;
        self.held = None;
        self.set_in_use(Some(route));
    }

    /// The user chose an output no listing names yet: nothing stands in
    /// any more, and the wanted one stays until the choice is named.
    pub fn drop_stand_in(&mut self) {
        self.effective = None;
        self.awaiting = None;
        self.held = None;
    }

    /// Nothing is wanted any more: what plays goes to the first output.
    pub fn forget_wanted(&mut self) {
        self.store.set_wanted(None);
        self.effective = None;
        self.awaiting = None;
        self.held = None;
    }

    /// When a listing should be made and handed in again: a change waits to
    /// be confirmed. `None` with nothing waiting.
    pub fn recheck_at(&self) -> Option<u64> {
        self.pending.as_ref().map(|(_, since)| since.saturating_add(self.debounce_ms))
    }

    /// One listing, made at `now_ms`. An incomplete one is not judged.
    pub fn observe(&mut self, inventory: &Inventory, ctx: RouteContext, now_ms: u64) -> Option<Decision> {
        if !inventory.is_complete() {
            return None;
        }
        let devices = inventory.keys();
        if self.settled.as_ref() == Some(&devices) {
            // The same devices: a path of one that waited for its stack, or
            // a sound server that answered since, as for the first listing.
            self.pending = None;
            if let Some(awaiting) = self.awaiting.clone() {
                if !inventory.contains(&awaiting.device) {
                    self.awaiting = None;
                } else if let Some(decision) = self.switch_to(&awaiting, inventory, ctx) {
                    return Some(decision);
                }
            }
            return self.departure(inventory, ctx);
        }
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
        self.awaiting = None;
        let previous = self.settled.replace(devices);
        self.judge(previous.as_ref(), inventory, ctx)
    }

    /// The rules, in order, on a settled listing that changed.
    fn judge(&mut self, previous: Option<&BTreeSet<String>>, inventory: &Inventory, ctx: RouteContext) -> Option<Decision> {
        let arrived = |device: &str| previous.is_some_and(|before| !before.contains(device)) && inventory.contains(device);
        // 1. The wanted device is back: with or without the lock or a profile.
        if let Some(wanted) = self.store.wanted().cloned() {
            if inventory.contains(&wanted.device) && (self.effective.is_some() || arrived(&wanted.device)) {
                return self.switch_to(&wanted, inventory, ctx);
            }
        }
        // 2. A chosen device came in, unlocked: the only rule the lock
        //    counts in, and the only one that writes the wanted output.
        if !ctx.locked {
            let wanted = self.store.wanted().map(|wanted| wanted.device.clone());
            let newest = self
                .store
                .profiles()
                .iter()
                .find(|profile| profile.chosen && arrived(&profile.device_key) && Some(&profile.device_key) != wanted.as_ref())
                .map(|profile| Route::new(profile.device_key.clone(), profile.output_id.clone()));
            if let Some(newest) = newest {
                if let Some(decision) = self.switch_to(&newest, inventory, ctx) {
                    return Some(decision);
                }
            }
        }
        // 3. The device in use left.
        self.departure(inventory, ctx)
    }

    /// Moves to `to.device`, by its own path or another of its paths in the
    /// same stack, and it becomes the wanted one; waits for one when its
    /// stack lists none yet. A play that opened it already, before the
    /// listing settled, is where it goes: nothing is cut or said.
    fn switch_to(&mut self, to: &Route, inventory: &Inventory, ctx: RouteContext) -> Option<Decision> {
        let Some(path) = inventory.path_for(&to.device, &to.output).map(str::to_string) else {
            self.awaiting = Some(to.clone());
            return None;
        };
        self.awaiting = None;
        self.effective = None;
        self.held = None;
        let route = Route::new(to.device.clone(), path.clone());
        if self.store.wanted() != Some(&route) {
            self.store.set_wanted(Some(route.clone()));
        }
        self.store.set_output(&to.device, &path);
        self.store.touch(&to.device);
        if self.open_on(&to.device) {
            return None;
        }
        self.set_in_use(Some(route));
        let options = options_for_route(self.store.get(&to.device).map(|profile| &profile.options));
        Some(Decision::Switch { device: to.device.clone(), to: path, options, pause: ctx.playing })
    }

    /// The device in use (the stand-in, else the wanted one, else the one a
    /// play opened) is in no path of the settled listing: the first other
    /// output stands in, and a play on the device that left pauses. A play
    /// that opened another device before the listing settled, the stand-in
    /// included, is not cut: the stand-in is only noted. A sound server
    /// that listed nothing has not answered, which says nothing about its
    /// devices. A device nobody can name has nothing to leave.
    fn departure(&mut self, inventory: &Inventory, ctx: RouteContext) -> Option<Decision> {
        let current = self
            .effective
            .clone()
            .or_else(|| self.store.wanted().cloned())
            .or_else(|| self.in_use.clone())
            .filter(|route| !route.device.is_empty())?;
        if inventory.contains(&current.device) {
            return None;
        }
        let stack = stack_of(&current.output);
        if is_server_stack(stack) && !inventory.stack_answered(stack) {
            return None;
        }
        let left_in_use = self.in_use.as_ref().is_none_or(|in_use| in_use.device == current.device);
        let Some(to) = stand_in_for(inventory, &current.device, self.store.wanted()).map(str::to_string) else {
            self.effective = None;
            if self.held.as_deref() == Some(current.device.as_str()) {
                return None;
            }
            self.held = Some(current.device);
            if !left_in_use {
                return None;
            }
            self.released = true;
            return Some(Decision::Hold { pause: ctx.playing });
        };
        self.held = None;
        let device = inventory.key_of(&to).unwrap_or_default().to_string();
        let options = options_for_route(self.store.get(&device).map(|profile| &profile.options));
        let stand_in = Route::new(device, to.clone());
        self.effective = Some(stand_in.clone());
        if !left_in_use {
            return None;
        }
        if ctx.locked {
            self.released = true;
            return Some(Decision::Hold { pause: ctx.playing });
        }
        self.set_in_use(Some(stand_in));
        Some(Decision::FallBack { to, options, pause: ctx.playing })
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
        assert_eq!(wanted(&router), Some(DAC));
    }

    #[test]
    fn a_chosen_device_that_comes_in_unlocked_wins_and_pauses_what_plays() {
        let mut router = Router::new(ProfileStore::new()).with_debounce(0);
        router.chose(dac_profile(DAC_HW));
        router.chose(Profile::new(SPEAKERS, "alsa:hw:0,0", BTreeMap::new()));
        settle(&mut router, &without_dac(), IDLE, 0);
        // The DAC is back as card 2.
        let back = inventory(&[(DEFAULT, DEFAULT), ("alsa:hw:0,0", SPEAKERS), ("alsa:hw:2,0", DAC), (DAC_NODE, DAC)]);
        let decision = settle(&mut router, &back, PLAYING, 10);
        let Some(Decision::Switch { device, to, options, pause }) = decision else { panic!("{decision:?}") };
        assert_eq!((device.as_str(), to.as_str(), pause), (DAC, "alsa:hw:2,0", true));
        assert_eq!(options.get(OPTION_DSD_MODE).map(String::as_str), Some("native"));
        assert_eq!(router.store().get(DAC).unwrap().output_id, "alsa:hw:2,0", "the profile kept the old card number");
        assert_eq!(wanted(&router), Some(DAC), "the arrival did not become the wanted output");
    }

    #[test]
    fn a_device_never_chosen_only_appears() {
        let mut router = on_the_dac(&with_dac());
        let headset = inventory(&[(DEFAULT, DEFAULT), ("alsa:hw:0,0", SPEAKERS), (DAC_HW, DAC), ("alsa:hw:2,0", HEADSET)]);
        assert_eq!(settle(&mut router, &headset, PLAYING, 10), None);
        assert_eq!(wanted(&router), Some(DAC));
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
        assert_eq!(router.effective().map(|route| route.output.as_str()), Some(DEFAULT));
        assert_eq!(wanted(&router), Some(DAC), "a device that left moved the wanted output");
    }

    #[test]
    fn the_wanted_device_is_gone_back_to_and_after_a_restart_it_is_the_output_with_no_decision() {
        let mut router = on_the_dac(&with_dac());
        assert!(matches!(settle(&mut router, &without_dac(), PLAYING, 10), Some(Decision::FallBack { .. })));
        let decision = settle(&mut router, &with_dac(), IDLE, 20);
        assert!(matches!(decision, Some(Decision::Switch { ref to, pause: false, .. }) if to == DAC_HW), "{decision:?}");
        // Chilpa restarts with the DAC plugged in: what is wanted is the output.
        let mut restarted = Router::new(router.store().clone()).with_debounce(0);
        assert_eq!(restarted.chosen().map(|route| route.output.as_str()), Some(DAC_HW));
        assert_eq!(settle(&mut restarted, &with_dac(), IDLE, 0), None);
        assert_eq!(restarted.effective(), None);
    }

    #[test]
    fn at_start_a_missing_output_is_judged_only_once_settled() {
        let mut router = Router::new(ProfileStore::new()).with_debounce(1_500);
        router.chose(dac_profile(DAC_NODE));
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
        assert_eq!(wanted(&router), Some(DAC), "the lock moved");
        assert_eq!(router.observe(&without_dac(), LOCKED, 30), None, "judged twice");
        let decision = settle(&mut router, &with_dac(), LOCKED, 40);
        assert!(matches!(decision, Some(Decision::Switch { ref to, pause: true, .. }) if to == DAC_HW), "{decision:?}");
    }

    #[test]
    fn a_device_back_before_its_node_waits_for_the_node() {
        let mut router = Router::new(ProfileStore::new()).with_debounce(0);
        router.chose(dac_profile(DAC_NODE));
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
    fn an_unjudged_listing_changes_nothing() {
        let mut router = on_the_dac(&with_dac());
        let unsure = Inventory::from_paths(vec![(DEFAULT.into(), DEFAULT.into())], false);
        assert_eq!(router.observe(&unsure, PLAYING, 10), None);
        assert_eq!(router.observe(&unsure, PLAYING, 20), None);
        assert_eq!(router.recheck_at(), None);
    }

    // Round 3: every decision is weighed against the device in use.

    #[test]
    fn a_play_already_away_from_the_device_that_left_is_not_paused() {
        for (ctx, sounding) in [(PLAYING, DEFAULT), (LOCKED, DEFAULT), (PLAYING, "alsa:hw:0,0")] {
            let mut router = Router::new(ProfileStore::new()).with_debounce(0);
            router.chose(dac_profile(DAC_HW));
            // A play opened elsewhere before the router judged anything.
            let device = if sounding == DEFAULT { DEFAULT } else { SPEAKERS };
            router.set_in_use(Some(Route::new(device, sounding)));
            assert_eq!(settle(&mut router, &without_dac(), ctx, 0), None, "{ctx:?} on {sounding}: a play not on the DAC was paused");
            assert_eq!(router.effective().map(|route| route.output.as_str()), Some(DEFAULT), "{ctx:?}: nothing stood in");
            assert_eq!(wanted(&router), Some(DAC));
        }
    }

    #[test]
    fn a_play_already_on_the_dac_that_is_back_is_not_paused() {
        let mut router = on_the_dac(&with_dac());
        assert!(matches!(settle(&mut router, &without_dac(), PLAYING, 10), Some(Decision::FallBack { .. })));
        // Back, and a play opened it before the router settled.
        assert_eq!(router.observe(&with_dac(), PLAYING, 20), None);
        router.set_in_use(Some(Route::new(DAC, DAC_HW)));
        assert_eq!(router.observe(&with_dac(), PLAYING, 20), None, "a play already on the DAC was switched");
        assert_eq!(router.effective(), None);
        assert_eq!(router.chosen().map(|route| route.output.as_str()), Some(DAC_HW));
    }
    // The routing test matrix, router layer.

    const BT: &str = "pipewire:bluez_output.fixture";

    fn wanted(router: &Router) -> Option<&str> {
        router.wanted().map(|wanted| wanted.device.as_str())
    }

    #[test]
    fn matrix_5_a_device_never_chosen_only_appears_and_gets_no_profile() {
        let mut router = on_the_dac(&with_dac());
        let headset = inventory(&[(DEFAULT, DEFAULT), ("alsa:hw:0,0", SPEAKERS), (DAC_HW, DAC), ("alsa:hw:2,0", HEADSET)]);
        assert_eq!(settle(&mut router, &headset, PLAYING, 10), None);
        assert_eq!(wanted(&router), Some(DAC));
        assert!(!router.store().contains(HEADSET), "a device nobody chose got a profile");
    }

    #[test]
    fn matrix_6_a_chosen_device_that_arrives_under_the_lock_only_appears() {
        let mut router = Router::new(ProfileStore::new()).with_debounce(0);
        router.chose(dac_profile(DAC_HW));
        router.chose(Profile::new(SPEAKERS, "alsa:hw:0,0", BTreeMap::new()));
        settle(&mut router, &without_dac(), LOCKED, 0);
        assert_eq!(settle(&mut router, &with_dac(), LOCKED, 10), None, "the lock moved");
        assert_eq!(wanted(&router), Some(SPEAKERS));
        let mut restarted = Router::new(router.store().clone()).with_debounce(0);
        settle(&mut restarted, &without_dac(), LOCKED, 0);
        assert_eq!(settle(&mut restarted, &with_dac(), LOCKED, 10), None, "the lock moved after a restart");
        assert_eq!(wanted(&restarted), Some(SPEAKERS));
        // Without the lock the chosen DAC wins.
        let mut unlocked = Router::new(router.store().clone()).with_debounce(0);
        settle(&mut unlocked, &without_dac(), IDLE, 0);
        let decision = settle(&mut unlocked, &with_dac(), PLAYING, 10);
        assert!(matches!(decision, Some(Decision::Switch { ref to, pause: true, .. }) if to == DAC_HW), "{decision:?}");
        assert_eq!(wanted(&unlocked), Some(DAC));
    }

    #[test]
    fn matrix_9_the_stand_in_that_leaves_while_the_dac_is_away_hands_on_or_holds() {
        let mut router = on_the_dac(&with_dac());
        let fell = settle(&mut router, &without_dac(), PLAYING, 10);
        assert!(matches!(fell, Some(Decision::FallBack { ref to, .. }) if to == DEFAULT), "{fell:?}");
        let speakers = inventory(&[("alsa:hw:0,0", SPEAKERS)]);
        let next = settle(&mut router, &speakers, PLAYING, 20);
        assert!(matches!(next, Some(Decision::FallBack { ref to, .. }) if to == "alsa:hw:0,0"), "{next:?}");
        assert_eq!(settle(&mut router, &inventory(&[]), PLAYING, 30), Some(Decision::Hold { pause: true }));
        assert_eq!(wanted(&router), Some(DAC), "a stand-in that left moved the wanted output");
    }

    #[test]
    fn matrix_10_another_device_that_leaves_moves_nothing() {
        let mut router = on_the_dac(&with_dac());
        let no_speakers = inventory(&[(DEFAULT, DEFAULT), (DAC_HW, DAC), (DAC_NODE, DAC)]);
        assert_eq!(settle(&mut router, &no_speakers, PLAYING, 10), None);
        assert_eq!(router.effective(), None);
    }

    #[test]
    fn matrix_23_a_server_that_publishes_by_halves_falls_back_and_goes_back_when_the_node_returns() {
        let all = inventory(&[(DEFAULT, DEFAULT), ("alsa:hw:0,0", SPEAKERS), ("pipewire:speakers-node", SPEAKERS), (BT, BT)]);
        let mut router = Router::new(ProfileStore::new()).with_debounce(0);
        router.chose(Profile::new(BT, BT, BTreeMap::new()));
        settle(&mut router, &all, IDLE, 0);
        // The server is back with the speakers' node only.
        let half = inventory(&[(DEFAULT, DEFAULT), ("alsa:hw:0,0", SPEAKERS), ("pipewire:speakers-node", SPEAKERS)]);
        assert!(matches!(settle(&mut router, &half, PLAYING, 10), Some(Decision::FallBack { .. })));
        assert_eq!(router.wanted().map(|wanted| wanted.output.as_str()), Some(BT), "the half listing moved the wanted output");
        assert_eq!(settle(&mut router, &half, PLAYING, 20), None, "judged twice");
        let back = settle(&mut router, &all, PLAYING, 30);
        assert!(matches!(back, Some(Decision::Switch { ref to, .. }) if to == BT), "{back:?}");
        assert_eq!(router.effective(), None);
    }
}
