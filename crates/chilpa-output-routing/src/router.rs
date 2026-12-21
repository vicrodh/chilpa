//! Pure hotplug output routing state machine.

use crate::{Profile, ProfileStore};
use std::collections::{BTreeMap, BTreeSet};

/// Default debounce window in milliseconds for flapping device suppression.
pub const DEFAULT_DEBOUNCE_MS: u64 = 1_500;

/// Caller-supplied playback and lock state at the moment an event is handled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RouteContext {
    /// Whether audio playback is currently active.
    pub playing: bool,
    /// Whether the user's `audio.lockDevice` setting is enabled.
    pub locked: bool,
}

/// Inputs fed into [`Router`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Complete snapshot of currently connected stable device keys.
    DevicesSeen(BTreeSet<String>),
    /// The user explicitly chose a device and its output options.
    UserChose(Profile),
}

/// Routing actions returned by [`Router::handle`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Switch to the saved profile's full output id and per-device options.
    Switch {
        to: String,
        options: BTreeMap<String, String>,
        pause: bool,
    },
    /// Fall back to the operating system's default output.
    FallBackToSystemDefault { pause: bool },
}

/// Pure, clock-free output routing state machine.
#[derive(Clone, Debug)]
pub struct Router {
    store: ProfileStore,
    active_device: Option<String>,
    seen: BTreeSet<String>,
    debounce_ms: u64,
    last_decision_ms: BTreeMap<String, u64>,
    /// A change fell inside a device's debounce window and waits to be judged.
    held: bool,
}

impl Router {
    /// Creates a router backed by `store` using [`DEFAULT_DEBOUNCE_MS`].
    pub fn new(store: ProfileStore) -> Self {
        Self {
            store,
            active_device: None,
            seen: BTreeSet::new(),
            debounce_ms: DEFAULT_DEBOUNCE_MS,
            last_decision_ms: BTreeMap::new(),
            held: false,
        }
    }

    /// Sets the debounce window in milliseconds for flapping suppression.
    pub fn with_debounce(mut self, debounce_ms: u64) -> Self {
        self.debounce_ms = debounce_ms;
        self
    }

    /// Seeds the currently active device key (for example from saved settings).
    pub fn with_active(mut self, device_key: Option<String>) -> Self {
        self.active_device = device_key;
        self
    }

    /// Seeds the initial snapshot of already-connected device keys.
    pub fn with_seen(mut self, devices: BTreeSet<String>) -> Self {
        self.seen = devices;
        self
    }

    /// Updates the currently active device key without modifying saved profiles.
    pub fn set_active_device(&mut self, device_key: Option<String>) {
        self.active_device = device_key;
    }

    /// Returns a read-only reference to the profile store.
    pub fn store(&self) -> &ProfileStore {
        &self.store
    }

    /// Returns a mutable reference to the profile store.
    pub fn store_mut(&mut self) -> &mut ProfileStore {
        &mut self.store
    }

    /// Returns the currently active device key, or `None` when on system default.
    pub fn active_device(&self) -> Option<&str> {
        self.active_device.as_deref()
    }

    /// Returns the configured debounce window in milliseconds.
    pub fn debounce_ms(&self) -> u64 {
        self.debounce_ms
    }

    /// The first snapshot after start. Nothing is known to have arrived, so
    /// the most recent choice among the devices present is the one to be
    /// on: a device the router fell back from comes back, and a device the
    /// user left for another stays left. With no saved device present and
    /// the active one gone, it falls back.
    pub fn start(&mut self, devices: BTreeSet<String>, ctx: RouteContext, now_ms: u64) -> Option<Decision> {
        self.prune_debounce(now_ms);
        self.held = false;
        let present = self.store.profiles().iter().find(|p| devices.contains(&p.device_key)).cloned();
        self.seen = devices;
        match present {
            Some(profile) if self.active_device.as_deref() == Some(profile.device_key.as_str()) => None,
            Some(profile) => {
                let key = profile.device_key.clone();
                self.active_device = Some(key.clone());
                self.store.touch(&key);
                self.record_decision(key, now_ms);
                Some(Decision::Switch { to: profile.output_id, options: profile.options, pause: ctx.playing })
            }
            None => {
                let active = self.active_device.clone()?;
                if self.seen.contains(&active) {
                    return None;
                }
                self.active_device = None;
                self.record_decision(active, now_ms);
                Some(Decision::FallBackToSystemDefault { pause: ctx.playing })
            }
        }
    }

