//! Each test that writes settings or profiles runs in a child process with a
//! profile of its own (`in_own_profile`), so no test reads another's output
//! or options.

use super::super::device_lock::LOCK;
use super::super::listing::tests::{answered, output, wait_until};
use super::super::listing::Listing;
use chilpa_output_routing::{ProfileStore, Session, FILE_NAME, OPTION_DSD_MODE, OPTION_EXCLUSIVE, OPTION_RESERVE};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// Ids that name a stack and no device: no Mac has these uids and other
// systems have no CoreAudio, so nothing a test does can reach a device.
const DAC: &str = "coreaudio:uid:fixture-routing-dac";
const SPEAKERS: &str = "coreaudio:uid:fixture-routing-speakers";
const DEFAULT: &str = "coreaudio:uid:fixture-routing-default";

type Listed = Arc<Mutex<Vec<chilpa_core::Output>>>;

/// Whether this is the run of `name` in its own profile.
fn own(name: &str) -> bool {
    crate::test_support::in_own_profile(&format!("outputs::routing::tests::{name}"))
}

/// The profiles as written, once the writer is done.
fn saved(api: &crate::Chilpa) -> ProfileStore {
    assert!(api.routing.flush(Duration::from_secs(5)), "the profiles were not written");
    ProfileStore::load(&chilpa_dirs::config().join(FILE_NAME))
}

fn option<'a>(store: &'a ProfileStore, device: &str, key: &str) -> Option<&'a str> {
    store.get(device)?.options.get(key).map(String::as_str)
}

/// What the four per-device options play with now.
fn in_force(api: &crate::Chilpa) -> (bool, bool, bool, &'static str) {
    (api.exclusive(), api.reserving(), api.forcing_rate(), api.dsd_mode().key())
}

fn outputs(listed: &[&str]) -> Vec<chilpa_core::Output> {
    listed.iter().map(|id| output(id, id.rsplit('-').next().unwrap_or_default())).collect()
}

/// A Chilpa whose listing answers what the returned list holds, following
/// outputs with that debounce and watching no device.
fn machine(listed: &[&str], debounce_ms: u64) -> (crate::Chilpa, Listed) {
    let held: Listed = Arc::new(Mutex::new(outputs(listed)));
    let answering = Arc::clone(&held);
    let mut api = crate::Chilpa::with_listing(Listing::with(Arc::new(move || answered(answering.lock().unwrap().clone()))));
    api.routing = Session::default().following(debounce_ms);
    assert!(wait_until(|| api.outputs_listed(), Duration::from_secs(5)), "the stand-in listing did not answer");
    (api, held)
}

/// One listing made now, and judged.
fn relist(api: &mut crate::Chilpa) {
    assert!(api.outputs_listing.fresh(Duration::from_secs(5)).is_some(), "the outputs were not listed again");
    api.advance_output_routing();
}

/// The machine's outputs become `listed`: listed, and confirmed by a second
/// listing, as the router asks.
fn plug(api: &mut crate::Chilpa, held: &Listed, listed: &[&str]) {
    *held.lock().unwrap() = outputs(listed);
    relist(api);
    relist(api);
}

/// The DAC chosen, with these options, and the first listing settled.
fn on_the_dac(api: &mut crate::Chilpa) {
    api.remember(DAC, false);
    api.use_output_as_chosen(DAC);
    relist(api);
    relist(api);
}

/// A track in the queue, at that second.
fn queued(api: &mut crate::Chilpa, seconds: f64) {
    api.queue = vec!["/music/fixture.flac".into()];
    api.now.path = "/music/fixture.flac".into();
    api.now.seconds = seconds;
}

#[test]
fn the_refresh_button_lists_the_outputs_after_the_device_had_time() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let mut api = crate::Chilpa::with_listing(Listing::with(Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        answered(Vec::new())
    })));
    assert!(wait_until(|| api.outputs_listed(), Duration::from_secs(5)));
    let before = calls.load(Ordering::SeqCst);
    api.refresh_outputs();
    api.advance_output_routing();
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(calls.load(Ordering::SeqCst), before, "listed before the device was given time");
    std::thread::sleep(Duration::from_millis(250));
    api.advance_output_routing();
    assert!(wait_until(|| calls.load(Ordering::SeqCst) > before, Duration::from_secs(5)), "the outputs were not listed again");
}

