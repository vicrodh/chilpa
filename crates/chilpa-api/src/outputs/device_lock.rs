//! Lock output device: every play goes to the output that is locked,
//! whatever its source, and a moved system default does not move it.
//!
//! Without it an output that nobody chose is picked again at every play:
//! the first one listed, and macOS and Windows list the system default
//! first. A Mac that hands its default to the speakers while a DAC is held
//! in exclusive mode then sends the next track to the speakers. With the
//! lock on, the output a play opens on is remembered, so the next play
//! finds it there.
//!
//! Where a play goes is the router's to say, and a play never waits for a
//! listing: it goes to the stand-in the router settled, saying so when the
//! output is locked, or to the wanted output when the last listing shows it
//! back, or before the router settled anything. A play that cannot open its
//! output never stays stopped while another is there: when the output is
//! gone, at once by the last listing or by the one asked at the failure, it
//! goes on on the first output of another device and says so; the lock stays
//! on the missing one (ADR-011). The lock itself is read from the routing
//! session, which keeps it with the profiles and writes the setting behind
//! it.
//!
//! Locked, a stream that shares PipeWire's graph also moves the graph to
//! its rate while Chilpa plays; the playback crates decide that, told
//! through `backends::set_output_locked`.
//!
//! Nothing here is platform code. It reads what every stack already answers
//! through `OutputBackend`: its outputs, the default first, and a cheap
//! `generation` that moves when a device comes or goes. The setting lives in
//! the facade, so the bridge learns no key (frontend ADR-0015).

use super::listing::Found;
use super::{offered, own_stack};
use crate::Chilpa;
use chilpa_output_routing::Awaiting;

pub(crate) const LOCK: &str = "audio.lockDevice";

/// Whether an output is there, as one listing says.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Presence {
    Here,
    Gone,
    /// The listing cannot tell: the stacks have not answered, or the
    /// output's stack was cut at the cap before it.
    Unknown,
}

pub(crate) fn presence(found: &Found, output: &str) -> Presence {
    if !found.listed {
        return Presence::Unknown;
    }
    if found.outputs.iter().any(|o| o.id == output) {
        return Presence::Here;
    }
    if found.clipped.iter().any(|kind| kind.key() == own_stack(output)) {
        return Presence::Unknown;
    }
    Presence::Gone
}

/// Whether a listing says anything about `output`: a receiver or the file
/// capture is never judged by one.
fn judged_by_listing(output: &str) -> bool {
    matches!(own_stack(output), stack if !stack.is_empty() && stack != "file" && stack != "cast")
}

impl Chilpa {
    /// Whether the output is locked.
    pub fn device_locked(&self) -> bool {
        self.routing.locked()
    }

    pub(crate) fn device_lock_setting(&mut self, key: &str, value: &str) -> bool {
        if key != LOCK {
            return false;
        }
        // A play waiting for a listing starts nothing: its error stays, and
        // the next play goes where the lock says.
        self.routing.new_intent();
        let on = value == "true";
        self.routing.set_locked(on);
        // A shared stream moves PipeWire's graph to its rate while locked,
        // from the next one opened.
        chilpa_core::backends::set_output_locked(on);
        // Locking pins what is in use: the output a play holds, else the one
        // plays go to now, a stand-in for a device that is away included.
        if on {
            let in_use = self.output_in_use();
            if !in_use.is_empty() {
                self.choose_output(&in_use);
            }
        }
        true
    }

    pub(crate) fn device_lock_row(&self, row: &mut crate::SettingsRow) -> bool {
        if row.key != LOCK {
            return false;
        }
        row.value = self.device_locked().to_string();
        true
    }

    /// The output a play opens on, and what to say about it: empty, or why
    /// it is not the wanted one. `None` when no output is known yet. The
    /// play opens with the options of the device it reaches: a stand-in
    /// never gets those of the device it stands in for.
    pub(crate) fn launch_output(&mut self, asked: &str) -> Option<(String, String)> {
        let asked = self.output_for_play(asked)?;
        let (output, said) = match self.taken_by_another(&asked) {
            Some(taken) => taken,
            None => self.present_output(asked),
        };
        self.routing.launching(&output);
        self.options_for_play(&output);
        Some((output, said))
    }

