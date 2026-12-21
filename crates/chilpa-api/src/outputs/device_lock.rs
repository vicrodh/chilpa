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
//! A locked output that is gone is not played to: the play falls back to the
//! first output listed and says so, and the lock stays on the missing one.
//! The lock itself is read from the routing session, which writes the
//! setting behind it.
//! Gone is only judged from a listing made after the play asked, so a stale
//! snapshot never moves playback away from a DAC that is there.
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
use super::{offered, own_stack, FIRST_ANSWER};
use crate::Chilpa;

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

/// Where a play goes when its locked output is gone: the first output
/// offered, which is the system default on every platform.
fn fallback<'a>(found: &'a Found, gone: &str) -> Option<&'a chilpa_core::Output> {
    found.outputs.iter().find(|o| offered(o) && o.id != gone)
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
    /// it is not the locked one. `None` when no output is known yet.
    pub(crate) fn launch_output(&mut self, asked: &str) -> Option<(String, String)> {
        self.launch_output_seeing(asked, chilpa_core::backends::generation())
    }

    /// The same, with the stacks' generation read by the caller. The play
    /// opens with the options of the device it reaches: a fallback never
    /// gets those of the device it stands in for.
    pub(crate) fn launch_output_seeing(&mut self, asked: &str, generation: String) -> Option<(String, String)> {
        let asked = self.output_for_play(asked)?;
        let (output, said) = match self.taken_by_another(&asked) {
            Some(taken) => taken,
            None => self.present_output(asked, generation),
        };
        self.options_for_play(&output);
        Some((output, said))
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
        let said = if self.device_locked() {
            chilpa_i18n::t_args("The locked output is not connected; playing on {}.", &[&to.label])
        } else {
            chilpa_i18n::t_args("The output was disconnected; switched to {}.", &[&to.label])
        };
        Some((to.id.clone(), said))
    }

    /// Where a play goes: the output asked for, pinned now if the lock has
    /// nothing pinned, or the first output listed when the wanted one is
    /// gone. A play on the stand-in for a locked output that is away says
    /// so. Before the router settles its first listing the presence is
    /// judged here, locked or not.
    fn present_output(&mut self, asked: String, generation: String) -> (String, String) {
        let locked = self.device_locked();
        // A device came or went since the last play: the snapshot that lists
        // the output may be from before it went. The first look only takes
        // note.
        let moved = !self.outputs_listing.generation.is_empty() && self.outputs_listing.generation != generation;
        self.outputs_listing.generation = generation;
        if locked && self.routing.effective().is_some_and(|standing| standing.output == asked) {
            let label = self.output_names(&asked).0;
            return (asked, chilpa_i18n::t_args("The locked output is not connected; playing on {}.", &[&label]));
        }
        let Some(wanted) = self.routing.wanted_output() else {
            if locked {
                chilpa_core::trace_playback("facade", "lock_pinned", format_args!("device={asked:?}"));
                self.choose_output(&asked);
            }
            return (asked, String::new());
        };
        // Somebody named another output for this play; it goes there. A
        // receiver or the file capture is never judged by a listing.
        if asked != wanted || !matches!(own_stack(&asked), stack if !stack.is_empty() && stack != "file" && stack != "cast") {
            return (asked, String::new());
        }
        if !moved && presence(&self.outputs_listing.found(), &asked) == Presence::Here {
            return (asked, String::new());
        }
        let Some(found) = self.outputs_listing.fresh(FIRST_ANSWER) else {
            return (asked, String::new());
        };
        if presence(&found, &asked) != Presence::Gone {
            return (asked, String::new());
        }
        let Some(to) = fallback(&found, &asked) else {
            return (asked, String::new());
        };
        chilpa_core::trace_playback("facade", "output_fell_back", format_args!("wanted={asked:?} to={:?} locked={locked}", to.id));
        let said = if locked {
            chilpa_i18n::t_args("The locked output is not connected; playing on {}.", &[&to.label])
        } else {
            chilpa_i18n::t_args("The output was disconnected; switched to {}.", &[&to.label])
        };
        (to.id.clone(), said)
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
    fn play(api: &mut Chilpa, generation: &str) -> (String, String) {
        let asked = api.chosen_output().0;
        api.launch_output_seeing(&asked, generation.into()).expect("an output is known")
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
        assert_eq!(play(&mut api, "g1"), (DAC.to_string(), String::new()), "the local track");
        assert_eq!(api.routing.wanted_output().as_deref(), Some(DAC), "the output that played is the locked one");
        outputs_become(&api, &held, &[SPEAKERS, DAC]);
        assert_eq!(play(&mut api, "g1").0, DAC, "the plugin stream went to the new default");
    }

    #[test]
    fn unlocked_an_output_nobody_chose_follows_the_default_as_before() {
        if !own("unlocked_an_output_nobody_chose_follows_the_default_as_before") {
            return;
        }
        let (mut api, held) = machine(&[DAC, SPEAKERS]);
        start(&mut api, false);
        assert_eq!(play(&mut api, "g1").0, DAC);
        assert_eq!(api.routing.wanted_output(), None, "nothing is remembered without the lock");
        outputs_become(&api, &held, &[SPEAKERS, DAC]);
        assert_eq!(play(&mut api, "g1").0, SPEAKERS, "the behavior the lock is for");
    }

    #[test]
    fn a_locked_output_that_is_gone_falls_back_says_so_and_stays_locked() {
        if !own("a_locked_output_that_is_gone_falls_back_says_so_and_stays_locked") {
            return;
        }
        let (mut api, held) = machine(&[DAC, SPEAKERS]);
        start(&mut api, true);
        play(&mut api, "g1");
        // Unplugged while the snapshot still lists it: the generation moved.
        *held.lock().unwrap() = listed(&[SPEAKERS]);
        let (device, said) = play(&mut api, "g2");
        assert_eq!(device, SPEAKERS);
        assert!(said.contains("speakers"), "the fallback was not said: {said:?}");
        assert_eq!(api.routing.wanted_output().as_deref(), Some(DAC), "the fallback took the lock");
        outputs_become(&api, &held, &[SPEAKERS, DAC]);
        assert_eq!(play(&mut api, "g3"), (DAC.to_string(), String::new()), "the DAC came back and was not used");
    }

    #[test]
    fn unlocked_a_wanted_output_that_is_gone_falls_back_and_says_so() {
        if !own("unlocked_a_wanted_output_that_is_gone_falls_back_and_says_so") {
            return;
        }
        let (mut api, _held) = machine(&[SPEAKERS]);
        start(&mut api, false);
        api.remember(DAC, false);
        let (device, said) = play(&mut api, "g1");
        assert_eq!(device, SPEAKERS, "a play went to an output that is not there");
        assert!(said.contains("speakers"), "the fallback was not said: {said:?}");
        assert_eq!(api.routing.wanted_output().as_deref(), Some(DAC), "the fallback became the wanted output");
    }

    #[test]
    fn a_stale_snapshot_without_the_locked_output_is_checked_before_falling_back() {
        if !own("a_stale_snapshot_without_the_locked_output_is_checked_before_falling_back") {
            return;
        }
        // Plugged in after the last listing: the snapshot lacks it, the
        // listing made for this play has it.
        let (mut api, held) = machine(&[SPEAKERS]);
        start(&mut api, true);
        api.remember(DAC, false);
        *held.lock().unwrap() = listed(&[SPEAKERS, DAC]);
        assert_eq!(play(&mut api, "g1"), (DAC.to_string(), String::new()));
    }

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
        *held.lock().unwrap() = listed(&[SPEAKERS]);
        api.outputs_listing.generation = "before".into();
        // A file that is there, so the play is launched; it is not audio and
        // the fixture outputs do not exist, so nothing sounds.
        let track = tempfile::Builder::new().suffix(".flac").tempfile().unwrap();
        api.replace_queue(vec![track.path().display().to_string()]);
        api.spawn(0, DAC, false);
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
