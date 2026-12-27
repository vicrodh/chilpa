//! Each test that writes settings or profiles runs in a child process with a
//! profile of its own (`in_own_profile`), so no test reads another's output
//! or options. The numbers in the comments are the rows of the routing
//! test matrix.
//!
//! The ALSA-shaped ids name card numbers no machine here has (7, 8, 9). A
//! test that launches a play uses a Mac's ids, which no machine has, and a
//! file that is not audio: nothing a test does can reach a device.

use super::super::device_lock::LOCK;
use super::super::listing::tests::{output, wait_until};
use super::super::listing::{Found, Listing};
use chilpa_output_routing::{Inventory, ProfileStore, Session, FILE_NAME, OPTION_DSD_MODE, OPTION_EXCLUSIVE, OPTION_RESERVE};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// An output as listed: its id, its label and the device it reaches.
type Path = (&'static str, &'static str, &'static str);

const DAC_KEY: &str = "hw:CARD=DAC,DEV=0;usb=1234:5678";
const DEFAULT: Path = ("pipewire:fixture-default", "default", "fixture-default");
const SPEAKERS: Path = ("alsa:hw:7,0", "speakers", "hw:CARD=PCH,DEV=0");
const DAC: Path = ("alsa:hw:8,0", "dac", DAC_KEY);
const DAC_NODE: Path = ("pipewire:fixture-dac-node", "dac", DAC_KEY);
/// The DAC back as another card number.
const DAC_AGAIN: Path = ("alsa:hw:9,0", "dac", DAC_KEY);
const HEADSET: Path = ("alsa:hw:9,0", "headset", "hw:CARD=Headset,DEV=0;usb=0d8c:0014");
/// A headset on the number the DAC had.
const HEADSET_ON_8: Path = ("alsa:hw:8,0", "headset", "hw:CARD=Headset,DEV=0;usb=0d8c:0014");

// Ids that name a stack and their device, as on a Mac and on Windows.
const MAC_DAC: Path = ("coreaudio:uid:fixture-routing-dac", "dac", "coreaudio:uid:fixture-routing-dac");
const MAC_SPEAKERS: Path = ("coreaudio:uid:fixture-routing-speakers", "speakers", "coreaudio:uid:fixture-routing-speakers");
const WIN_DAC: Path = ("wasapi:{fixture-routing-dac}", "dac", "wasapi:{fixture-routing-dac}");
const WIN_SPEAKERS: Path = ("wasapi:{fixture-routing-speakers}", "speakers", "wasapi:{fixture-routing-speakers}");

type Listed = Arc<Mutex<Vec<Path>>>;

/// Whether this is the run of `name` in its own profile.
fn own(name: &str) -> bool {
    crate::test_support::in_own_profile(&format!("outputs::routing::tests::{name}"))
}

/// The listing a machine with these outputs answers, each told its device
/// as the listing's thread tells it (M-6).
fn answered_with(paths: &[Path]) -> Found {
    let outputs = paths.iter().map(|(id, label, _)| output(id, label)).collect();
    let devices = Inventory::from_paths(paths.iter().map(|(id, _, key)| ((*id).to_string(), (*key).to_string())).collect(), true);
    Found { listed: true, stacks: Vec::new(), outputs, clipped: Vec::new(), devices }
}

/// The routing follows the machine with that debounce, reading what the
/// settings hold now, and watches no device.
fn follow(api: &mut crate::Chilpa, debounce_ms: u64) {
    api.begin_routing(Session::default().following(debounce_ms));
}

/// A Chilpa whose listing answers what the returned list holds.
fn machine(listed: &[Path], debounce_ms: u64) -> (crate::Chilpa, Listed) {
    let held: Listed = Arc::new(Mutex::new(listed.to_vec()));
    let answering = Arc::clone(&held);
    let mut api = crate::Chilpa::with_listing(Listing::with(Arc::new(move || answered_with(&answering.lock().unwrap()))));
    assert!(wait_until(|| api.outputs_listed(), Duration::from_secs(5)), "the stand-in listing did not answer");
    follow(&mut api, debounce_ms);
    (api, held)
}

/// Chilpa closes and starts again on a machine with these outputs.
fn restart(api: crate::Chilpa, listed: &[Path]) -> (crate::Chilpa, Listed) {
    drop(api);
    machine(listed, 0)
}

/// What an update finds: the output and options settings held before
/// profiles existed.
fn before_profiles(output: &str, window: &[(&str, &str)]) {
    let mut settings = chilpa_core::settings::load();
    settings.output = output.to_string();
    for (key, value) in window {
        settings.window.insert((*key).to_string(), (*value).to_string());
    }
    chilpa_core::settings::save(&settings).unwrap();
}

/// One listing made now, and judged.
fn relist(api: &mut crate::Chilpa) {
    assert!(api.outputs_listing.fresh(Duration::from_secs(5)).is_some(), "the outputs were not listed again");
    api.advance_output_routing();
}

/// The machine's outputs become `listed`: listed, and confirmed by a second
/// listing, as the router asks.
fn plug(api: &mut crate::Chilpa, held: &Listed, listed: &[Path]) {
    *held.lock().unwrap() = listed.to_vec();
    relist(api);
    relist(api);
}

/// The output chosen in the window, and the first listing settled. The
/// listing the choice asks for can land after those two, so the test goes
/// on once none is under way.
fn chosen_and_settled(api: &mut crate::Chilpa, output: Path) {
    api.use_output_as_chosen(output.0);
    relist(api);
    relist(api);
    listings_settled(api);
}

/// No listing is under way or asked for: the stand-in answers at once, so
/// one lands within milliseconds and the count then holds still.
fn listings_settled(api: &crate::Chilpa) {
    let mut seen = api.outputs_listing.published();
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        let now = api.outputs_listing.published();
        if now == seen {
            return;
        }
        seen = now;
    }
    panic!("the outputs kept being listed");
}

/// A track in the queue at that second, sounding.
fn sounding(api: &mut crate::Chilpa, seconds: f64) {
    api.queue = vec!["/music/fixture.flac".into()];
    api.now.path = "/music/fixture.flac".into();
    api.now.seconds = seconds;
    (api.now.playing, api.now.paused) = (true, false);
}

fn paused_at(api: &crate::Chilpa, seconds: f64) -> bool {
    api.now.playing && api.now.paused && api.restored_at == Some(seconds)
}

/// The profiles as written, once the writer is done.
fn saved(api: &crate::Chilpa) -> ProfileStore {
    assert!(api.routing.flush(Duration::from_secs(5)), "the profiles were not written");
    ProfileStore::load(&chilpa_dirs::config().join(FILE_NAME))
}

/// The profiles file as written, read as plain JSON.
fn written(api: &crate::Chilpa) -> serde_json::Value {
    assert!(api.routing.flush(Duration::from_secs(5)), "the profiles were not written");
    let text = std::fs::read_to_string(chilpa_dirs::config().join(FILE_NAME)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// The device the user wants, as written.
fn wanted(api: &crate::Chilpa) -> String {
    written(api)["wanted"]["device"].as_str().unwrap_or_default().to_string()
}

/// Whether the device's profile says it was chosen.
fn chosen_mark(api: &crate::Chilpa, device: &str) -> Option<bool> {
    let file = written(api);
    let profile = file["profiles"].as_array()?.iter().find(|p| p["device_key"] == device)?.clone();
    Some(profile["chosen"].as_bool().unwrap_or(false))
}

fn option<'a>(store: &'a ProfileStore, device: &str, key: &str) -> Option<&'a str> {
    store.get(device)?.options.get(key).map(String::as_str)
}

/// What the four per-device options play with now.
fn in_force(api: &crate::Chilpa) -> (bool, bool, bool, &'static str) {
    (api.exclusive(), api.reserving(), api.forcing_rate(), api.dsd_mode().key())
}

/// The output the settings hold, once the writer is done.
fn remembered(api: &crate::Chilpa) -> String {
    assert!(api.routing.flush(Duration::from_secs(5)), "the settings were not written");
    chilpa_core::settings::load().output
}

fn lock(api: &mut crate::Chilpa, on: bool) {
    assert!(api.adjust(LOCK, &on.to_string()));
}

