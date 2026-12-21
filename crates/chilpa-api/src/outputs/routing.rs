//! Output profiles per physical device, composed with the outputs as listed
//! and the setters that already apply a choice. The rules, the devices'
//! identities and the state kept between polls live in
//! `chilpa-output-routing`; these are the `Chilpa` methods that call it.
//!
//! The options in force (exclusive, reserve, forced rate, DSD delivery)
//! belong to one device at a time, the one they were last put in force
//! for. Whenever another device is opened, by a choice, a device that comes
//! or goes, or a play that falls back, that device's profile goes in force,
//! or the safe options, and the device they belonged to keeps them in its
//! profile first. So nothing the user set is lost, and no device opens with
//! another's options.

use super::listing::Found;
use super::{FORCE_RATE, RESERVE};
use chilpa_core::settings::Settings;
use chilpa_output_routing::{
    now_ms, routable, Decision, RouteContext, OPTION_DSD_MODE, OPTION_EXCLUSIVE, OPTION_FORCE_RATE, OPTION_RESERVE,
    REFRESH_DELAY_MS,
};
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

/// The four per-device options as `settings` hold them, each whole: one
/// never set is read with the value it plays with, Linux's implicit DoP
/// included.
pub(crate) fn options_in_force(settings: &Settings) -> BTreeMap<String, String> {
    let flag = |key: &str| (settings.window.get(key).map(String::as_str) == Some("true")).to_string();
    [
        (OPTION_EXCLUSIVE, flag(OPTION_EXCLUSIVE)),
        (OPTION_RESERVE, flag(RESERVE)),
        (OPTION_FORCE_RATE, flag(FORCE_RATE)),
        (OPTION_DSD_MODE, crate::queue::dsd_mode_of(settings).key().to_string()),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value))
    .collect()
}

impl crate::Chilpa {
    /// The output a play holds now, if one does.
    fn open_output(&self) -> Option<String> {
        self.audio_output.route.as_ref().filter(|_| self.now.playing).map(|route| route.device.clone())
    }

    /// The output to open again when an option changes: the one a play
    /// holds, else the chosen one. On a Mac that takes a DAC alone the
    /// first output listed is the speakers by then.
    pub(crate) fn output_in_use(&self) -> String {
        self.open_output().unwrap_or_else(|| self.chosen_output().0)
    }

    /// The device the options in force belong to, and the output it was
    /// reached by: the one they were last put in force for, or else the
    /// output in use. Never the system's default of the moment when another
    /// device holds the play: a Mac that takes a DAC alone moves its
    /// default to the speakers.
    fn options_owner(&mut self, settings: &Settings, found: &Found) -> Option<(String, String)> {
        if let Some((device, output)) = self.routing.owner() {
            return Some((device.to_string(), output.to_string()));
        }
        if let Some(open) = self.open_output() {
            return Some((self.routing.device_now(&open, &found.devices)?, open));
        }
        let output = if settings.output.is_empty() { self.device_or_first() } else { settings.output.clone() };
        Some((self.routing.device_chosen(&output, &found.devices)?, output))
    }

    /// Puts the options of the device `output` reaches in `settings`, when
    /// the ones there belong to another device: its profile's, or the safe
    /// value of each it has none for. The device they belonged to keeps them
    /// first. Says which options changed. File capture changes nothing.
    fn options_follow(&mut self, output: &str, settings: &mut Settings) -> Vec<String> {
        if !routable(output) {
            return Vec::new();
        }
        let found = self.outputs_listing.found();
        let Some(device) = self.routing.device_now(output, &found.devices) else { return Vec::new() };
        let owner = self.options_owner(settings, &found);
        self.routing.set_owner(device.clone(), output);
        let in_force = options_in_force(settings);
        match owner {
            Some((owner, _)) if owner == device => return Vec::new(),
            Some((owner, owner_output)) => self.routing.seed(&owner, &owner_output, in_force.clone()),
            None => {}
        }
        let wanted = self.routing.options_for(Some(&device));
        let changed: Vec<String> = wanted.iter().filter(|(key, value)| in_force.get(*key) != Some(*value)).map(|(key, _)| key.clone()).collect();
        for key in &changed {
            settings.window.insert(key.clone(), wanted[key].clone());
        }
        changed
    }