#[test]
fn choosing_an_output_and_its_options_saves_its_profile() {
    if !own("choosing_an_output_and_its_options_saves_its_profile") {
        return;
    }
    let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
    api.remember(DAC, false);
    api.use_output_as_chosen(DAC);
    api.set_exclusive(true);
    api.set_dsd_mode("native");
    let store = saved(&api);
    assert_eq!(store.get(DAC).map(|p| p.output_id.as_str()), Some(DAC), "the chosen output has no profile");
    assert_eq!(option(&store, DAC, OPTION_EXCLUSIVE), Some("true"));
    assert_eq!(option(&store, DAC, OPTION_DSD_MODE), Some("native"));
    // Another output chosen goes first, and each keeps its own options.
    api.use_output_as_chosen(SPEAKERS);
    api.set_exclusive(false);
    let store = saved(&api);
    assert_eq!(store.profiles().first().map(|p| p.output_id.as_str()), Some(SPEAKERS));
    assert_eq!(option(&store, DAC, OPTION_EXCLUSIVE), Some("true"));
    assert_eq!(option(&store, SPEAKERS, OPTION_EXCLUSIVE), Some("false"));
    // File capture keeps no profile.
    api.use_output_as_chosen("file:capture");
    assert_eq!(saved(&api).len(), 2);
}

#[test]
fn choosing_a_device_with_no_profile_plays_it_safe_and_the_dac_gets_its_own_back() {
    if !own("choosing_a_device_with_no_profile_plays_it_safe_and_the_dac_gets_its_own_back") {
        return;
    }
    let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
    api.remember(DAC, false);
    api.use_output_as_chosen(DAC);
    api.set_exclusive(true);
    api.set_reserving(true);
    api.set_forcing_rate(true);
    api.set_dsd_mode("native");
    api.use_output_as_chosen(SPEAKERS);
    assert_eq!(in_force(&api), (false, false, false, "pcm"), "the output with no profile took the DAC's options");
    let store = saved(&api);
    assert_eq!(option(&store, DAC, OPTION_EXCLUSIVE), Some("true"), "the DAC's profile changed");
    assert_eq!(option(&store, DAC, OPTION_DSD_MODE), Some("native"), "the DAC's profile changed");
    assert_eq!(option(&store, SPEAKERS, OPTION_EXCLUSIVE), Some("false"));
    api.use_output_as_chosen(DAC);
    assert_eq!(in_force(&api), (true, true, true, "native"), "the DAC came back without its profile");
}

#[test]
fn an_option_changed_is_saved_to_the_output_in_use_only() {
    if !own("an_option_changed_is_saved_to_the_output_in_use_only") {
        return;
    }
    let mut api = crate::Chilpa::with_listed(Vec::new(), Vec::new());
    api.remember(DAC, false);
    api.use_output_as_chosen(DAC);
    api.set_exclusive(true);
    api.use_output_as_chosen(SPEAKERS);
    api.set_reserving(true);
    let store = saved(&api);
    assert_eq!(option(&store, SPEAKERS, OPTION_RESERVE), Some("true"));
    assert_eq!(option(&store, SPEAKERS, OPTION_EXCLUSIVE), Some("false"), "the speakers took the DAC's option");
    assert_eq!(option(&store, DAC, OPTION_EXCLUSIVE), Some("true"));
    assert_eq!(option(&store, DAC, OPTION_RESERVE), Some("false"), "the DAC took the speakers' option");
}

#[test]
fn the_first_options_are_kept_as_the_profile_of_the_device_in_use() {
    if !own("the_first_options_are_kept_as_the_profile_of_the_device_in_use") {
        return;
    }
    // Options set before this version kept profiles, on a remembered output.
    let (mut api, _held) = machine(&[DEFAULT, DAC], 0);
    api.remember(DAC, false);
    api.remember_preference(OPTION_EXCLUSIVE, "true");
    api.remember_preference(OPTION_RESERVE, "true");
    relist(&mut api);
    let store = saved(&api);
    assert_eq!(option(&store, DAC, OPTION_EXCLUSIVE), Some("true"), "the user's options were not kept for the DAC");
    // An unset DSD delivery is kept as what it plays with: DoP on Linux.
    let unset = if cfg!(target_os = "linux") { "dop" } else { "pcm" };
    assert_eq!(option(&store, DAC, OPTION_DSD_MODE), Some(unset));
    // Moving away and back loses nothing.
    api.use_output_as_chosen(DEFAULT);
    api.use_output_as_chosen(DAC);
    assert_eq!(in_force(&api), (true, true, false, unset));
}