#[test]
fn the_refresh_button_lets_go_and_lists_after_the_device_had_time() {
    // 13. The DAC is taken from the server while a track sounds: its node
    // is back once the play lets go of the card.
    if !own("the_refresh_button_lets_go_and_lists_after_the_device_had_time") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, DAC], 0);
    chosen_and_settled(&mut api, DAC);
    sounding(&mut api, 8.0);
    *held.lock().unwrap() = vec![DEFAULT, DAC, DAC_NODE];
    let published = api.outputs_listing.published();
    api.refresh_outputs();
    assert!(api.now.paused, "the play did not let go of the device");
    api.advance_output_routing();
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(api.outputs_listing.published(), published, "listed before the device was given time");
    std::thread::sleep(Duration::from_millis(250));
    api.advance_output_routing();
    assert!(wait_until(|| api.outputs_listing.published() > published, Duration::from_secs(5)), "the outputs were not listed again");
    assert_eq!(api.outputs_listing.found().devices.key_of(DAC_NODE.0), Some(DAC_KEY), "the DAC's node is not listed");
    api.advance_output_routing();
    assert_eq!(api.chosen_output().0, DAC.0, "the node coming back moved the output");
}

#[test]
fn choosing_an_output_and_its_options_saves_its_profile() {
    if !own("choosing_an_output_and_its_options_saves_its_profile") {
        return;
    }
    let (mut api, _held) = machine(&[DEFAULT, MAC_DAC, MAC_SPEAKERS], 0);
    api.use_output_as_chosen(MAC_DAC.0);
    api.set_exclusive(true);
    api.set_dsd_mode("native");
    let store = saved(&api);
    assert_eq!(store.get(MAC_DAC.2).map(|p| p.output_id.as_str()), Some(MAC_DAC.0), "the chosen output has no profile");
    assert_eq!(option(&store, MAC_DAC.2, OPTION_EXCLUSIVE), Some("true"));
    assert_eq!(option(&store, MAC_DAC.2, OPTION_DSD_MODE), Some("native"));
    // Another output chosen goes first, and each keeps its own options.
    api.use_output_as_chosen(MAC_SPEAKERS.0);
    api.set_exclusive(false);
    let store = saved(&api);
    assert_eq!(store.profiles().first().map(|p| p.output_id.as_str()), Some(MAC_SPEAKERS.0));
    assert_eq!(option(&store, MAC_DAC.2, OPTION_EXCLUSIVE), Some("true"));
    assert_eq!(option(&store, MAC_SPEAKERS.2, OPTION_EXCLUSIVE), Some("false"));
    // File capture keeps no profile.
    api.use_output_as_chosen("file:capture");
    assert_eq!(saved(&api).len(), 2);
}

#[test]
fn a_manual_choice_on_safe_options_is_a_chosen_profile_and_the_wanted_output() {
    // 11. Chosen while the DAC was away and the default stood in for it.
    if !own("a_manual_choice_on_safe_options_is_a_chosen_profile_and_the_wanted_output") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, SPEAKERS, DAC], 0);
    chosen_and_settled(&mut api, DAC);
    plug(&mut api, &held, &[DEFAULT, SPEAKERS]);
    assert_eq!(api.chosen_output().0, DEFAULT.0);
    api.use_output_as_chosen(SPEAKERS.0);
    assert_eq!(api.chosen_output().0, SPEAKERS.0, "the stand-in kept the output");
    assert_eq!(in_force(&api), (false, false, false, "pcm"));
    assert_eq!(chosen_mark(&api, SPEAKERS.2), Some(true), "a choice on safe options kept no chosen profile");
    assert_eq!(wanted(&api), SPEAKERS.2);
    assert_eq!(remembered(&api), SPEAKERS.0);
}

#[test]
fn choosing_a_device_with_no_profile_plays_it_safe_and_the_dac_gets_its_own_back() {
    if !own("choosing_a_device_with_no_profile_plays_it_safe_and_the_dac_gets_its_own_back") {
        return;
    }
    let (mut api, _held) = machine(&[MAC_DAC, MAC_SPEAKERS], 0);
    api.use_output_as_chosen(MAC_DAC.0);
    api.set_exclusive(true);
    api.set_reserving(true);
    api.set_forcing_rate(true);
    api.set_dsd_mode("native");
    api.use_output_as_chosen(MAC_SPEAKERS.0);
    assert_eq!(in_force(&api), (false, false, false, "pcm"), "the output with no profile took the DAC's options");
    let store = saved(&api);
    assert_eq!(option(&store, MAC_DAC.2, OPTION_EXCLUSIVE), Some("true"), "the DAC's profile changed");
    assert_eq!(option(&store, MAC_DAC.2, OPTION_DSD_MODE), Some("native"), "the DAC's profile changed");
    assert_eq!(option(&store, MAC_SPEAKERS.2, OPTION_EXCLUSIVE), Some("false"));
    api.use_output_as_chosen(MAC_DAC.0);
    assert_eq!(in_force(&api), (true, true, true, "native"), "the DAC came back without its profile");
}

#[test]
fn an_option_changed_is_saved_to_the_output_in_use_only() {
    if !own("an_option_changed_is_saved_to_the_output_in_use_only") {
        return;
    }
    let (mut api, _held) = machine(&[MAC_DAC, MAC_SPEAKERS], 0);
    api.use_output_as_chosen(MAC_DAC.0);
    api.set_exclusive(true);
    api.use_output_as_chosen(MAC_SPEAKERS.0);
    api.set_reserving(true);
    let store = saved(&api);
    assert_eq!(option(&store, MAC_SPEAKERS.2, OPTION_RESERVE), Some("true"));
    assert_eq!(option(&store, MAC_SPEAKERS.2, OPTION_EXCLUSIVE), Some("false"), "the speakers took the DAC's option");
    assert_eq!(option(&store, MAC_DAC.2, OPTION_EXCLUSIVE), Some("true"));
    assert_eq!(option(&store, MAC_DAC.2, OPTION_RESERVE), Some("false"), "the DAC took the speakers' option");
}

#[test]
fn hardware_volume_and_channel_mode_go_with_each_device() {
    // M-5: kept per device, seeded from what settings held.
    if !own("hardware_volume_and_channel_mode_go_with_each_device") {
        return;
    }
    before_profiles(MAC_DAC.0, &[("audio.hwVolume", "true"), ("audio.channelMode", "stereo")]);
    let (mut api, _held) = machine(&[MAC_DAC, MAC_SPEAKERS], 0);
    relist(&mut api);
    let store = saved(&api);
    assert_eq!(option(&store, MAC_DAC.2, "audio.hwVolume"), Some("true"), "the hardware volume was not kept for the DAC");
    assert_eq!(option(&store, MAC_DAC.2, "audio.channelMode"), Some("stereo"));
    assert!(api.stereo_downmix_enabled());
    api.use_output_as_chosen(MAC_SPEAKERS.0);
    assert!(!api.stereo_downmix_enabled(), "the speakers took the DAC's channel mode");
    assert_eq!(option(&saved(&api), MAC_SPEAKERS.2, "audio.hwVolume"), Some("false"), "the speakers took the DAC's hardware volume");
    api.use_output_as_chosen(MAC_DAC.0);
    assert!(api.stereo_downmix_enabled(), "the DAC came back without its channel mode");
}

#[test]
fn an_update_on_linux_keeps_the_implicit_dop_as_the_profile_of_the_remembered_output() {
    // 15. Options set before this version, on a remembered output.
    if !own("an_update_on_linux_keeps_the_implicit_dop_as_the_profile_of_the_remembered_output") {
        return;
    }
    before_profiles(DAC.0, &[("audio.exclusive", "true"), ("audio.reserve", "true")]);
    let (mut api, _held) = machine(&[DEFAULT, DAC], 0);
    relist(&mut api);
    let store = saved(&api);
    assert_eq!(option(&store, DAC_KEY, OPTION_EXCLUSIVE), Some("true"), "the user's options were not kept for the DAC");
    // An unset DSD delivery is kept as what it plays with: DoP on Linux.
    let unset = if cfg!(target_os = "linux") { "dop" } else { "pcm" };
    assert_eq!(option(&store, DAC_KEY, OPTION_DSD_MODE), Some(unset));
    // Moving away and back loses nothing.
    api.use_output_as_chosen(DEFAULT.0);
    assert_eq!(in_force(&api), (false, false, false, "pcm"), "a new device got the implicit DoP");
    api.use_output_as_chosen(DAC.0);
    assert_eq!(in_force(&api), (true, true, false, unset));
}

#[test]
fn at_start_the_wanted_output_that_is_there_moves_nothing() {
    // 1.
    if !own("at_start_the_wanted_output_that_is_there_moves_nothing") {
        return;
    }
    before_profiles(DAC.0, &[("audio.exclusive", "true")]);
    let (mut api, _held) = machine(&[DEFAULT, SPEAKERS, DAC, DAC_NODE], 1_000);
    relist(&mut api);
    assert_eq!(api.chosen_output().0, DAC.0, "the first listing moved the output");
    relist(&mut api);
    assert_eq!(api.chosen_output().0, DAC.0, "the second listing moved the output");
    assert!(api.exclusive(), "the DAC opens without its profile");
    assert_eq!(wanted(&api), DAC_KEY);
}