    /// Hands the options that changed to whoever acts on them now; the rest
    /// is read when an output opens.
    fn apply_options(&mut self, changed: &[String], settings: &Settings) {
        let flag = |key: &str| settings.window.get(key).map(String::as_str) == Some("true");
        for key in changed {
            match key.as_str() {
                OPTION_EXCLUSIVE => {
                    if let Some(player) = &self.player {
                        player.set_exclusive(flag(OPTION_EXCLUSIVE));
                    }
                }
                OPTION_RESERVE => chilpa_core::backends::set_reserving(flag(RESERVE)),
                OPTION_FORCE_RATE => chilpa_core::backends::set_forcing_rate(flag(FORCE_RATE)),
                OPTION_DSD_MODE => {
                    if let Some(player) = &self.player {
                        player.set_dsd_mode(crate::queue::dsd_mode_of(settings));
                    }
                }
                _ => {}
            }
        }
        if !changed.is_empty() {
            self.apply_volume();
        }
    }

    /// The one way to another output: a choice in the window and a device
    /// that comes or goes both take it. The settings are read and written
    /// once: the output, and the options of the device it reaches. What
    /// plays then moves once. Gives back the options in force after.
    pub(crate) fn move_to_output(&mut self, output: &str) -> BTreeMap<String, String> {
        let mut settings = chilpa_core::settings::load();
        let changed = self.options_follow(output, &mut settings);
        let before = if settings.output.is_empty() { self.device_or_first() } else { settings.output.clone() };
        if before != output {
            self.reset_channel_consent();
        }
        settings.output = output.to_string();
        // If it cannot be saved, the session carries on, as for `remember`.
        let _ = chilpa_core::settings::save(&settings);
        self.apply_options(&changed, &settings);
        self.output_remembered(output);
        self.apply_playback_options(false);
        self.move_output(output, false);
        options_in_force(&settings)
    }

    /// A play opens `output`: the options of the device it reaches go in
    /// force first, when they are not already. Nothing is read from disk
    /// when the device is the one they belong to.
    pub(crate) fn options_for_play(&mut self, output: &str) {
        if !routable(output) {
            return;
        }
        let found = self.outputs_listing.found();
        let device = self.routing.device_now(output, &found.devices);
        if device.is_some() && self.routing.owner().map(|(owner, _)| owner) == device.as_deref() {
            return;
        }
        let mut settings = chilpa_core::settings::load();
        let changed = self.options_follow(output, &mut settings);
        if !changed.is_empty() {
            let _ = chilpa_core::settings::save(&settings);
            self.apply_options(&changed, &settings);
        }
    }

    /// The remembered output changed: the router follows which device it
    /// reaches.
    pub(crate) fn output_remembered(&mut self, output: &str) {
        let found = self.outputs_listing.found();
        let device = if routable(output) { self.routing.device_now(output, &found.devices) } else { None };
        self.routing.set_active(output, device);
    }

    /// The user chose this output, already moved to, or a lock pinned it:
    /// it becomes the most recent choice, with the options it plays with.
    pub(crate) fn output_chosen(&mut self, output: &str, in_force: BTreeMap<String, String>) {
        if !routable(output) {
            return;
        }
        let found = self.outputs_listing.found();
        let Some(device) = self.routing.device_now(output, &found.devices) else { return };
        self.routing.set_owner(device.clone(), output);
        self.routing.chose(&device, output, in_force);
    }

    /// The user changed an option: the profile of the device the options
    /// belong to follows, without becoming a more recent choice. Nothing is
    /// kept while the file capture is the output.
    pub(crate) fn profile_option_changed(&mut self) {
        let settings = chilpa_core::settings::load();
        if !routable(&self.output_in_use()) {
            return;
        }
        let found = self.outputs_listing.found();
        let Some((device, output)) = self.options_owner(&settings, &found) else { return };
        if !routable(&output) {
            return;
        }
        self.routing.set_owner(device.clone(), &output);
        self.routing.keep_options(&device, &output, options_in_force(&settings));
    }