    /// When the devices last seen should be handed in again: a change that
    /// fell inside a device's debounce window is judged once it passes.
    /// `None` when nothing was held back.
    pub fn recheck_at(&self) -> Option<u64> {
        if !self.held {
            return None;
        }
        self.last_decision_ms.values().map(|at| at.saturating_add(self.debounce_ms)).min()
    }

    /// Processes an event at caller-supplied monotonic time `now_ms`.
    pub fn handle(&mut self, event: Event, ctx: RouteContext, now_ms: u64) -> Option<Decision> {
        self.prune_debounce(now_ms);
        match event {
            Event::UserChose(profile) => {
                self.handle_user_chose(profile);
                None
            }
            Event::DevicesSeen(devices) => self.handle_devices_seen(devices, ctx, now_ms),
        }
    }

    fn handle_user_chose(&mut self, profile: Profile) {
        if !profile.is_valid() {
            self.active_device = None;
            return;
        }
        let key = profile.device_key.clone();
        self.store.remember(profile);
        self.active_device = Some(key.clone());
        self.seen.insert(key.clone());
        self.last_decision_ms.remove(&key);
    }

    fn handle_devices_seen(
        &mut self,
        devices: BTreeSet<String>,
        ctx: RouteContext,
        now_ms: u64,
    ) -> Option<Decision> {
        // Saved profiles win on arrival even when `ctx.locked` is true; unknown
        // devices never switch regardless of `ctx.locked`.
        let _ = ctx.locked;
        self.held = false;

        let mut suppressed_appearances = BTreeSet::new();
        let mut chosen_arrival: Option<Profile> = None;

        // ProfileStore keeps entries ordered most-recently-used first, giving
        // deterministic selection when multiple saved devices appear together.
        for profile in self.store.profiles() {
            let key = &profile.device_key;
            if !devices.contains(key) || self.seen.contains(key) {
                continue;
            }
            if self.active_device.as_deref() == Some(key.as_str()) {
                continue;
            }
            if self.is_debounced(key, now_ms) {
                suppressed_appearances.insert(key.clone());
                continue;
            }
            chosen_arrival = Some(profile.clone());
            break;
        }
        self.held = !suppressed_appearances.is_empty();

        if let Some(profile) = chosen_arrival {
            let key = profile.device_key.clone();
            let mut next_seen = devices;
            for suppressed in &suppressed_appearances {
                next_seen.remove(suppressed);
            }
            self.seen = next_seen;
            self.active_device = Some(key.clone());
            self.store.touch(&key);
            self.record_decision(key, now_ms);
            return Some(Decision::Switch {
                to: profile.output_id,
                options: profile.options,
                pause: ctx.playing,
            });
        }

        if let Some(active) = self.active_device.clone() {
            if !devices.contains(&active) {
                if self.is_debounced(&active, now_ms) {
                    // Keep `active` selected and in `seen` while within the debounce
                    // window so a brief drop is ignored, while a permanent removal
                    // still falls back once the window elapses.
                    let mut next_seen = devices;
                    for suppressed in &suppressed_appearances {
                        next_seen.remove(suppressed);
                    }
                    next_seen.insert(active);
                    self.seen = next_seen;
                    self.held = true;
                    return None;
                }
                let mut next_seen = devices;
                for suppressed in &suppressed_appearances {
                    next_seen.remove(suppressed);
                }
                self.seen = next_seen;
                self.active_device = None;
                self.record_decision(active, now_ms);
                return Some(Decision::FallBackToSystemDefault { pause: ctx.playing });
            }
        }

        let mut next_seen = devices;
        for suppressed in &suppressed_appearances {
            next_seen.remove(suppressed);
        }
        self.seen = next_seen;
        None
    }