    /// Why a play is not on the wanted output: `label` stands in for it.
    fn stand_in_notice(&self, label: &str) -> String {
        if self.device_locked() {
            chilpa_i18n::t_args("The locked output is not connected; playing on {}.", &[&label])
        } else {
            chilpa_i18n::t_args("The output was disconnected; switched to {}.", &[&label])
        }
    }

    /// The wanted output's path reaches another device than the one it was
    /// chosen for: a card number that another card took after an unplug.
    /// The play goes to the first output of another device, and says so;
    /// the wanted output is left for the router to judge.
    fn taken_by_another(&mut self, asked: &str) -> Option<(String, String)> {
        let wanted = self.routing.wanted()?;
        if wanted.output != asked {
            return None;
        }
        let found = self.outputs_listing.found();
        let now = found.devices.key_of(asked)?;
        if now == wanted.device {
            return None;
        }
        let to = found.outputs.iter().find(|o| offered(o) && o.id != asked && found.devices.key_of(&o.id).is_some_and(|key| key != wanted.device))?;
        chilpa_core::trace_playback("facade", "output_taken", format_args!("asked={asked:?} to={:?}", to.id));
        Some((to.id.clone(), self.stand_in_notice(&to.label)))
    }

    /// Where a play goes, from what the router settled and the last
    /// listing, never waiting for one: the output asked for, pinned now if
    /// the lock has nothing pinned. A play asked on the stand-in goes to the
    /// wanted device instead when the last listing shows it back, so the
    /// router finds it there once it settles; locked, a play on the stand-in
    /// says the locked output is not there.
    fn present_output(&mut self, asked: String) -> (String, String) {
        let locked = self.device_locked();
        if self.routing.effective().is_some_and(|standing| standing.output == asked) {
            if let Some(back) = self.wanted_back() {
                return (back, String::new());
            }
            let said = if locked { self.stand_in_notice(&self.output_names(&asked).0) } else { String::new() };
            return (asked, said);
        }
        if locked && self.routing.wanted_output().is_none() {
            chilpa_core::trace_playback("facade", "lock_pinned", format_args!("device={asked:?}"));
            self.choose_output(&asked);
        }
        (asked, String::new())
    }

    /// The wanted device's output in the last listing, by its own path or
    /// another of its paths in the same stack.
    fn wanted_back(&self) -> Option<String> {
        let wanted = self.routing.wanted()?;
        self.outputs_listing.found().devices.path_for(&wanted.device, &wanted.output).map(str::to_string)
    }

    /// A play whose output did not open goes on on the first output of
    /// another device and says so when that output is gone: at once when
    /// the last listing does not show it or nothing answered yet, and else
    /// when the listing asked now leaves it out. A listing made after the
    /// failure that still shows it leaves the error standing: the device is
    /// there and failed for another reason, busy or a format. Judged by the
    /// output that failed, not by the wanted one, so a choice no listing
    /// named and profiles not read yet are covered; a stand-in that fails is
    /// left only once it is gone too. The router settles the stand-in when
    /// it judges a listing. Says whether the play went on.
    pub(crate) fn fall_back_from_failure(&mut self, from: usize) -> bool {
        if self.casting.active() {
            return false;
        }
        let Some(failed) = self.routing.launched().map(str::to_string) else {
            return false;
        };
        if !judged_by_listing(&failed) {
            return false;
        }
        let published = self.outputs_listing.published();
        let found = self.outputs_listing.found();
        // The device that failed: as listed, else as the play opened it.
        let device = found
            .devices
            .key_of(&failed)
            .map(str::to_string)
            .or_else(|| self.routing.failed_on().map(str::to_string))
            .or_else(|| chilpa_output_routing::pure_key(&failed));
        let ticket = self.outputs_listing.ask_fresh();
        if presence(&found, &failed) == Presence::Here {
            chilpa_core::trace_playback("facade", "output_awaited", format_args!("failed={failed:?}"));
            let epoch = self.routing.intent();
            self.routing.await_listing(Awaiting { from, output: failed, device, published, ticket, epoch });
            return false;
        }
        self.go_on_elsewhere(from, &failed, device.as_deref(), &found)
    }

