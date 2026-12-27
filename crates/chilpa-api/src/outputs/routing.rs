//! Output profiles per physical device, composed with the outputs as listed
//! and the setters that already apply a choice. The rules, the devices'
//! identities and the state itself live in `chilpa-output-routing`; these
//! are the `Chilpa` methods that call it.
//!
//! The session is where the wanted output, the stand-in, the lock and the
//! options in force are read from; the settings keys they used to live in
//! are written behind it, off this thread. The options in force are those
//! of the device in use: the one a play opened, else the chosen one. When
//! another device is opened, by a choice, a device that comes or goes, or
//! a play that falls back, its profile goes in force, or the safe options.

use chilpa_core::settings::Settings;
use chilpa_output_routing::{
    now_ms, Decision, Legacy, Mirror, RouteContext, Session, ALLOWED_OPTION_KEYS, LOCK_KEY, OPTION_CHANNEL_MODE, OPTION_DSD_MODE,
    OPTION_EXCLUSIVE, OPTION_FORCE_RATE, OPTION_HW_VOLUME, OPTION_RESERVE, REFRESH_DELAY_MS,
};
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// The hardware volume's key before it moved to Audio.
const LEGACY_HARDWARE: &str = "advanced.hwVolume";

/// What the settings held before profiles existed: the remembered output,
/// the lock, and the per-device options each whole, read as they played
/// (Linux's implicit DoP included).
pub(crate) fn legacy_of(settings: &Settings) -> Legacy {
    let window = &settings.window;
    let flag = |key: &str| (window.get(key).map(String::as_str) == Some("true")).to_string();
    let hardware = window.get(OPTION_HW_VOLUME).or_else(|| window.get(LEGACY_HARDWARE)).is_some_and(|v| v == "true");
    let options = [
        (OPTION_EXCLUSIVE, flag(OPTION_EXCLUSIVE)),
        (OPTION_RESERVE, flag(OPTION_RESERVE)),
        (OPTION_FORCE_RATE, flag(OPTION_FORCE_RATE)),
        (OPTION_DSD_MODE, crate::queue::dsd_mode_of(settings).key().to_string()),
        (OPTION_HW_VOLUME, hardware.to_string()),
        (OPTION_CHANNEL_MODE, window.get(OPTION_CHANNEL_MODE).cloned().unwrap_or_else(|| "original".into())),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value))
    .collect();
    let explicit = ALLOWED_OPTION_KEYS.iter().any(|key| window.contains_key(*key)) || window.contains_key(LEGACY_HARDWARE);
    Legacy { output: settings.output.clone(), options, locked: flag(LOCK_KEY) == "true", explicit }
}

impl crate::Chilpa {
    /// Follows the outputs with `session`, from what the settings hold now.
    /// The settings keys the session owns are written behind it, by its
    /// writer's thread.
    pub(crate) fn begin_routing(&mut self, mut session: Session) {
        let mirror: Mirror = Arc::new(|key: &str, value: &str| {
            if let Err(error) = chilpa_core::settings::update_value(key, |_| Ok((value.to_string(), ()))) {
                eprintln!("output setting {key} could not be saved: {error}");
            }
        });
        session.begin(legacy_of(&chilpa_core::settings::load()), Some(mirror));
        self.routing = session;
    }

    /// The output a play holds now, if one does.
    fn open_output(&self) -> Option<String> {
        self.audio_output.route.as_ref().filter(|_| self.now.playing).map(|route| route.device.clone())
    }

    /// The output in use: the one a play holds, else the chosen one. On a
    /// Mac that takes a DAC alone the first output listed is the speakers
    /// by then.
    pub(crate) fn output_in_use(&self) -> String {
        self.open_output().unwrap_or_else(|| self.chosen_output().0)
    }

    /// Hands the options that changed to whoever acts on them now; the rest
    /// is read when an output opens.
    fn apply_options(&mut self, changed: &[String]) {
        for key in changed {
            match key.as_str() {
                OPTION_EXCLUSIVE => {
                    if let Some(player) = &self.player {
                        player.set_exclusive(self.exclusive());
                    }
                }
                OPTION_RESERVE => chilpa_core::backends::set_reserving(self.reserving()),
                OPTION_FORCE_RATE => chilpa_core::backends::set_forcing_rate(self.forcing_rate()),
                OPTION_DSD_MODE => {
                    if let Some(player) = &self.player {
                        player.set_dsd_mode(self.dsd_mode());
                    }
                }
                OPTION_CHANNEL_MODE => {
                    if let Some(player) = &self.player {
                        player.set_stereo_downmix(self.stereo_downmix_enabled());
                    }
                }
                _ => {}
            }
        }
        if !changed.is_empty() {
            self.apply_volume();
        }
    }

    /// Every option, as the session holds them now.
    pub(crate) fn apply_all_options(&mut self) {
        let all: Vec<String> = ALLOWED_OPTION_KEYS.iter().map(|key| (*key).to_string()).collect();
        self.apply_options(&all);
    }