#[test]
fn nothing_moves_on_the_first_listing_and_a_change_waits_for_the_debounce() {
    if !own("nothing_moves_on_the_first_listing_and_a_change_waits_for_the_debounce") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, SPEAKERS, DAC], 0);
    chosen_and_settled(&mut api, DAC);
    drop(api);
    // Chilpa starts again before the sound server lists the DAC.
    let (mut api, _held) = machine(&[DEFAULT, SPEAKERS], 300);
    drop(held);
    api.advance_output_routing();
    assert_eq!(api.chosen_output().0, DAC.0, "the first listing moved the output");
    relist(&mut api);
    assert_eq!(api.chosen_output().0, DAC.0, "a listing inside the debounce moved the output");
    std::thread::sleep(Duration::from_millis(350));
    // The router asks for the listing that confirms it.
    let published = api.outputs_listing.published();
    api.advance_output_routing();
    assert!(wait_until(|| api.outputs_listing.published() > published, Duration::from_secs(5)), "no confirming listing was asked for");
    api.advance_output_routing();
    assert_eq!(api.chosen_output().0, DEFAULT.0, "a DAC still missing once settled was kept");
}

#[test]
fn at_start_without_the_wanted_output_the_default_stands_in_and_it_is_gone_back_to() {
    // 2.
    if !own("at_start_without_the_wanted_output_the_default_stands_in_and_it_is_gone_back_to") {
        return;
    }
    let (mut api, _held) = machine(&[DEFAULT, SPEAKERS, DAC], 0);
    chosen_and_settled(&mut api, DAC);
    let (mut api, held) = restart(api, &[DEFAULT, SPEAKERS]);
    relist(&mut api);
    relist(&mut api);
    assert_eq!(api.chosen_output().0, DEFAULT.0, "nothing stood in for the missing DAC");
    assert!(!api.now.playing, "a start paused something");
    assert_eq!(remembered(&api), DAC.0, "the stand-in was written as the user's output");
    assert_eq!(wanted(&api), DAC_KEY);
    plug(&mut api, &held, &[DEFAULT, SPEAKERS, DAC]);
    assert_eq!(api.chosen_output().0, DAC.0, "the DAC that came back was not gone back to");
}

#[test]
fn at_start_without_the_locked_output_play_goes_to_the_default_and_the_dac_takes_it_back() {
    // 3.
    if !own("at_start_without_the_locked_output_play_goes_to_the_default_and_the_dac_takes_it_back") {
        return;
    }
    let (mut api, _held) = machine(&[DEFAULT, SPEAKERS, DAC], 0);
    chosen_and_settled(&mut api, DAC);
    lock(&mut api, true);
    let (mut api, held) = restart(api, &[DEFAULT, SPEAKERS]);
    relist(&mut api);
    relist(&mut api);
    let asked = api.chosen_output().0;
    let (to, said) = api.launch_output(&asked).unwrap();
    assert_eq!(to, DEFAULT.0, "the play did not sound on the stand-in");
    assert!(said.contains("locked output"), "the lock's notice was not said: {said:?}");
    sounding(&mut api, 3.0);
    plug(&mut api, &held, &[DEFAULT, SPEAKERS, DAC]);
    assert_eq!(api.chosen_output().0, DAC.0);
    assert!(paused_at(&api, 3.0), "the play on the stand-in was not paused");
    assert!(api.now.error.contains("dac"), "the DAC's return was not said: {}", api.now.error);
    assert!(api.device_locked());
    assert_eq!(wanted(&api), DAC_KEY, "the lock moved");
}

#[test]
fn a_known_dac_that_arrives_as_another_card_pauses_the_play_and_brings_its_profile() {
    // 4.
    if !own("a_known_dac_that_arrives_as_another_card_pauses_the_play_and_brings_its_profile") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, SPEAKERS, DAC, DAC_NODE], 0);
    chosen_and_settled(&mut api, DAC);
    api.set_exclusive(true);
    api.set_dsd_mode("native");
    api.use_output_as_chosen(SPEAKERS.0);
    plug(&mut api, &held, &[DEFAULT, SPEAKERS]);
    sounding(&mut api, 30.0);
    plug(&mut api, &held, &[DEFAULT, SPEAKERS, DAC_AGAIN, DAC_NODE]);
    assert_eq!(api.chosen_output().0, DAC_AGAIN.0, "the known DAC did not take the output");
    assert!(paused_at(&api, 30.0), "the play was not paused where it was");
    assert_eq!(in_force(&api), (true, false, false, "native"), "the DAC did not bring its profile");
    assert!(api.now.error.contains("dac"), "{}", api.now.error);
    let (api, _held) = restart(api, &[DEFAULT, SPEAKERS, DAC_AGAIN, DAC_NODE]);
    assert_eq!(api.chosen_output().0, DAC_AGAIN.0, "the DAC was not the output after a restart");
    assert_eq!(wanted(&api), DAC_KEY);
}

#[test]
fn a_device_never_chosen_only_appears() {
    // 5.
    if !own("a_device_never_chosen_only_appears") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, SPEAKERS, DAC], 0);
    chosen_and_settled(&mut api, DAC);
    sounding(&mut api, 2.0);
    plug(&mut api, &held, &[DEFAULT, SPEAKERS, DAC, HEADSET]);
    assert_eq!(api.chosen_output().0, DAC.0);
    assert!(!api.now.paused, "a new device paused the play");
    assert!(saved(&api).get(HEADSET.2).is_none(), "a device nobody chose got a profile");
}

#[test]
fn a_known_dac_that_arrives_under_the_lock_only_appears() {
    // 6. I-2.
    if !own("a_known_dac_that_arrives_under_the_lock_only_appears") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, SPEAKERS, DAC], 0);
    chosen_and_settled(&mut api, DAC);
    api.use_output_as_chosen(SPEAKERS.0);
    lock(&mut api, true);
    plug(&mut api, &held, &[DEFAULT, SPEAKERS]);
    sounding(&mut api, 4.0);
    plug(&mut api, &held, &[DEFAULT, SPEAKERS, DAC]);
    assert_eq!(api.chosen_output().0, SPEAKERS.0, "the DAC took a locked output");
    assert!(!api.now.paused, "the DAC paused a locked play");
    assert_eq!(remembered(&api), SPEAKERS.0, "the lock moved");
    assert_eq!(wanted(&api), SPEAKERS.2);
    let (mut api, held) = restart(api, &[DEFAULT, SPEAKERS]);
    plug(&mut api, &held, &[DEFAULT, SPEAKERS, DAC]);
    assert_eq!(api.chosen_output().0, SPEAKERS.0, "the lock moved after a restart");
    assert_eq!(remembered(&api), SPEAKERS.0);
}

#[test]
fn a_locked_dac_that_leaves_holds_the_play_and_is_gone_back_to_also_after_a_restart() {
    // 7.
    if !own("a_locked_dac_that_leaves_holds_the_play_and_is_gone_back_to_also_after_a_restart") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, DAC], 0);
    chosen_and_settled(&mut api, DAC);
    lock(&mut api, true);
    sounding(&mut api, 5.0);
    plug(&mut api, &held, &[DEFAULT]);
    assert!(paused_at(&api, 5.0), "the play was not paused where it was");
    assert!(api.now.error.contains("disconnected"), "{}", api.now.error);
    assert_eq!(remembered(&api), DAC.0, "a disconnect moved the lock");
    plug(&mut api, &held, &[DEFAULT, DAC]);
    assert_eq!(api.chosen_output().0, DAC.0);
    assert!(api.now.error.contains("dac"), "the DAC's return was not said: {}", api.now.error);
    // Chilpa starts again while the DAC is away.
    let (mut api, held) = restart(api, &[DEFAULT]);
    plug(&mut api, &held, &[DEFAULT]);
    sounding(&mut api, 6.0);
    plug(&mut api, &held, &[DEFAULT, DAC]);
    assert_eq!(api.chosen_output().0, DAC.0, "the locked DAC was not gone back to after a restart");
    assert!(paused_at(&api, 6.0));
    assert!(api.device_locked());
}