    fn prune_debounce(&mut self, now_ms: u64) {
        if self.debounce_ms == 0 {
            self.last_decision_ms.clear();
            return;
        }
        self.last_decision_ms
            .retain(|_, ts| now_ms.saturating_sub(*ts) < self.debounce_ms);
    }

    fn is_debounced(&self, device_key: &str, now_ms: u64) -> bool {
        if self.debounce_ms == 0 {
            return false;
        }
        self.last_decision_ms
            .get(device_key)
            .is_some_and(|ts| now_ms.saturating_sub(*ts) < self.debounce_ms)
    }

    fn record_decision(&mut self, device_key: String, now_ms: u64) {
        if self.debounce_ms > 0 {
            self.last_decision_ms.insert(device_key, now_ms);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OPTION_DSD_MODE, OPTION_EXCLUSIVE, OPTION_FORCE_RATE, OPTION_RESERVE};

    fn devices(keys: &[&str]) -> BTreeSet<String> {
        keys.iter().map(|k| (*k).to_string()).collect()
    }

    fn dac_profile(key: &str, output_id: &str) -> Profile {
        Profile::new(key, output_id, BTreeMap::new())
            .with_option(OPTION_EXCLUSIVE, "true")
            .with_option(OPTION_RESERVE, "true")
            .with_option(OPTION_DSD_MODE, "native")
    }

    #[test]
    fn active_device_disappearing_while_playing_falls_back_and_pauses() {
        let dac = dac_profile("usb-dac", "alsa:hw:1,0");
        let mut store = ProfileStore::new();
        store.remember(dac);

        let mut router = Router::new(store)
            .with_active(Some("usb-dac".into()))
            .with_seen(devices(&["speakers", "usb-dac"]));

        let decision = router.handle(
            Event::DevicesSeen(devices(&["speakers"])),
            RouteContext { playing: true, locked: false },
            1_000,
        );
        assert_eq!(decision, Some(Decision::FallBackToSystemDefault { pause: true }));
        assert_eq!(router.active_device(), None);
    }

    #[test]
    fn active_device_disappearing_while_paused_falls_back_without_pausing() {
        let dac = dac_profile("usb-dac", "alsa:hw:1,0");
        let mut store = ProfileStore::new();
        store.remember(dac);

        let mut router = Router::new(store)
            .with_active(Some("usb-dac".into()))
            .with_seen(devices(&["speakers", "usb-dac"]));

        let decision = router.handle(
            Event::DevicesSeen(devices(&["speakers"])),
            RouteContext { playing: false, locked: false },
            1_000,
        );
        assert_eq!(decision, Some(Decision::FallBackToSystemDefault { pause: false }));
        assert_eq!(router.active_device(), None);
    }

    #[test]
    fn saved_profile_appearing_switches_and_pauses_when_playing() {
        let dac = dac_profile("usb-dac", "alsa:hw:1,0");
        let mut store = ProfileStore::new();
        store.remember(dac.clone());

        let mut router = Router::new(store).with_seen(devices(&["speakers"]));

        let decision = router.handle(
            Event::DevicesSeen(devices(&["speakers", "usb-dac"])),
            RouteContext { playing: true, locked: false },
            2_000,
        );
        assert_eq!(
            decision,
            Some(Decision::Switch {
                to: "alsa:hw:1,0".into(),
                options: dac.options,
                pause: true,
            })
        );
        assert_eq!(router.active_device(), Some("usb-dac"));
    }

    #[test]
    fn saved_profile_appearing_while_idle_switches_without_pausing() {
        let dac = dac_profile("usb-dac", "pipewire:alsa_output.usb-dac");
        let mut store = ProfileStore::new();
        store.remember(dac.clone());

        let mut router = Router::new(store).with_seen(devices(&["speakers"]));

        let decision = router.handle(
            Event::DevicesSeen(devices(&["speakers", "usb-dac"])),
            RouteContext { playing: false, locked: false },
            2_000,
        );
        assert_eq!(
            decision,
            Some(Decision::Switch {
                to: "pipewire:alsa_output.usb-dac".into(),
                options: dac.options,
                pause: false,
            })
        );
    }

    #[test]
    fn saved_profile_wins_even_when_lock_device_is_enabled() {
        let dac = dac_profile("usb-dac", "alsa:hw:2,0");
        let mut store = ProfileStore::new();
        store.remember(dac.clone());

        let mut router = Router::new(store)
            .with_active(Some("speakers".into()))
            .with_seen(devices(&["speakers"]));

        let decision = router.handle(
            Event::DevicesSeen(devices(&["speakers", "usb-dac"])),
            RouteContext { playing: true, locked: true },
            3_000,
        );
        assert_eq!(
            decision,
            Some(Decision::Switch {
                to: "alsa:hw:2,0".into(),
                options: dac.options,
                pause: true,
            })
        );
        assert_eq!(router.active_device(), Some("usb-dac"));
    }

    #[test]
    fn unknown_new_device_changes_nothing() {
        let mut router = Router::new(ProfileStore::new())
            .with_active(Some("speakers".into()))
            .with_seen(devices(&["speakers"]));

        let unlocked = router.handle(
            Event::DevicesSeen(devices(&["speakers", "hdmi-monitor"])),
            RouteContext { playing: true, locked: false },
            1_000,
        );
        assert_eq!(unlocked, None);
        assert_eq!(router.active_device(), Some("speakers"));

        let locked = router.handle(
            Event::DevicesSeen(devices(&["speakers", "hdmi-monitor", "usb-headset"])),
            RouteContext { playing: true, locked: true },
            5_000,
        );
        assert_eq!(locked, None);
        assert_eq!(router.active_device(), Some("speakers"));
    }

    #[test]
    fn user_chose_saves_profile_and_drives_future_unplug_and_plug_back() {
        let mut router = Router::new(ProfileStore::new()).with_seen(devices(&["speakers", "usb-dac"]));
        let chosen = Profile::new("usb-dac", "pipewire:alsa_output.usb-dac", BTreeMap::new())
            .with_option(OPTION_FORCE_RATE, "true");

        let chose_decision = router.handle(
            Event::UserChose(chosen.clone()),
            RouteContext { playing: true, locked: false },
            1_000,
        );
        assert_eq!(chose_decision, None);
        assert_eq!(router.active_device(), Some("usb-dac"));
        assert_eq!(router.store().get("usb-dac"), Some(&chosen));

        // Unplugging the chosen device falls back and pauses.
        let unplug = router.handle(
            Event::DevicesSeen(devices(&["speakers"])),
            RouteContext { playing: true, locked: false },
            1_200,
        );
        assert_eq!(unplug, Some(Decision::FallBackToSystemDefault { pause: true }));

        // Replugging after debounce restores the saved output and options.
        let plugged_back = router.handle(
            Event::DevicesSeen(devices(&["speakers", "usb-dac"])),
            RouteContext { playing: false, locked: false },
            3_000,
        );
        assert_eq!(
            plugged_back,
            Some(Decision::Switch {
                to: "pipewire:alsa_output.usb-dac".into(),
                options: chosen.options,
                pause: false,
            })
        );
    }

    #[test]
    fn debounce_produces_one_decision_when_connecting_device_flaps() {
        let dac = dac_profile("usb-dac", "alsa:hw:1,0");
        let mut store = ProfileStore::new();
        store.remember(dac.clone());

        let mut router = Router::new(store)
            .with_debounce(1_500)
            .with_seen(devices(&["speakers"]));
        let ctx = RouteContext { playing: true, locked: false };

        let d1 = router.handle(Event::DevicesSeen(devices(&["speakers", "usb-dac"])), ctx, 1_000);
        let d2 = router.handle(Event::DevicesSeen(devices(&["speakers"])), ctx, 1_300);
        let d3 = router.handle(Event::DevicesSeen(devices(&["speakers", "usb-dac"])), ctx, 1_600);
        let d4 = router.handle(Event::DevicesSeen(devices(&["speakers"])), ctx, 2_000);
        let d5 = router.handle(Event::DevicesSeen(devices(&["speakers", "usb-dac"])), ctx, 2_400);

        let decisions: Vec<_> = [d1, d2, d3, d4, d5].into_iter().flatten().collect();
        assert_eq!(
            decisions,
            vec![Decision::Switch {
                to: "alsa:hw:1,0".into(),
                options: dac.options,
                pause: true,
            }]
        );
        assert_eq!(router.active_device(), Some("usb-dac"));
    }

    #[test]
    fn debounce_produces_one_decision_when_disconnecting_device_flaps_and_recovers_after_window() {
        let dac = dac_profile("usb-dac", "alsa:hw:1,0");
        let mut store = ProfileStore::new();
        store.remember(dac.clone());

        let mut router = Router::new(store)
            .with_debounce(1_500)
            .with_active(Some("usb-dac".into()))
            .with_seen(devices(&["speakers", "usb-dac"]));
        let ctx = RouteContext { playing: true, locked: false };

        // Initial disconnect triggers fallback.
        let d1 = router.handle(Event::DevicesSeen(devices(&["speakers"])), ctx, 1_000);
        assert_eq!(d1, Some(Decision::FallBackToSystemDefault { pause: true }));

        // Rapid bounce within 1500 ms is suppressed.
        let d2 = router.handle(Event::DevicesSeen(devices(&["speakers", "usb-dac"])), ctx, 1_400);
        let d3 = router.handle(Event::DevicesSeen(devices(&["speakers"])), ctx, 1_800);
        assert_eq!(d2, None);
        assert_eq!(d3, None);

        // Once the debounce window elapses (>= 2500 ms), reconnecting switches back.
        let d4 = router.handle(Event::DevicesSeen(devices(&["speakers", "usb-dac"])), ctx, 2_500);
        assert_eq!(
            d4,
            Some(Decision::Switch {
                to: "alsa:hw:1,0".into(),
                options: dac.options,
                pause: true,
            })
        );
    }

    #[test]
    fn debounce_is_scoped_per_device_key() {
        let dac_a = dac_profile("dac-a", "alsa:hw:1,0");
        let dac_b = dac_profile("dac-b", "alsa:hw:2,0");
        let mut store = ProfileStore::new();
        store.remember(dac_a);
        store.remember(dac_b.clone());

        let mut router = Router::new(store)
            .with_debounce(1_500)
            .with_seen(devices(&["speakers"]));
        let ctx = RouteContext { playing: true, locked: false };

        assert!(router
            .handle(Event::DevicesSeen(devices(&["speakers", "dac-a"])), ctx, 1_000)
            .is_some());

        // A different saved device arriving 200 ms later is not blocked by dac-a's debounce.
        let decision = router.handle(
            Event::DevicesSeen(devices(&["speakers", "dac-a", "dac-b"])),
            ctx,
            1_200,
        );
        assert_eq!(
            decision,
            Some(Decision::Switch {
                to: "alsa:hw:2,0".into(),
                options: dac_b.options,
                pause: true,
            })
        );
    }

    #[test]
    fn debounce_does_not_suppress_first_event_at_timestamp_zero() {
        let dac = dac_profile("usb-dac", "alsa:hw:1,0");
        let mut store = ProfileStore::new();
        store.remember(dac.clone());

        let mut router = Router::new(store).with_seen(devices(&["speakers"]));
        let decision = router.handle(
            Event::DevicesSeen(devices(&["speakers", "usb-dac"])),
            RouteContext { playing: false, locked: false },
            0,
        );
        assert_eq!(
            decision,
            Some(Decision::Switch {
                to: "alsa:hw:1,0".into(),
                options: dac.options,
                pause: false,
            })
        );
    }

    #[test]
    fn active_device_already_present_on_first_snapshot_emits_nothing() {
        let dac = dac_profile("usb-dac", "alsa:hw:1,0");
        let mut store = ProfileStore::new();
        store.remember(dac);

        let mut router = Router::new(store).with_active(Some("usb-dac".into()));
        let decision = router.handle(
            Event::DevicesSeen(devices(&["speakers", "usb-dac"])),
            RouteContext { playing: true, locked: false },
            100,
        );
        assert_eq!(decision, None);
        assert_eq!(router.active_device(), Some("usb-dac"));
    }

    #[test]
    fn a_change_held_back_says_when_to_judge_it_again() {
        let mut store = ProfileStore::new();
        store.remember(dac_profile("usb-dac", "alsa:hw:1,0"));
        let mut router = Router::new(store).with_debounce(1_500).with_seen(devices(&["speakers"]));
        let ctx = RouteContext { playing: true, locked: false };
        assert!(router.handle(Event::DevicesSeen(devices(&["speakers", "usb-dac"])), ctx, 1_000).is_some());
        assert_eq!(router.recheck_at(), None, "nothing was held back yet");
        assert_eq!(router.handle(Event::DevicesSeen(devices(&["speakers"])), ctx, 1_300), None);
        assert_eq!(router.recheck_at(), Some(2_500));
        assert_eq!(
            router.handle(Event::DevicesSeen(devices(&["speakers"])), ctx, 2_500),
            Some(Decision::FallBackToSystemDefault { pause: true })
        );
        assert_eq!(router.recheck_at(), None);
    }

    #[test]
    fn at_start_the_most_recent_choice_present_wins() {
        let ctx = RouteContext::default();
        let mut store = ProfileStore::new();
        store.remember(Profile::new("speakers", "pipewire:speakers", BTreeMap::new()));
        store.remember(dac_profile("usb-dac", "alsa:hw:1,0"));
        // The router fell back from the DAC; Chilpa closed on the default and opens with the DAC back.
        let mut router = Router::new(store.clone()).with_active(Some("default".into()));
        let decision = router.start(devices(&["default", "speakers", "usb-dac"]), ctx, 0);
        assert!(matches!(decision, Some(Decision::Switch { ref to, .. }) if to == "alsa:hw:1,0"), "{decision:?}");
        // The user chose the speakers last, with the DAC there: they stay.
        store.remember(Profile::new("speakers", "pipewire:speakers", BTreeMap::new()));
        let mut router = Router::new(store.clone()).with_active(Some("speakers".into()));
        assert_eq!(router.start(devices(&["default", "speakers", "usb-dac"]), ctx, 0), None);
        // Nothing saved is present and the device in use is gone: back to the default.
        let mut router = Router::new(store).with_active(Some("usb-dac".into()));
        assert_eq!(router.start(devices(&["default"]), ctx, 0), Some(Decision::FallBackToSystemDefault { pause: false }));
        assert_eq!(router.active_device(), None);
        // A device nothing knows changes nothing; arrivals after start still switch.
        let mut router = Router::new(ProfileStore::new()).with_active(Some("default".into()));
        assert_eq!(router.start(devices(&["default", "hdmi"]), ctx, 0), None);
    }

    #[test]
    fn permanent_unplug_right_after_connect_falls_back_once_debounce_elapses() {
        let dac = dac_profile("usb-dac", "alsa:hw:1,0");
        let mut store = ProfileStore::new();
        store.remember(dac);

        let mut router = Router::new(store)
            .with_debounce(1_500)
            .with_seen(devices(&["speakers"]));
        let ctx = RouteContext { playing: true, locked: false };

        assert!(router
            .handle(Event::DevicesSeen(devices(&["speakers", "usb-dac"])), ctx, 1_000)
            .is_some());
        // Suppressed during debounce.
        assert_eq!(
            router.handle(Event::DevicesSeen(devices(&["speakers"])), ctx, 1_500),
            None
        );
        // Falls back once the window elapses and the device is still missing.
        assert_eq!(
            router.handle(Event::DevicesSeen(devices(&["speakers"])), ctx, 2_500),
            Some(Decision::FallBackToSystemDefault { pause: true })
        );
        assert_eq!(router.active_device(), None);
    }
}