    /// From the poll: the play waiting for a listing goes on on another
    /// device once a listing published since its failure leaves its output
    /// out, and keeps its error once one made after its failure shows it.
    /// A mark of an earlier intent starts nothing, whoever forgot to drop it.
    pub(crate) fn advance_awaited_play(&mut self) {
        let Some(awaiting) = self.routing.awaiting().cloned() else {
            return;
        };
        if awaiting.epoch != self.routing.intent() || self.now.playing || self.casting.active() {
            self.routing.stop_awaiting();
            return;
        }
        if self.outputs_listing.published() == awaiting.published {
            return;
        }
        // Before the snapshot: one read after it is that listing or a later one.
        let landed = self.outputs_listing.landed(awaiting.ticket);
        let found = self.outputs_listing.found();
        let gone = found.listed && presence(&found, &awaiting.output) != Presence::Here;
        if !gone && !landed {
            return;
        }
        self.routing.stop_awaiting();
        if gone {
            self.go_on_elsewhere(awaiting.from, &awaiting.output, awaiting.device.as_deref(), &found);
        }
    }

    /// The user chose `output` while a play waits for a listing: the play
    /// counts as the one in front of the window and moves there, as
    /// `move_output` moves one. Says whether one moved.
    pub(crate) fn move_awaited_play(&mut self, output: &str) -> bool {
        let Some(awaiting) = self.routing.take_awaiting() else {
            return false;
        };
        if self.casting.active() || self.queue.is_empty() {
            return false;
        }
        self.apply_playback_options(false);
        let start_at = (self.now.index == awaiting.from).then(|| std::time::Duration::from_secs_f64(self.now.seconds.max(0.0)));
        self.spawn_from(awaiting.from, output, false, start_at, crate::Relaunch::Output);
        true
    }