#[test]
fn the_wanted_output_that_leaves_unlocked_falls_back_paused_and_comes_back_by_itself() {
    // 8.
    if !own("the_wanted_output_that_leaves_unlocked_falls_back_paused_and_comes_back_by_itself") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, DAC], 0);
    chosen_and_settled(&mut api, DAC);
    api.set_exclusive(true);
    api.set_dsd_mode("native");
    sounding(&mut api, 12.5);
    plug(&mut api, &held, &[DEFAULT]);
    assert_eq!(api.chosen_output().0, DEFAULT.0, "the departed output was kept");
    assert!(paused_at(&api, 12.5), "the play was not paused where it was");
    assert_eq!(in_force(&api), (false, false, false, "pcm"), "the stand-in kept the DAC's options");
    assert_eq!(remembered(&api), DAC.0, "the stand-in was written as the user's output");
    assert_eq!(wanted(&api), DAC_KEY);
    plug(&mut api, &held, &[DEFAULT, DAC]);
    assert_eq!(api.chosen_output().0, DAC.0, "the DAC was not gone back to");
    assert_eq!(in_force(&api), (true, false, false, "native"), "the DAC came back without its options");
    assert!(paused_at(&api, 12.5), "the paused track moved");
}

#[test]
fn a_device_that_goes_falls_back_paused_and_comes_back_with_its_options() {
    if !own("a_device_that_goes_falls_back_paused_and_comes_back_with_its_options") {
        return;
    }
    let (mut api, held) = machine(&[MAC_SPEAKERS, MAC_DAC], 0);
    chosen_and_settled(&mut api, MAC_DAC);
    api.set_exclusive(true);
    // A track the departed device failed: stopped on its error, where it was.
    sounding(&mut api, 12.5);
    (api.now.playing, api.now.paused) = (false, false);
    api.now.error = "the device is gone".into();
    api.routing.play_failed();
    plug(&mut api, &held, &[MAC_SPEAKERS]);
    assert_eq!(api.chosen_output().0, MAC_SPEAKERS.0, "the departed output was kept");
    assert!(paused_at(&api, 12.5), "the failed play was not left paused");
    assert!(api.now.error.contains("disconnected"), "{}", api.now.error);
    // An option chosen while on the speakers is the speakers'.
    api.set_exclusive(false);
    plug(&mut api, &held, &[MAC_SPEAKERS, MAC_DAC]);
    assert_eq!(api.chosen_output().0, MAC_DAC.0, "the DAC that came back was not chosen");
    assert!(api.exclusive(), "the DAC came back without its options");
    assert!(paused_at(&api, 12.5), "the paused track moved");
    plug(&mut api, &held, &[MAC_SPEAKERS]);
    assert!(!api.exclusive(), "the speakers lost the option chosen for them");
}

#[test]
fn an_update_with_safe_options_keeps_the_remembered_output_on_a_mac_and_windows() {
    // 14. I-1.
    if !own("an_update_with_safe_options_keeps_the_remembered_output_on_a_mac_and_windows") {
        return;
    }
    for (dac, speakers) in [(MAC_DAC, MAC_SPEAKERS), (WIN_DAC, WIN_SPEAKERS)] {
        before_profiles(dac.0, &[]);
        let (mut api, held) = machine(&[speakers, dac], 0);
        relist(&mut api);
        assert_eq!(chosen_mark(&api, dac.2), Some(true), "{}: the remembered output kept no chosen profile", dac.0);
        assert_eq!(wanted(&api), dac.2);
        plug(&mut api, &held, &[speakers]);
        assert_eq!(api.chosen_output().0, speakers.0);
        plug(&mut api, &held, &[speakers, dac]);
        assert_eq!(api.chosen_output().0, dac.0, "{}: the DAC with safe options was not gone back to", dac.0);
        drop(api);
        let _ = std::fs::remove_file(chilpa_dirs::config().join(FILE_NAME));
    }
}

#[test]
fn an_update_with_the_lock_and_a_remembered_output_wants_it() {
    // 16.
    if !own("an_update_with_the_lock_and_a_remembered_output_wants_it") {
        return;
    }
    before_profiles(DAC.0, &[(LOCK, "true")]);
    let (mut api, held) = machine(&[DEFAULT, DAC], 0);
    relist(&mut api);
    assert_eq!(wanted(&api), DAC_KEY, "the remembered output is not the wanted one");
    assert!(api.device_locked());
    sounding(&mut api, 7.0);
    plug(&mut api, &held, &[DEFAULT]);
    assert!(paused_at(&api, 7.0));
    assert_eq!(remembered(&api), DAC.0, "a disconnect moved the lock");
    plug(&mut api, &held, &[DEFAULT, DAC]);
    assert_eq!(api.chosen_output().0, DAC.0);
    assert!(api.now.error.contains("dac"), "the locked DAC was not gone back to: {}", api.now.error);
}

#[test]
fn an_update_with_the_card_away_waits_for_it_and_gives_no_other_card_its_options() {
    // 17. M-1.
    if !own("an_update_with_the_card_away_waits_for_it_and_gives_no_other_card_its_options") {
        return;
    }
    before_profiles(DAC.0, &[("audio.exclusive", "true")]);
    let (mut api, held) = machine(&[DEFAULT, SPEAKERS], 0);
    plug(&mut api, &held, &[DEFAULT, SPEAKERS]);
    assert!(saved(&api).is_empty(), "a profile was kept for a card nobody can name");
    assert!(api.exclusive(), "the options set before profiles were dropped");
    // Another card comes in, on another number.
    plug(&mut api, &held, &[DEFAULT, SPEAKERS, HEADSET]);
    assert!(saved(&api).get(HEADSET.2).is_none(), "another card took the DAC's options");
    plug(&mut api, &held, &[DEFAULT, SPEAKERS, HEADSET, DAC]);
    let store = saved(&api);
    assert_eq!(option(&store, DAC_KEY, OPTION_EXCLUSIVE), Some("true"), "the DAC that appeared did not get its options");
    assert_eq!(wanted(&api), DAC_KEY);
}

#[test]
fn a_card_renumbered_after_an_unplug_is_not_the_dac() {
    // 18. R1 #1: a headset on the number the DAC had.
    if !own("a_card_renumbered_after_an_unplug_is_not_the_dac") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, SPEAKERS, DAC], 0);
    chosen_and_settled(&mut api, DAC);
    api.set_exclusive(true);
    // Listed once, not settled yet.
    *held.lock().unwrap() = vec![DEFAULT, SPEAKERS, HEADSET_ON_8];
    assert!(api.outputs_listing.fresh(Duration::from_secs(5)).is_some());
    let asked = api.chosen_output().0;
    let (to, said) = api.launch_output(&asked).unwrap();
    assert_ne!(to, HEADSET_ON_8.0, "the headset was taken for the DAC");
    assert!(said.contains("disconnected"), "the play elsewhere was not said: {said:?}");
    assert!(!api.exclusive(), "the output played on took the DAC's options");
    relist(&mut api);
    relist(&mut api);
    assert_ne!(api.chosen_output().0, HEADSET_ON_8.0);
    assert!(saved(&api).get(HEADSET_ON_8.2).is_none(), "the headset got a profile");
}

#[test]
fn a_reserved_dac_whose_node_leaves_and_comes_back_moves_nothing() {
    // 19. R1 #2.
    if !own("a_reserved_dac_whose_node_leaves_and_comes_back_moves_nothing") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, DAC, DAC_NODE], 0);
    chosen_and_settled(&mut api, DAC);
    sounding(&mut api, 9.0);
    plug(&mut api, &held, &[DEFAULT, DAC]);
    assert_eq!(api.chosen_output().0, DAC.0, "the node leaving moved the output");
    plug(&mut api, &held, &[DEFAULT, DAC, DAC_NODE]);
    assert_eq!(api.chosen_output().0, DAC.0, "the node coming back moved the output");
    assert!(!api.now.paused, "the play was paused");
}

#[test]
fn the_hotplug_writes_no_settings_and_the_readers_see_its_decision() {
    // 21. M-3.
    if !own("the_hotplug_writes_no_settings_and_the_readers_see_its_decision") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, SPEAKERS, DAC], 0);
    chosen_and_settled(&mut api, DAC);
    api.set_exclusive(true);
    api.use_output_as_chosen(SPEAKERS.0);
    assert!(api.routing.flush(Duration::from_secs(5)));
    let settings = chilpa_dirs::config().join("settings.conf");
    crate::settle_preferences(Duration::from_secs(5));
    let before = std::fs::read(&settings).unwrap();
    api.routing.hold_writes(true);
    plug(&mut api, &held, &[DEFAULT, SPEAKERS]);
    plug(&mut api, &held, &[DEFAULT, SPEAKERS, DAC]);
    assert_eq!(api.chosen_output().0, DAC.0, "the reader did not see the DAC that came in");
    assert!(api.exclusive(), "the reader did not see the DAC's options");
    assert_eq!(std::fs::read(&settings).unwrap(), before, "the hotplug wrote the settings on the caller");
    api.routing.hold_writes(false);
    assert!(api.routing.flush(Duration::from_secs(5)));
    assert_eq!(remembered(&api), DAC.0, "the wanted output was not written behind");
}