#[test]
fn nothing_moves_on_the_first_listing_and_a_change_waits_for_the_debounce() {
    if !own("nothing_moves_on_the_first_listing_and_a_change_waits_for_the_debounce") {
        return;
    }
    // The remembered DAC is not listed yet, as when a sound server
    // publishes it after Chilpa started.
    let (mut api, _held) = machine(&[DEFAULT], 300);
    api.remember(DAC, false);
    api.advance_output_routing();
    assert_eq!(api.chosen_output().0, DAC, "the first listing moved the output");
    relist(&mut api);
    assert_eq!(api.chosen_output().0, DAC, "a listing inside the debounce moved the output");
    std::thread::sleep(Duration::from_millis(350));
    // The router asks for the listing that confirms it.
    let published = api.outputs_listing.published();
    api.advance_output_routing();
    assert!(wait_until(|| api.outputs_listing.published() > published, Duration::from_secs(5)), "no confirming listing was asked for");
    api.advance_output_routing();
    assert_eq!(api.chosen_output().0, DEFAULT, "a DAC still missing once settled was kept");
}

#[test]
fn a_device_that_goes_falls_back_paused_and_comes_back_with_its_options() {
    if !own("a_device_that_goes_falls_back_paused_and_comes_back_with_its_options") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, DAC], 0);
    on_the_dac(&mut api);
    api.set_exclusive(true);
    assert_eq!(api.chosen_output().0, DAC, "the first listing moved the output");
    // A track the departed device failed: stopped on its error, where it was.
    queued(&mut api, 12.5);
    (api.now.playing, api.now.paused) = (false, false);
    api.now.error = "the device is gone".into();
    api.routing.play_failed();
    plug(&mut api, &held, &[DEFAULT]);
    assert_eq!(api.chosen_output().0, DEFAULT, "the departed output was kept");
    assert!(api.now.playing && api.now.paused, "the failed play was not left paused");
    assert_eq!(api.restored_at, Some(12.5), "the paused track lost its place");
    assert!(api.now.error.contains("disconnected"), "{}", api.now.error);
    // An option chosen while on the default is the default's.
    api.set_exclusive(false);
    plug(&mut api, &held, &[DEFAULT, DAC]);
    assert_eq!(api.chosen_output().0, DAC, "the DAC that came back was not chosen");
    assert!(api.exclusive(), "the DAC came back without its options");
    assert!(api.now.playing && api.now.paused && api.restored_at == Some(12.5), "the paused track moved");
    assert!(api.now.error.contains("dac"), "{}", api.now.error);
    plug(&mut api, &held, &[DEFAULT]);
    assert_eq!(api.chosen_output().0, DEFAULT);
    assert!(!api.exclusive(), "the default lost the option chosen for it");
}

#[test]
fn a_device_with_no_profile_plays_shared_after_a_switch() {
    if !own("a_device_with_no_profile_plays_shared_after_a_switch") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, DAC], 0);
    on_the_dac(&mut api);
    api.set_exclusive(true);
    api.set_reserving(true);
    api.set_forcing_rate(true);
    api.set_dsd_mode("native");
    plug(&mut api, &held, &[DEFAULT]);
    assert_eq!(api.chosen_output().0, DEFAULT, "the departed output was kept");
    assert_eq!(in_force(&api), (false, false, false, "pcm"), "the output with no profile kept the DAC's options");
    let store = saved(&api);
    assert_eq!(option(&store, DAC, OPTION_EXCLUSIVE), Some("true"));
    assert_eq!(option(&store, DAC, OPTION_DSD_MODE), Some("native"));
    // The output fallen back to plays on the safe options without a profile.
    assert!(store.get(DEFAULT).is_none(), "an output nobody chose got a profile");
}

#[test]
fn a_known_dac_that_arrives_pauses_the_play_and_brings_its_profile() {
    if !own("a_known_dac_that_arrives_pauses_the_play_and_brings_its_profile") {
        return;
    }
    let (mut api, held) = machine(&[SPEAKERS, DAC], 0);
    on_the_dac(&mut api);
    api.set_exclusive(true);
    api.set_dsd_mode("native");
    api.use_output_as_chosen(SPEAKERS);
    plug(&mut api, &held, &[SPEAKERS]);
    // Playing on the speakers when the DAC is plugged in.
    queued(&mut api, 30.0);
    (api.now.playing, api.now.paused) = (true, false);
    plug(&mut api, &held, &[SPEAKERS, DAC]);
    assert_eq!(api.chosen_output().0, DAC, "the known DAC did not take the output");
    assert!(api.now.playing && api.now.paused && api.restored_at == Some(30.0), "the play was not paused where it was");
    assert_eq!(in_force(&api), (true, false, false, "native"), "the DAC did not bring its profile");
    assert!(api.now.error.contains("dac"), "{}", api.now.error);
}