    /// The refresh button beside the output device, as QBZ's
    /// (`settings_qt.rs`, `refresh_devices`): a play that holds the device
    /// lets go of it, paused and keeping its place, and the outputs are
    /// listed once a sound server had time to publish the card again.
    pub fn refresh_outputs(&mut self) {
        self.hold_for_switch(false);
        self.routing.list_after(now_ms(), REFRESH_DELAY_MS);
    }

    /// From the poll: a listing is asked for when device events settled, a
    /// change waits to be confirmed or the refresh button's wait is over;
    /// each listing published is judged by the router, and its decision is
    /// applied. A few comparisons when nothing happened.
    pub(crate) fn advance_output_routing(&mut self) {
        let now = now_ms();
        if self.routing.wants_listing(now) {
            self.outputs_listing.ask();
        }
        if !self.routing.follows() || !self.routing.take_publication(self.outputs_listing.published()) {
            return;
        }
        let found = self.outputs_listing.found();
        if !found.listed {
            return;
        }
        if !self.routing.started() {
            self.start_routing(&found);
        }
        let context = self.route_context();
        if let Some(decision) = self.routing.observe(&found.devices, context, now) {
            self.apply_route(decision);
        }
    }

    /// The first listing: the router learns the device the remembered output
    /// was chosen for, and the options in force are kept as the profile of
    /// the device in use before anything moves. Then the machine's devices
    /// are watched.
    fn start_routing(&mut self, found: &Found) {
        let settings = chilpa_core::settings::load();
        if routable(&settings.output) {
            let device = self.routing.device_chosen(&settings.output, &found.devices);
            self.routing.set_active(&settings.output, device);
        }
        if let Some((device, output)) = self.options_owner(&settings, found).filter(|(_, output)| routable(output)) {
            self.routing.seed(&device, &output, options_in_force(&settings));
            self.routing.set_owner(device, &output);
        }
        self.routing.start();
    }

    /// Whether a switch would cut a play: it sounds, or it stopped on a
    /// failure nobody has stopped or replaced since. Notices are not
    /// failures, and a stopped play stays stopped. A cast is never touched.
    fn route_context(&self) -> RouteContext {
        let sounding = self.now.playing && !self.now.paused;
        let failed = !self.now.playing && !self.queue.is_empty() && self.routing.failed_on().is_some();
        RouteContext { playing: !self.casting.active() && (sounding || failed), locked: self.device_locked() }
    }

    /// Before the output changes under a play: nothing keeps sounding on
    /// the old output or starts on the new one. A paused play lets go of
    /// its player and keeps its place, as for a plugin update; one the
    /// departed device failed is kept paused where it stopped. Play picks
    /// either up on the new output.
    pub(crate) fn hold_for_switch(&mut self, pause: bool) {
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
            self.routing.play_cleared();
        }
    }

    /// Applies what the router decided, and says it.
    fn apply_route(&mut self, decision: Decision) {
        let (output, pause, said) = match decision {
            Decision::Switch { to, pause, .. } => {
                let said = chilpa_i18n::t_args("Output switched to {}.", &[&self.output_names(&to).0]);
                (Some(to), pause, said)
            }
            Decision::FallBack { to, pause, .. } => {
                let said = chilpa_i18n::t_args("The output was disconnected; switched to {}.", &[&self.output_names(&to).0]);
                (Some(to), pause, said)
            }
            Decision::Hold { pause } => (None, pause, chilpa_i18n::t("The output was disconnected.")),
        };
        chilpa_core::trace_playback("facade", "output_routed", format_args!("to={output:?} pause={pause}"));
        self.hold_for_switch(pause);
        if let Some(output) = output {
            self.move_to_output(&output);
        }
        self.now.error = said;
    }
}