#[test]
fn an_option_changed_while_the_default_moves_is_saved_to_the_open_device() {
    // 12, with the ids of a Mac and of ALSA cards.
    if !own("an_option_changed_while_the_default_moves_is_saved_to_the_open_device") {
        return;
    }
    use chilpa_core::output_evidence::{Delivery, Observation, Route, SampleFormat, StreamFormat};
    for (dac, speakers) in [(MAC_DAC, MAC_SPEAKERS), (DAC, SPEAKERS)] {
        // Nothing remembered: the play went to the first output, the DAC.
        let (mut api, held) = machine(&[dac, speakers], 0);
        let format = StreamFormat::new(SampleFormat::S16, 44_100, 2);
        api.audio_output.route = Some(Route {
            revision: 1,
            device: dac.0.into(),
            delivery: Delivery { requested: format, opened: format, transforms: Vec::new() },
            planned_processing: Vec::new(),
            exclusive_requested: true,
            observation: Observation::default(),
        });
        api.now.playing = true;
        // Taken alone, the DAC hands the system's default to the speakers.
        *held.lock().unwrap() = vec![speakers, dac];
        assert!(api.outputs_listing.fresh(Duration::from_secs(5)).is_some());
        api.set_exclusive(true);
        let store = saved(&api);
        assert_eq!(option(&store, dac.2, OPTION_EXCLUSIVE), Some("true"), "{}: the open DAC did not keep its option", dac.0);
        assert_ne!(option(&store, speakers.2, OPTION_EXCLUSIVE), Some("true"), "{}: the speakers took the DAC's exclusive", dac.0);
        api.now.playing = false;
        drop(api);
        let _ = std::fs::remove_file(chilpa_dirs::config().join(FILE_NAME));
    }
}

#[test]
fn a_locked_output_that_is_gone_plays_the_fallback_on_its_own_options() {
    if !own("a_locked_output_that_is_gone_plays_the_fallback_on_its_own_options") {
        return;
    }
    let (mut api, held) = machine(&[MAC_SPEAKERS, MAC_DAC], 0);
    api.use_output_as_chosen(MAC_DAC.0);
    lock(&mut api, true);
    api.set_exclusive(true);
    api.set_dsd_mode("native");
    // Gone, and listed as gone: the play opens the DAC, which does not open.
    *held.lock().unwrap() = vec![MAC_SPEAKERS];
    assert!(api.outputs_listing.fresh(Duration::from_secs(5)).is_some());
    let track = tempfile::Builder::new().suffix(".flac").tempfile().unwrap();
    api.replace_queue(vec![track.path().display().to_string()]);
    api.spawn(0, MAC_DAC.0, false);
    api.player_failed("The output could not be opened.".into(), 0, false);
    assert_eq!(in_use(&mut api), MAC_SPEAKERS.0);
    assert!(api.now.error.contains("locked output"), "{}", api.now.error);
    assert_eq!(in_force(&api), (false, false, false, "pcm"), "the fallback opened with the locked DAC's options");
    let store = saved(&api);
    assert_eq!(option(&store, MAC_DAC.2, OPTION_EXCLUSIVE), Some("true"), "the pinned DAC has no profile");
    api.stop();
    *held.lock().unwrap() = vec![MAC_SPEAKERS, MAC_DAC];
    assert_eq!(api.launch_output(MAC_DAC.0), Some((MAC_DAC.0.to_string(), String::new())));
    assert_eq!(in_force(&api), (true, false, false, "native"), "the DAC came back without its options");
}

#[test]
fn a_stopped_play_stays_stopped_when_its_device_leaves() {
    // 24. R1 #5.
    if !own("a_stopped_play_stays_stopped_when_its_device_leaves") {
        return;
    }
    let (mut api, held) = machine(&[MAC_SPEAKERS, MAC_DAC], 0);
    chosen_and_settled(&mut api, MAC_DAC);
    sounding(&mut api, 40.0);
    // A failure, then a stop; and a notice of this feature's own on screen.
    api.routing.play_failed();
    api.stop();
    api.now.error = "Output switched to DAC.".into();
    plug(&mut api, &held, &[MAC_SPEAKERS]);
    assert_eq!(api.chosen_output().0, MAC_SPEAKERS.0);
    assert!(!api.now.playing, "a stopped play was turned into a paused one");
    assert_eq!(api.restored_at, None);
}

// Round 3: the router decides against what sounds, and a play never waits.

/// A play from the window, answered as the machine answers it: an output
/// that is not listed does not open. The track is a file that is there and
/// is not audio, and the ids are a Mac's, so nothing sounds.
fn play_on_the_machine(api: &mut crate::Chilpa, held: &Listed, track: &tempfile::NamedTempFile) {
    api.replace_queue(vec![track.path().display().to_string()]);
    let asked = api.chosen_output().0;
    api.spawn(0, &asked, false);
    let opened = in_use(api);
    if !held.lock().unwrap().iter().any(|(id, _, _)| *id == opened) {
        api.player_failed("The output could not be opened.".into(), 0, false);
    }
}

/// The output the last play opened.
fn in_use(api: &mut crate::Chilpa) -> String {
    api.routing.router().in_use().map(|route| route.output.clone()).unwrap_or_default()
}

#[test]
fn a_play_before_the_first_listing_settles_goes_on_where_it_sounds() {
    // 3a, case A: Chilpa starts without the DAC and Play comes before the
    // first listing settles.
    if !own("a_play_before_the_first_listing_settles_goes_on_where_it_sounds") {
        return;
    }
    let track = tempfile::Builder::new().suffix(".flac").tempfile().unwrap();
    for locked in [false, true] {
        let (mut api, _held) = machine(&[MAC_SPEAKERS, MAC_DAC], 0);
        chosen_and_settled(&mut api, MAC_DAC);
        lock(&mut api, locked);
        let (mut api, held) = restart(api, &[MAC_SPEAKERS]);
        play_on_the_machine(&mut api, &held, &track);
        assert!(api.now.playing && !api.now.paused, "locked={locked}: the play did not go on");
        assert_eq!(in_use(&mut api), MAC_SPEAKERS.0, "locked={locked}: the play is not on the stand-in");
        let notice = if locked { "locked output" } else { "disconnected" };
        assert!(api.now.error.contains(notice) && api.now.error.contains("speakers"), "locked={locked}: {}", api.now.error);
        relist(&mut api);
        relist(&mut api);
        assert!(!api.now.paused, "locked={locked}: the settled listing paused the play on the stand-in");
        assert!(api.now.error.contains("speakers"), "locked={locked}: the notice changed: {}", api.now.error);
        assert_eq!(api.chosen_output().0, MAC_SPEAKERS.0, "locked={locked}");
        api.stop();
    }
}

#[test]
fn a_play_inside_the_debounce_after_the_dac_is_back_opens_it_and_is_left_alone() {
    // 3a, case B: the DAC is plugged in again and Play comes before the
    // router settles its return.
    if !own("a_play_inside_the_debounce_after_the_dac_is_back_opens_it_and_is_left_alone") {
        return;
    }
    for locked in [false, true] {
        let (mut api, held) = machine(&[DEFAULT, SPEAKERS, DAC], 0);
        chosen_and_settled(&mut api, DAC);
        lock(&mut api, locked);
        plug(&mut api, &held, &[DEFAULT, SPEAKERS]);
        assert_eq!(api.chosen_output().0, DEFAULT.0, "locked={locked}: nothing stood in");
        *held.lock().unwrap() = vec![DEFAULT, SPEAKERS, DAC];
        relist(&mut api);
        let asked = api.chosen_output().0;
        let (to, said) = api.launch_output(&asked).unwrap();
        assert_eq!((to.as_str(), said.as_str()), (DAC.0, ""), "locked={locked}: the play did not open the DAC that is back");
        sounding(&mut api, 1.0);
        relist(&mut api);
        assert!(!api.now.paused, "locked={locked}: the router paused a play already on the DAC");
        assert_eq!(api.chosen_output().0, DAC.0, "locked={locked}");
    }
}