    /// A device came or went: what plays moves to `output`, with the
    /// options of the device it reaches. Only memory changes; the user's
    /// choice and the settings stay as they are.
    fn follow_route(&mut self, output: &str) {
        if self.output_in_use() != output {
            self.reset_channel_consent();
        }
        let found = self.outputs_listing.found();
        let changed = self.routing.use_output(output, &found.devices);
        self.apply_options(&changed);
        self.apply_playback_options(false);
        self.move_output(output, false);
    }

    /// The user chose `output`, or the lock pinned it: it is the wanted
    /// output from now on, with its own profile or the safe options. A play
    /// waiting for a listing moves there; says whether one did.
    pub(crate) fn choose_output(&mut self, output: &str) -> bool {
        if self.chosen_output().0 != output {
            self.reset_channel_consent();
        }
        let found = self.outputs_listing.found();
        let changed = self.routing.choose(output, &found.devices);
        self.apply_options(&changed);
        self.move_awaited_play(output)
    }

    /// A play opens `output`: the options of the device it reaches go in
    /// force first, when they are not already.
    pub(crate) fn options_for_play(&mut self, output: &str) {
        let found = self.outputs_listing.found();
        let changed = self.routing.use_output(output, &found.devices);
        self.apply_options(&changed);
    }

    /// The user changed an option: it goes to the profile of the device in
    /// use, without becoming a more recent choice, and is in force at once.
    /// Whoever acts on it is told by the caller.
    pub(crate) fn put_route_option(&mut self, key: &str, value: &str) {
        let output = self.output_in_use();
        let found = self.outputs_listing.found();
        let changed = self.routing.use_output(&output, &found.devices);
        self.apply_options(&changed);
        self.routing.set_option(key, value);
    }

    /// `put_route_option`, and whoever acts on the option is told.
    pub(crate) fn set_route_option(&mut self, key: &str, value: &str) {
        self.put_route_option(key, value);
        self.apply_options(&[key.to_string()]);
    }

    /// The refresh button beside the output device, as QBZ's
    /// (`settings_qt.rs`, `refresh_devices`): a play that holds the device
    /// lets go of it, paused and keeping its place, and the outputs are
    /// listed once a sound server had time to publish the card again.
    pub fn refresh_outputs(&mut self) {
        self.hold_for_switch(false);
        self.routing.list_after(now_ms(), REFRESH_DELAY_MS);
    }

    /// From the poll: a play that did not open is judged by the listing it
    /// waits for; a listing is asked for when device events settled, a
    /// change waits to be confirmed or the refresh button's wait is over;
    /// each listing published is judged by the router, and its decision is
    /// applied. A few comparisons when nothing happened.
    pub(crate) fn advance_output_routing(&mut self) {
        if self.routing.take_late_load() {
            self.apply_all_options();
            chilpa_core::backends::set_output_locked(self.device_locked());
        }
        // Before the router judges the same listing, so it finds the play
        // where it went on.
        self.advance_awaited_play();
        let now = now_ms();
        if self.routing.wants_listing(now) {
            self.outputs_listing.ask();
        }
        if let Some(notice) = self.routing.take_watch_notice() {
            eprintln!("{notice}");
        }
        if !self.routing.follows() || !self.routing.take_publication(self.outputs_listing.published()) {
            return;
        }
        let found = self.outputs_listing.found();
        if !found.listed {
            return;
        }
        if !self.routing.started() {
            self.routing.start();
            // A play opened before the first listing keeps the device it
            // opened: the router weighs its decisions against it.
            let output = self.routing.in_use_output().unwrap_or_else(|| self.output_in_use());
            let changed = self.routing.use_output(&output, &found.devices);
            self.apply_options(&changed);
        }
        // A choice no listing named before is named by this one.
        let changed = self.routing.resolve_choice(&found.devices);
        self.apply_options(&changed);
        let context = self.route_context();
        if let Some(decision) = self.routing.observe(&found.devices, context, now) {
            self.apply_route(decision);
        }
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
    /// departed device failed, or one with no player, is kept paused where
    /// it stopped. Play picks either up on the new output.
    pub(crate) fn hold_for_switch(&mut self, pause: bool) {
        if self.casting.active() || self.queue.is_empty() || (!self.now.playing && !pause) {
            return;
        }
        // It may have ended or failed unread. Ended, there is nothing to
        // hold; failed, it waits where it stopped.
        let played = self.now.playing;
        self.catch_up();
        if played && !self.now.playing && self.routing.failed_on().is_none() { return; }
        if self.now.playing && !self.now.paused {
            self.set_paused(true);
        }
        if self.now.playing && self.now.paused && self.player.is_some() {
            self.release_paused_play();
            return;
        }
        // No player to tell (one that failed, or not opened yet): the play
        // is kept paused where it stands all the same.
        if pause || self.now.playing {
            let seconds = self.now.seconds.max(0.0);
            self.now.playing = true;
            self.now.paused = true;
            // The player of a play that failed is still there, and the
            // window reads from it whether it is paused.
            if let Some(player) = &self.player { player.set_paused(true); }
            self.restored_at = Some(seconds);
            self.routing.play_cleared();
        }
    }

    /// Applies what the router decided, and says it. Under the lock a
    /// departure moves nothing now: the next play goes to the stand-in and
    /// says the locked output is not there.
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
        self.rows.ran_out = false;
        if let Some(output) = output {
            self.follow_route(&output);
        }
        self.now.error = said;
    }
}