    /// The play launched from `from` goes on where the router would have it
    /// go when `failed`'s device leaves (`Session::stand_in`), as `found`
    /// lists the outputs, or on the output that stands without asking when
    /// nothing answered yet, and says so. Says whether it went on; when it
    /// did not, the failure's error stands.
    fn go_on_elsewhere(&mut self, from: usize, failed: &str, device: Option<&str>, found: &Found) -> bool {
        let to = if found.listed {
            self.routing.stand_in(&found.devices, device.unwrap_or_default()).filter(|to| to != failed).map(|to| {
                let label = found.outputs.iter().find(|o| o.id == to).map(|o| o.label.clone());
                let label = label.unwrap_or_else(|| self.output_names(&to).0);
                (to, label)
            })
        } else {
            chilpa_core::backends::standing_output().filter(|id| id != failed).map(|id| {
                let label = self.output_names(&id).0;
                (id, label)
            })
        };
        let Some((to, label)) = to else {
            return false;
        };
        chilpa_core::trace_playback("facade", "output_fell_back", format_args!("failed={failed:?} to={to:?}"));
        let said = self.stand_in_notice(&label);
        let start_at = (self.now.index == from && self.now.seconds > 0.0).then(|| std::time::Duration::from_secs_f64(self.now.seconds));
        // Another output may open what this one would not. A play that was
        // paused goes on paused, and a listen on its way goes with it.
        self.new_unavailable_run();
        self.spawn_from(from, &to, false, start_at, crate::Relaunch::Ahead);
        if !self.now.playing {
            return false;
        }
        self.now.error = said;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::listing::tests::{answered, output, wait_until};
    use super::super::listing::Listing;
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    // Ids that name a stack, as a remembered output must to be read back,
    // and no device: no Mac has these uids and other systems have no
    // CoreAudio, so nothing a test does can reach a device.
    const DAC: &str = "coreaudio:uid:fixture-dac";
    const SPEAKERS: &str = "coreaudio:uid:fixture-speakers";

    /// The outputs as listed, each named by the last word of its id.
    fn listed(outputs: &[&str]) -> Vec<chilpa_core::Output> {
        outputs.iter().map(|id| output(id, id.rsplit('-').next().unwrap_or_default())).collect()
    }

    /// A Chilpa whose listing answers whatever `outputs` holds when asked.
    fn machine(outputs: &[&str]) -> (Chilpa, Arc<Mutex<Vec<chilpa_core::Output>>>) {
        let held = Arc::new(Mutex::new(listed(outputs)));
        let survey = Arc::clone(&held);
        let api = Chilpa::with_listing(Listing::with(Arc::new(move || answered(survey.lock().unwrap().clone()))));
        assert!(wait_until(|| api.outputs_listed(), Duration::from_secs(5)), "the stand-in listing did not answer");
        (api, held)
    }

    /// The machine's outputs change, and the listing is made again.
    fn outputs_become(api: &Chilpa, held: &Mutex<Vec<chilpa_core::Output>>, outputs: &[&str]) {
        *held.lock().unwrap() = listed(outputs);
        assert!(api.outputs_listing.fresh(Duration::from_secs(5)).is_some(), "the listing was not made again");
    }

    /// Each test that writes runs again in a profile of its own.
    fn own(name: &str) -> bool {
        crate::test_support::in_own_profile(&format!("outputs::device_lock::tests::{name}"))
    }

    /// Nothing wanted, and the lock as asked without pinning anything.
    fn start(api: &mut Chilpa, locked: bool) {
        api.routing.set_locked(locked);
    }

    /// What every play passes in: the local library's `play_from`, a
    /// plugin's stream (`sources.rs`, `sound`) and its queue entries all
    /// take `chosen_output` and go through `spawn_from`.
    fn play(api: &mut Chilpa) -> (String, String) {
        let asked = api.chosen_output().0;
        api.launch_output(&asked).expect("an output is known")
    }

    /// The play just launched does not open: a file that is there and is
    /// not audio is queued, so the play that goes on elsewhere sounds
    /// nothing either.
    fn does_not_open(api: &mut Chilpa) -> tempfile::NamedTempFile {
        let track = tempfile::Builder::new().suffix(".flac").tempfile().unwrap();
        api.replace_queue(vec![track.path().display().to_string()]);
        api.player_failed("The output could not be opened.".into(), 0, false);
        track
    }

    #[test]
    fn a_locked_output_stays_when_the_default_moves_between_a_local_track_and_a_plugin_stream() {
        if !own("a_locked_output_stays_when_the_default_moves_between_a_local_track_and_a_plugin_stream") {
            return;
        }
        // The owner's Mac on 2026-11-10: nothing remembered, the DAC is the
        // default and plays a local track; the default moves to the
        // speakers; the next play, a plugin's, came out of the speakers.
        let (mut api, held) = machine(&[DAC, SPEAKERS]);
        start(&mut api, true);
        assert_eq!(play(&mut api), (DAC.to_string(), String::new()), "the local track");
        assert_eq!(api.routing.wanted_output().as_deref(), Some(DAC), "the output that played is the locked one");
        outputs_become(&api, &held, &[SPEAKERS, DAC]);
        assert_eq!(play(&mut api).0, DAC, "the plugin stream went to the new default");
    }

    #[test]
    fn unlocked_an_output_nobody_chose_follows_the_default_as_before() {
        if !own("unlocked_an_output_nobody_chose_follows_the_default_as_before") {
            return;
        }
        let (mut api, held) = machine(&[DAC, SPEAKERS]);
        start(&mut api, false);
        assert_eq!(play(&mut api).0, DAC);
        assert_eq!(api.routing.wanted_output(), None, "nothing is remembered without the lock");
        outputs_become(&api, &held, &[SPEAKERS, DAC]);
        assert_eq!(play(&mut api).0, SPEAKERS, "the behavior the lock is for");
    }

    #[test]
    fn a_locked_output_that_is_gone_falls_back_says_so_and_stays_locked() {
        if !own("a_locked_output_that_is_gone_falls_back_says_so_and_stays_locked") {
            return;
        }
        let (mut api, held) = machine(&[DAC, SPEAKERS]);
        start(&mut api, true);
        play(&mut api);
        // Unplugged and listed as gone: nothing judged it, so the play opens
        // the DAC, which does not open.
        outputs_become(&api, &held, &[SPEAKERS]);
        assert_eq!(play(&mut api).0, DAC, "the play judged a listing itself");
        let _track = does_not_open(&mut api);
        assert_eq!(api.routing.launched(), Some(SPEAKERS), "the play did not go on on the speakers");
        assert!(api.now.error.contains("speakers"), "the fallback was not said: {:?}", api.now.error);
        assert_eq!(api.routing.wanted_output().as_deref(), Some(DAC), "the fallback took the lock");
        api.stop();
        outputs_become(&api, &held, &[SPEAKERS, DAC]);
        assert_eq!(play(&mut api), (DAC.to_string(), String::new()), "the DAC came back and was not used");
    }

    #[test]
    fn unlocked_a_wanted_output_that_is_gone_falls_back_and_says_so() {
        if !own("unlocked_a_wanted_output_that_is_gone_falls_back_and_says_so") {
            return;
        }
        let (mut api, _held) = machine(&[SPEAKERS]);
        start(&mut api, false);
        api.remember(DAC, false);
        assert_eq!(play(&mut api).0, DAC);
        let _track = does_not_open(&mut api);
        assert_eq!(api.routing.launched(), Some(SPEAKERS), "a play stopped on an output that is not there");
        assert!(api.now.error.contains("speakers"), "the fallback was not said: {:?}", api.now.error);
        assert_eq!(api.routing.wanted_output().as_deref(), Some(DAC), "the fallback became the wanted output");
        api.stop();
    }

    // A listing that still shows an output gone: `outputs::routing::tests::
    // a_play_on_a_listing_that_still_shows_the_unplugged_dac_goes_on_on_the_stand_in`.

    #[test]
    fn turning_the_lock_on_locks_what_is_in_use() {
        if !own("turning_the_lock_on_locks_what_is_in_use") {
            return;
        }
        let (mut api, _held) = machine(&[DAC, SPEAKERS]);
        start(&mut api, false);
        assert!(api.adjust(LOCK, "true"), "the setting is the feature's");
        assert!(api.device_locked());
        assert_eq!(api.routing.wanted_output().as_deref(), Some(DAC));
        // A choice already made is kept.
        api.adjust(LOCK, "false");
        api.remember(SPEAKERS, false);
        api.adjust(LOCK, "true");
        assert_eq!(api.routing.wanted_output().as_deref(), Some(SPEAKERS));
    }

    #[test]
    fn the_fallback_reaches_the_window_after_the_play_resets_what_it_shows() {
        if !own("the_fallback_reaches_the_window_after_the_play_resets_what_it_shows") {
            return;
        }
        let (mut api, held) = machine(&[DAC, SPEAKERS]);
        start(&mut api, true);
        api.remember(DAC, false);
        outputs_become(&api, &held, &[SPEAKERS]);
        // A file that is there, so the play is launched; it is not audio and
        // the fixture outputs do not exist, so nothing sounds.
        let track = tempfile::Builder::new().suffix(".flac").tempfile().unwrap();
        api.replace_queue(vec![track.path().display().to_string()]);
        api.spawn(0, DAC, false);
        api.player_failed("The output could not be opened.".into(), 0, false);
        assert!(api.now.error.contains("speakers"), "the window was not told: {:?}", api.now.error);
        api.stop();
    }

    #[test]
    fn the_row_sits_under_the_output_device() {
        if !own("the_row_sits_under_the_output_device") {
            return;
        }
        let audio = crate::settings_schema::section("audio");
        let keys: Vec<&str> = audio.groups[0].settings.iter().map(|s| s.key).collect();
        let device = keys.iter().position(|k| *k == "audio.device").unwrap();
        assert_eq!(keys.get(device + 1), Some(&LOCK));
        let (mut api, _held) = machine(&[DAC]);
        start(&mut api, true);
        let mut row = crate::SettingsRow { key: LOCK.into(), ..Default::default() };
        assert!(api.device_lock_row(&mut row));
        assert_eq!(row.value, "true");
    }

    #[test]
    fn presence_is_never_judged_without_an_answer_or_past_the_cap() {
        let mut found = answered(vec![output(SPEAKERS, "speakers")]);
        assert_eq!(presence(&found, SPEAKERS), Presence::Here);
        assert_eq!(presence(&found, DAC), Presence::Gone);
        found.listed = false;
        assert_eq!(presence(&found, DAC), Presence::Unknown);
        let mut cut = answered(vec![output("pipewire:one", "one")]);
        cut.clipped = vec![chilpa_core::backends::StackKind::PipeWire];
        assert_eq!(presence(&cut, "pipewire:two"), Presence::Unknown);
        assert_eq!(presence(&cut, "alsa:hw:9,0"), Presence::Gone);
    }
}