#[test]
fn a_play_after_a_hotplug_does_not_wait_for_the_listing() {
    // 3b I-1: any device comes or goes, and listing the stacks takes 2 s.
    if !own("a_play_after_a_hotplug_does_not_wait_for_the_listing") {
        return;
    }
    use std::sync::atomic::{AtomicBool, Ordering};
    let slow = Arc::new(AtomicBool::new(false));
    let held: Listed = Arc::new(Mutex::new(vec![DEFAULT, SPEAKERS, DAC]));
    let (answering, waiting) = (Arc::clone(&held), Arc::clone(&slow));
    let mut api = crate::Chilpa::with_listing(Listing::with(Arc::new(move || {
        if waiting.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_secs(2));
        }
        answered_with(&answering.lock().unwrap())
    })));
    assert!(wait_until(|| api.outputs_listed(), Duration::from_secs(5)), "the stand-in listing did not answer");
    follow(&mut api, 0);
    chosen_and_settled(&mut api, DAC);
    *held.lock().unwrap() = vec![DEFAULT, SPEAKERS, DAC, HEADSET];
    slow.store(true, Ordering::SeqCst);
    // The stacks moved since the last look.
    api.outputs_listing.generation = "before".into();
    let asked = api.chosen_output().0;
    let started = std::time::Instant::now();
    let (to, _) = api.launch_output(&asked).unwrap();
    let took = started.elapsed();
    assert_eq!(to, DAC.0);
    assert!(took < Duration::from_millis(50), "the play waited {took:?} for the listing");
}

#[test]
fn a_locked_play_whose_output_does_not_open_goes_on_on_the_stand_in_and_says_so() {
    // The DAC is unplugged, listed once and not judged yet.
    if !own("a_locked_play_whose_output_does_not_open_goes_on_on_the_stand_in_and_says_so") {
        return;
    }
    let (mut api, held) = machine(&[MAC_SPEAKERS, MAC_DAC], 0);
    chosen_and_settled(&mut api, MAC_DAC);
    lock(&mut api, true);
    *held.lock().unwrap() = vec![MAC_SPEAKERS];
    relist(&mut api);
    let track = tempfile::Builder::new().suffix(".flac").tempfile().unwrap();
    api.replace_queue(vec![track.path().display().to_string()]);
    let asked = api.chosen_output().0;
    api.spawn(0, &asked, false);
    api.player_failed("The output could not be opened.".into(), 0, false);
    assert!(api.now.playing, "the play stopped instead of going on on the stand-in");
    assert!(api.now.error.contains("locked output") && api.now.error.contains("speakers"), "{}", api.now.error);
    assert_eq!(in_use(&mut api), MAC_SPEAKERS.0);
    assert_eq!(api.routing.wanted_output().as_deref(), Some(MAC_DAC.0), "the stand-in took the lock");
    assert!(api.device_locked());
    api.stop();
}

#[test]
fn an_old_copy_of_the_settings_saved_late_keeps_the_lock_on() {
    // 3a M-1: the window loaded the settings before the lock was turned on
    // and saves them after.
    if !own("an_old_copy_of_the_settings_saved_late_keeps_the_lock_on") {
        return;
    }
    let (mut api, _held) = machine(&[DEFAULT, DAC], 0);
    chosen_and_settled(&mut api, DAC);
    // Turned off once before, so the old copy holds the key.
    lock(&mut api, false);
    assert!(api.routing.flush(Duration::from_secs(5)));
    let stale = chilpa_core::settings::load();
    assert_eq!(stale.window.get(LOCK).map(String::as_str), Some("false"));
    lock(&mut api, true);
    assert!(api.routing.flush(Duration::from_secs(5)));
    chilpa_core::settings::save(&stale).unwrap();
    let (mut api, _held) = restart(api, &[DEFAULT, DAC]);
    relist(&mut api);
    assert!(api.device_locked(), "an old copy of the settings turned the lock off");
}

#[test]
fn a_choice_the_listing_does_not_name_yet_is_wanted_with_its_options_once_listed() {
    // 3a M-4: the DAC through ALSA's plug, chosen before a listing names it.
    if !own("a_choice_the_listing_does_not_name_yet_is_wanted_with_its_options_once_listed") {
        return;
    }
    const DAC_PLUG: Path = ("alsaplug:plughw:8,0", "dac", DAC_KEY);
    let (mut api, held) = machine(&[DEFAULT, SPEAKERS, DAC], 0);
    chosen_and_settled(&mut api, DAC);
    api.use_output_as_chosen(DAC_PLUG.0);
    assert_eq!(api.chosen_output().0, DAC_PLUG.0);
    api.set_exclusive(true);
    plug(&mut api, &held, &[DEFAULT, SPEAKERS, DAC, DAC_PLUG]);
    assert_eq!(wanted(&api), DAC_KEY, "the choice was dropped");
    assert_eq!(written(&api)["wanted"]["output"].as_str(), Some(DAC_PLUG.0));
    assert_eq!(option(&saved(&api), DAC_KEY, OPTION_EXCLUSIVE), Some("true"), "the option set while it waited was lost");
    assert!(api.exclusive());
    assert_eq!(api.chosen_output().0, DAC_PLUG.0);
}

// Round 4: a play that does not open never stays stopped while another
// output is there.