#[test]
fn an_option_changed_while_the_default_moves_is_saved_to_the_open_device() {
    if !own("an_option_changed_while_the_default_moves_is_saved_to_the_open_device") {
        return;
    }
    use chilpa_core::output_evidence::{Delivery, Observation, Route, SampleFormat, StreamFormat};
    // Nothing remembered: the play went to the first output, the DAC.
    let (mut api, held) = machine(&[DAC, SPEAKERS], 0);
    let format = StreamFormat::new(SampleFormat::S16, 44_100, 2);
    api.audio_output.route = Some(Route {
        revision: 1,
        device: DAC.into(),
        delivery: Delivery { requested: format, opened: format, transforms: Vec::new() },
        planned_processing: Vec::new(),
        exclusive_requested: true,
        observation: Observation::default(),
    });
    api.now.playing = true;
    // Taken alone, the DAC hands the system's default to the speakers.
    *held.lock().unwrap() = outputs(&[SPEAKERS, DAC]);
    assert!(api.outputs_listing.fresh(Duration::from_secs(5)).is_some());
    api.set_exclusive(true);
    let store = saved(&api);
    assert_eq!(option(&store, DAC, OPTION_EXCLUSIVE), Some("true"), "the open DAC did not keep its option");
    assert_ne!(option(&store, SPEAKERS, OPTION_EXCLUSIVE), Some("true"), "the speakers took the DAC's exclusive");
}

#[test]
fn a_locked_output_that_is_gone_plays_the_fallback_on_its_own_options() {
    if !own("a_locked_output_that_is_gone_plays_the_fallback_on_its_own_options") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, DAC], 0);
    api.remember_preference(LOCK, "true");
    // Nothing remembered: the first locked play pins the DAC, with its options.
    assert_eq!(api.launch_output_seeing(DAC, "g1".into()), Some((DAC.to_string(), String::new())));
    api.set_exclusive(true);
    api.set_dsd_mode("native");
    *held.lock().unwrap() = outputs(&[DEFAULT]);
    let (to, said) = api.launch_output_seeing(DAC, "g2".into()).unwrap();
    assert_eq!(to, DEFAULT);
    assert!(!said.is_empty());
    assert_eq!(in_force(&api), (false, false, false, "pcm"), "the fallback opened with the locked DAC's options");
    assert_eq!(api.chosen_output().0, DAC, "the lock moved");
    let store = saved(&api);
    assert_eq!(option(&store, DAC, OPTION_EXCLUSIVE), Some("true"), "the pinned DAC has no profile");
    *held.lock().unwrap() = outputs(&[DEFAULT, DAC]);
    assert_eq!(api.launch_output_seeing(DAC, "g3".into()), Some((DAC.to_string(), String::new())));
    assert_eq!(in_force(&api), (true, false, false, "native"), "the DAC came back without its options");
}

#[test]
fn a_locked_dac_that_leaves_keeps_the_lock_and_playback_goes_back_to_it() {
    if !own("a_locked_dac_that_leaves_keeps_the_lock_and_playback_goes_back_to_it") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, DAC], 0);
    api.remember_preference(LOCK, "true");
    on_the_dac(&mut api);
    queued(&mut api, 5.0);
    (api.now.playing, api.now.paused) = (true, false);
    plug(&mut api, &held, &[DEFAULT]);
    assert_eq!(api.chosen_output().0, DAC, "a disconnect moved the lock");
    assert!(api.now.playing && api.now.paused && api.restored_at == Some(5.0), "the play was not paused where it was");
    assert!(api.now.error.contains("disconnected"), "{}", api.now.error);
    plug(&mut api, &held, &[DEFAULT, DAC]);
    assert_eq!(api.chosen_output().0, DAC);
    assert!(api.now.error.contains("dac"), "the DAC's return was not said: {}", api.now.error);
}

#[test]
fn a_stopped_play_stays_stopped_when_its_device_leaves() {
    if !own("a_stopped_play_stays_stopped_when_its_device_leaves") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, DAC], 0);
    on_the_dac(&mut api);
    queued(&mut api, 40.0);
    // A failure, then a stop; and a notice of this feature's own on screen.
    api.routing.play_failed();
    api.stop();
    api.now.error = "Output switched to DAC.".into();
    plug(&mut api, &held, &[DEFAULT]);
    assert_eq!(api.chosen_output().0, DEFAULT);
    assert!(!api.now.playing, "a stopped play was turned into a paused one");
    assert_eq!(api.restored_at, None);
}