/// The poll runs until `what` holds, `most` at most. Says whether it did.
fn polled_until(api: &mut crate::Chilpa, what: impl Fn(&crate::Chilpa) -> bool, most: Duration) -> bool {
    let deadline = std::time::Instant::now() + most;
    while std::time::Instant::now() < deadline {
        api.advance_output_routing();
        if what(api) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

#[test]
fn a_play_on_a_listing_that_still_shows_the_unplugged_dac_goes_on_on_the_stand_in() {
    // 4b I-1, 4a M-1: the DAC is unplugged and no listing was made since,
    // and nothing else will make one. The play opens it and fails; the
    // listing asked then says it is gone.
    if !own("a_play_on_a_listing_that_still_shows_the_unplugged_dac_goes_on_on_the_stand_in") {
        return;
    }
    let track = tempfile::Builder::new().suffix(".flac").tempfile().unwrap();
    for locked in [false, true] {
        let (mut api, held) = machine(&[MAC_SPEAKERS, MAC_DAC], 0);
        chosen_and_settled(&mut api, MAC_DAC);
        lock(&mut api, locked);
        *held.lock().unwrap() = vec![MAC_SPEAKERS];
        play_on_the_machine(&mut api, &held, &track);
        assert!(polled_until(&mut api, |api| api.now.playing, Duration::from_secs(5)), "locked={locked}: the play stopped and stayed stopped");
        assert!(!api.now.paused, "locked={locked}: a play that was asked for was paused");
        assert_eq!(in_use(&mut api), MAC_SPEAKERS.0, "locked={locked}: the play is not on the stand-in");
        let notice = if locked { "locked output" } else { "disconnected" };
        assert!(api.now.error.contains(notice) && api.now.error.contains("speakers"), "locked={locked}: {}", api.now.error);
        relist(&mut api);
        relist(&mut api);
        assert!(!api.now.paused, "locked={locked}: the settled listing paused the play on the stand-in");
        assert!(api.now.error.contains(notice), "locked={locked}: the notice changed: {}", api.now.error);
        assert_eq!(api.routing.wanted_output().as_deref(), Some(MAC_DAC.0), "locked={locked}: the stand-in became the wanted output");
        api.stop();
    }
}

#[test]
fn a_dac_that_is_there_and_does_not_open_keeps_its_error() {
    // The DAC is busy or refuses the format: the listing asked after the
    // failure still shows it, so nothing stands in for it.
    if !own("a_dac_that_is_there_and_does_not_open_keeps_its_error") {
        return;
    }
    let (mut api, _held) = machine(&[MAC_SPEAKERS, MAC_DAC], 0);
    chosen_and_settled(&mut api, MAC_DAC);
    let track = tempfile::Builder::new().suffix(".flac").tempfile().unwrap();
    api.replace_queue(vec![track.path().display().to_string()]);
    api.spawn(0, MAC_DAC.0, false);
    let published = api.outputs_listing.published();
    api.player_failed("The output could not be opened.".into(), 0, false);
    assert!(wait_until(|| api.outputs_listing.published() > published, Duration::from_secs(5)), "no listing was asked after the failure");
    api.advance_output_routing();
    relist(&mut api);
    assert!(!api.now.playing, "a device that is there was left for a stand-in");
    assert_eq!(api.now.error, "The output could not be opened.");
    assert_eq!(in_use(&mut api), MAC_DAC.0);
}

#[test]
fn a_play_while_the_profiles_are_late_goes_on_on_the_stand_in_and_is_not_paused() {
    // 4a M-2: the first start after an update, the profiles read later than
    // a play waits for them, and the remembered DAC gone.
    if !own("a_play_while_the_profiles_are_late_goes_on_on_the_stand_in_and_is_not_paused") {
        return;
    }
    before_profiles(MAC_DAC.0, &[]);
    let held: Listed = Arc::new(Mutex::new(vec![MAC_SPEAKERS]));
    let answering = Arc::clone(&held);
    let mut api = crate::Chilpa::with_listing(Listing::with(Arc::new(move || answered_with(&answering.lock().unwrap()))));
    assert!(wait_until(|| api.outputs_listed(), Duration::from_secs(5)), "the stand-in listing did not answer");
    api.begin_routing(Session::default().following(0).reading_after(Duration::from_millis(500)));
    let track = tempfile::Builder::new().suffix(".flac").tempfile().unwrap();
    play_on_the_machine(&mut api, &held, &track);
    // At the play, not once the router judges a listing.
    assert!(api.now.playing && !api.now.paused, "the play stopped instead of going on on the stand-in");
    assert_eq!(in_use(&mut api), MAC_SPEAKERS.0, "the play is not on the stand-in");
    assert!(api.now.error.contains("disconnected") && api.now.error.contains("speakers"), "{}", api.now.error);
    relist(&mut api);
    relist(&mut api);
    assert!(api.now.playing && !api.now.paused, "the router paused the play on the stand-in");
    assert!(api.now.error.contains("speakers"), "the notice changed: {}", api.now.error);
    api.stop();
}

// Round 5: a play waiting for a listing is the user's until the user does
// something else, and the facade and the router choose one stand-in alike.

/// Another output of the Mac's, listed first.
const MAC_HDMI: Path = ("coreaudio:uid:fixture-routing-hdmi", "hdmi", "coreaudio:uid:fixture-routing-hdmi");

/// The DAC chosen and settled, then unplugged with no listing made since:
/// a play opens it, fails, and waits for the listing asked then. The failed
/// play is settled as the player's event settles it.
fn waiting_on_a_stale_listing(track: &tempfile::NamedTempFile) -> crate::Chilpa {
    let (mut api, held) = machine(&[MAC_HDMI, MAC_SPEAKERS, MAC_DAC], 0);
    chosen_and_settled(&mut api, MAC_DAC);
    *held.lock().unwrap() = vec![MAC_HDMI, MAC_SPEAKERS];
    play_on_the_machine(&mut api, &held, track);
    api.settle_plays();
    assert!(!api.now.playing && api.routing.awaiting().is_some(), "the play is not waiting for a listing");
    api
}

#[test]
fn a_waiting_play_moves_to_the_output_the_user_chooses() {
    // 5b I-1: the speakers are chosen before the listing comes.
    if !own("a_waiting_play_moves_to_the_output_the_user_chooses") {
        return;
    }
    let track = tempfile::Builder::new().suffix(".flac").tempfile().unwrap();
    let mut api = waiting_on_a_stale_listing(&track);
    api.use_output_as_chosen(MAC_SPEAKERS.0);
    assert!(api.now.playing, "the waiting play did not move to the output chosen");
    assert_eq!(api.routing.launched(), Some(MAC_SPEAKERS.0));
    relist(&mut api);
    relist(&mut api);
    assert_eq!(api.routing.launched(), Some(MAC_SPEAKERS.0), "the listing started the play elsewhere");
    assert_eq!(in_use(&mut api), MAC_SPEAKERS.0);
    assert!(!api.now.error.contains("disconnected"), "{}", api.now.error);
    api.stop();
}

/// The play in front of the window fails to open its output, which no
/// machine has, and the window reads it.
fn failed_there(api: &mut crate::Chilpa) {
    failed_unread(api);
    api.read_player_events();
}

/// The same, with the window not having read it.
fn failed_unread(api: &crate::Chilpa) {
    assert!(wait_until(|| api.current_launch().is_some_and(|launch| launch.ended()), Duration::from_secs(10)), "an output no machine has opened");
    // It counts as ended a moment before the word is on its way.
    std::thread::sleep(Duration::from_millis(50));
}

/// Two tracks asked for on the DAC, which was unplugged with no listing
/// made since, and a Next pressed as the first one opened, if `next`. The
/// output fails, and the play waits for the listing asked then.
fn waiting_after_a_next(folder: &tempfile::TempDir, next: bool, paused: bool) -> crate::Chilpa {
    let (mut api, held) = machine(&[MAC_HDMI, MAC_SPEAKERS, MAC_DAC], 0);
    chosen_and_settled(&mut api, MAC_DAC);
    *held.lock().unwrap() = vec![MAC_HDMI, MAC_SPEAKERS];
    let rows = ["a.flac", "b.flac"].map(|name| {
        let path = folder.path().join(name);
        std::fs::write(&path, b"not audio").unwrap();
        path.display().to_string()
    });
    api.replace_queue(rows.to_vec());
    api.spawn(0, MAC_DAC.0, false);
    api.now.seconds = 3.0;
    api.set_paused(paused);
    if next { api.skip_awaited(); }
    failed_there(&mut api);
    assert!(!api.now.playing && api.routing.awaiting().is_some(), "the play is not waiting for a listing");
    api
}

#[test]
fn a_waiting_play_and_its_next_go_to_each_output_chosen() {
    if !own("a_waiting_play_and_its_next_go_to_each_output_chosen") {
        return;
    }
    for (next, at, second) in [(true, 1, 0.0), (false, 0, 3.0)] {
        let folder = tempfile::tempdir().unwrap();
        let mut api = waiting_after_a_next(&folder, next, false);
        assert_eq!((api.now.index, api.now.seconds), (at, second), "next={next}: it waits at the track asked for");
        for output in [MAC_SPEAKERS, MAC_HDMI] {
            api.use_output_as_chosen(output.0);
            assert_eq!(api.plays.current().expect("it goes on").from, at, "next={next} on {}", output.0);
            assert_eq!((api.now.index, api.now.path.as_str(), api.now.seconds), (at, api.queue[at].as_str(), second), "next={next} on {}", output.0);
            assert_eq!(in_use(&mut api), output.0);
        }
        api.stop();
    }
}

#[test]
fn a_paused_play_whose_output_is_gone_goes_on_paused_at_its_next() {
    if !own("a_paused_play_whose_output_is_gone_goes_on_paused_at_its_next") {
        return;
    }
    for (next, at) in [(true, 1), (false, 0)] {
        let folder = tempfile::tempdir().unwrap();
        let mut api = waiting_after_a_next(&folder, next, true);
        assert!(polled_until(&mut api, |api| api.now.playing, Duration::from_secs(5)), "next={next}: it stayed stopped");
        assert_eq!(in_use(&mut api), MAC_HDMI.0, "next={next}");
        assert_eq!((api.plays.current().unwrap().from, api.now.index), (at, at), "next={next}");
        assert!(api.now.paused && api.player.as_ref().unwrap().is_paused(), "next={next}: nobody asked it to sound");
        api.stop();
    }
}

/// The output failed a moment before another was chosen, or a receiver, and
/// the window had not read it: the play goes on there, as it would have had
/// it been read after.
#[test]
fn a_play_whose_output_failed_unread_goes_on_where_it_is_sent() {
    if !own("a_play_whose_output_failed_unread_goes_on_where_it_is_sent") {
        return;
    }
    // With its output still listed, gone from the list, and to a receiver.
    for (listed, receiver) in [(true, false), (false, false), (true, true)] {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.flac");
        std::fs::write(&path, b"not audio").unwrap();
        let (mut api, held) = machine(&[MAC_HDMI, MAC_SPEAKERS, MAC_DAC], 0);
        chosen_and_settled(&mut api, MAC_DAC);
        api.replace_queue(vec![path.display().to_string()]);
        api.spawn(0, MAC_DAC.0, false);
        api.now.seconds = 3.0;
        failed_unread(&api);
        if !listed {
            *held.lock().unwrap() = vec![MAC_HDMI, MAC_SPEAKERS];
            assert!(api.outputs_listing.fresh(Duration::from_secs(5)).is_some());
        }
        if receiver {
            let address = std::net::SocketAddr::from(([127, 0, 0, 1], 9));
            api.cast_connect_device(chilpa_cast::Device { id: "silent".into(), name: "Silent".into(), model: "Silent".into(), kind: chilpa_cast::Kind::Dlna, address, description: String::new() });
            assert!(api.casting.loading() && api.now.playing, "the receiver was asked for nothing");
        } else {
            api.move_output(MAC_SPEAKERS.0, false);
            assert!(api.plays.current().is_some() && api.now.playing, "listed={listed}: the play stopped");
            assert_eq!(in_use(&mut api), MAC_SPEAKERS.0);
            assert!(api.routing.awaiting().is_none(), "nothing else starts it");
        }
        assert_eq!(api.now.seconds, 3.0, "listed={listed} receiver={receiver}");
        assert!(!api.now.error.contains("open"), "{}", api.now.error);
        api.stop();
    }
}

/// The device left as its play failed, which the window had not read: the
/// play waits paused where it was, as one that failed before it left.
#[test]
fn a_play_that_failed_unread_as_its_device_left_is_kept_paused() {
    if !own("a_play_that_failed_unread_as_its_device_left_is_kept_paused") {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.flac");
    std::fs::write(&path, b"not audio").unwrap();
    let (mut api, _held) = machine(&[MAC_HDMI, MAC_SPEAKERS, MAC_DAC], 0);
    chosen_and_settled(&mut api, MAC_DAC);
    api.replace_queue(vec![path.display().to_string()]);
    api.spawn(0, MAC_DAC.0, false);
    api.now.seconds = 3.0;
    failed_unread(&api);
    api.hold_for_switch(true);
    assert!(api.now.playing && api.now.paused, "the play was lost");
    assert_eq!(api.now.seconds, 3.0);
    api.stop();
}

/// A track heard at one output, moved to one that does not open, and gone
/// on elsewhere from there is one listen with all of its time.
#[test]
fn a_track_moved_to_an_output_that_fails_goes_on_elsewhere_as_one_listen() {
    use chilpa_core::{attempts::How, player::PlayerEvent};
    if !own("a_track_moved_to_an_output_that_fails_goes_on_elsewhere_as_one_listen") {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("moved.flac");
    std::fs::write(&path, b"not audio").unwrap();
    let (mut api, held) = machine(&[MAC_SPEAKERS, MAC_DAC], 0);
    chosen_and_settled(&mut api, MAC_SPEAKERS);
    api.replace_queue(vec![path.display().to_string()]);
    api.launched(7_101, 0, crate::Relaunch::Track);
    let face = api.face_of(7_101, &path, None, None);
    api.listen_started(7_101, 1, &path, None, &face, 44_100, Some(16), false, Some(44_100 * 60), true);
    api.plays.get_mut(7_101).unwrap().started = true;
    api.apply_player_event(7_101, PlayerEvent::Progress { frames: 88_200, played: 88_200 }, &mut false);
    (api.now.path, api.now.playing, api.now.seconds) = (path.display().to_string(), true, 2.0);
    *held.lock().unwrap() = vec![MAC_SPEAKERS];
    assert!(api.outputs_listing.fresh(Duration::from_secs(5)).is_some());
    // To the DAC, which is gone: it goes back to the speakers.
    api.spawn_from(0, MAC_DAC.0, false, Some(Duration::from_secs(2)), crate::Relaunch::Output);
    api.apply_player_event(7_101, PlayerEvent::Closed { attempt: 1, index: 0, heard: 88_200, how: How::Stopped, processed: false }, &mut false);
    api.apply_player_event(7_101, PlayerEvent::Stopped { frames: 88_200 }, &mut false);
    failed_there(&mut api);
    assert_eq!(in_use(&mut api), MAC_SPEAKERS.0);
    let last = api.plays.current().expect("it goes on").id;
    assert_eq!(api.now.seconds, 2.0);
    // Heard there for another two seconds, to its end.
    let face = api.face_of(last, &path, None, None);
    api.listen_started(last, 1, &path, None, &face, 44_100, Some(16), false, Some(44_100 * 60), true);
    api.apply_player_event(last, PlayerEvent::Closed { attempt: 1, index: 0, heard: 88_200, how: How::Completed, processed: false }, &mut false);
    let written = api.listening_summary(&Default::default()).unwrap();
    assert_eq!((written.events, written.skips, written.listened_ms), (1, 0, 4_000), "{written:?}");
    api.stop();
}

/// Going on elsewhere starts the count of what cannot be played again: a
/// track that would not open at the output that failed is tried at this one.
#[test]
fn going_on_elsewhere_leaves_no_track_out_for_what_failed_before() {
    if !own("going_on_elsewhere_leaves_no_track_out_for_what_failed_before") {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let mut api = waiting_after_a_next(&folder, false, false);
    let second = api.queue[1].clone();
    api.player_skipped(1, std::path::Path::new(&second), "it would not open".into());
    assert!(api.marked_at(1));
    assert!(polled_until(&mut api, |api| api.now.playing, Duration::from_secs(5)));
    assert!(!api.marked_at(1), "it is asked for again");
    api.stop();
}

#[test]
fn a_waiting_play_starts_nothing_once_the_queue_is_replaced() {
    // 5b M-3, 5a M-1.
    if !own("a_waiting_play_starts_nothing_once_the_queue_is_replaced") {
        return;
    }
    let track = tempfile::Builder::new().suffix(".flac").tempfile().unwrap();
    let other = tempfile::Builder::new().suffix(".flac").tempfile().unwrap();
    let mut api = waiting_on_a_stale_listing(&track);
    api.replace_queue(vec![other.path().display().to_string()]);
    relist(&mut api);
    assert!(!api.now.playing, "the listing started the new queue");
    assert_eq!(api.routing.launched(), Some(MAC_DAC.0), "something was launched");
}

#[test]
fn turning_the_lock_on_drops_a_waiting_play_and_its_error_stays() {
    if !own("turning_the_lock_on_drops_a_waiting_play_and_its_error_stays") {
        return;
    }
    let track = tempfile::Builder::new().suffix(".flac").tempfile().unwrap();
    let mut api = waiting_on_a_stale_listing(&track);
    let error = api.now.error.clone();
    lock(&mut api, true);
    relist(&mut api);
    assert!(!api.now.playing, "the listing started the play after the lock was turned on");
    assert_eq!(api.now.error, error, "the error went away");
}

#[test]
fn a_waiting_play_of_an_older_intent_starts_nothing() {
    if !own("a_waiting_play_of_an_older_intent_starts_nothing") {
        return;
    }
    let track = tempfile::Builder::new().suffix(".flac").tempfile().unwrap();
    let mut api = waiting_on_a_stale_listing(&track);
    let stale = api.routing.awaiting().cloned().unwrap();
    api.routing.new_intent();
    // A path that forgot to drop the mark.
    api.routing.await_listing(stale);
    relist(&mut api);
    assert!(!api.now.playing, "a mark of an older intent started the play");
}

#[test]
fn the_facade_and_the_router_choose_the_same_stand_in() {
    // 5b M-4, 4b M-4: the wanted output listed, and gone.
    if !own("the_facade_and_the_router_choose_the_same_stand_in") {
        return;
    }
    let track = tempfile::Builder::new().suffix(".flac").tempfile().unwrap();
    for (wanted, stand_in) in [(MAC_SPEAKERS, MAC_SPEAKERS), (MAC_DAC, MAC_HDMI)] {
        let (mut api, held) = machine(&[MAC_HDMI, MAC_SPEAKERS, MAC_DAC], 0);
        chosen_and_settled(&mut api, wanted);
        *held.lock().unwrap() = vec![MAC_HDMI, MAC_SPEAKERS];
        assert!(api.outputs_listing.fresh(Duration::from_secs(5)).is_some());
        api.replace_queue(vec![track.path().display().to_string()]);
        api.spawn(0, MAC_DAC.0, false);
        api.player_failed("The output could not be opened.".into(), 0, false);
        assert_eq!(in_use(&mut api), stand_in.0, "wanted={}: the facade's stand-in", wanted.0);
        relist(&mut api);
        relist(&mut api);
        assert_eq!(in_use(&mut api), stand_in.0, "wanted={}: the router moved the play", wanted.0);
        assert_eq!(api.chosen_output().0, stand_in.0, "wanted={}: the router chose another stand-in", wanted.0);
        api.stop();
    }
}

#[test]
fn a_queue_that_ran_out_does_not_go_on_by_itself_on_another_output_it_was_moved_to() {
    if !own("a_queue_that_ran_out_does_not_go_on_by_itself_on_another_output_it_was_moved_to") {
        return;
    }
    let (mut api, held) = machine(&[DEFAULT, SPEAKERS, DAC], 0);
    chosen_and_settled(&mut api, SPEAKERS);
    api.queue = vec!["/music/fixture.flac".into()];
    api.rows.ran_out = true;
    chosen_and_settled(&mut api, DAC);
    assert!(api.rows.ran_out, "the listener chose that one");
    plug(&mut api, &held, &[DEFAULT, SPEAKERS]);
    assert!(api.now.error.contains("disconnected"), "{}", api.now.error);
    assert!(!api.rows.ran_out, "what still comes to it would sound where nobody asked");
}
