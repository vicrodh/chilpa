//! A source whose service is down, from the plugin's answer to what the
//! window says: a fake plugin on the native channel, the facade's own opener
//! and, where the queue has to walk, a real player on a sink of the test's.
//!
//! Each test runs in a profile of its own: the opener is the whole process's.

use super::race_tests::{player, until};
use super::*;
use crate::{Chilpa, Relaunch};
use chilpa_core::player::PlayerEvent;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};

const PLUGIN: &str = "app.example.source";
const DOWN: &str = "Fixture music is not responding right now.";
/// An id that names a stack and no device, so a failure would be judged as
/// the output's.
const DAC: &str = "coreaudio:uid:fixture-outage-dac";
const FRAMES: u32 = 4_410;

enum Answer {
    Outage,
    NoRights,
    Plays,
    /// Plain PCM, decoded by the plugin from that codec.
    PlaysDecoded(&'static str),
}

fn own(name: &str) -> bool {
    crate::test_support::in_own_profile(&format!("source_opener::outage_tests::{name}"))
}

fn track(n: usize) -> String {
    entry_of(PLUGIN, &format!("track:{n}"))
}

fn remote(path: &str) -> RemoteEntry {
    RemoteEntry::parse(path).unwrap()
}

/// Serves a short WAV, whole or in part.
fn served() -> String {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("track.wav");
    crate::test_support::wave(&file, FRAMES);
    let bytes = std::fs::read(&file).unwrap();
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = format!("http://{}/track.wav", server.server_addr());
    std::thread::spawn(move || {
        for request in server.incoming_requests() {
            let asked = request.headers().iter().find(|header| header.field.equiv("Range")).map(|header| header.value.as_str().to_string()).unwrap_or_default();
            let (start, end) = asked.trim_start_matches("bytes=").split_once('-').unwrap_or_default();
            let last = bytes.len() - 1;
            let (start, end) = (start.parse::<usize>().unwrap_or(0), end.parse::<usize>().unwrap_or(last).min(last));
            let range = tiny_http::Header::from_bytes("Content-Range", format!("bytes {start}-{end}/{}", bytes.len())).unwrap();
            let _ = request.respond(tiny_http::Response::from_data(bytes[start..=end].to_vec()).with_status_code(206).with_header(range));
        }
    });
    address
}

/// A Chilpa with one source plugin running, which answers each resolve with
/// what `script` says of that track and of how many times it was asked
/// before. Its player writes to a sink that counts the frames.
fn with_source(script: impl Fn(&str, usize) -> Answer + Send + 'static) -> (Chilpa, Arc<AtomicU64>, Arc<chilpa_plugin::native::NativeClient>) {
    let output = chilpa_core::Output { id: DAC.into(), label: "dac".into(), detail: String::new(), bit_perfect: true };
    let mut api = Chilpa::with_listed(Vec::new(), vec![output]);
    until(|| api.outputs_listed());
    api.install_openers();
    until(|| api.catalog.loaded());
    api.catalog.remember_name(PLUGIN, "Fixture music");
    crate::natives::tests::without_sandbox(&api.natives);
    let manifest = serde_json::from_value(json!({
        "id": PLUGIN, "name": "Fixture package", "version": "1.0.0", "api_version": 1, "kind": "source", "runtime": "process"
    })).unwrap();
    let (client, (plugin_reads, mut plugin_writes)) = crate::natives::tests::channel();
    crate::natives::tests::started(&api.natives, manifest, std::path::Path::new("/nowhere/app.example.source"), &client);
    let address = served();
    std::thread::spawn(move || {
        let mut asked = std::collections::HashMap::<String, usize>::new();
        for line in BufReader::new(plugin_reads).lines().map_while(Result::ok) {
            let message: Value = serde_json::from_str(&line).unwrap();
            if message["id"].is_null() { continue; }
            let mut reply = json!({"jsonrpc": "2.0", "id": message["id"]});
            if message["method"] == "track.resolve" {
                let reference = message["params"]["ref"].as_str().unwrap().to_string();
                let before = asked.entry(reference.clone()).or_default();
                match script(&reference, *before) {
                    Answer::Outage => reply["error"] = json!({"code": -32000, "message": "<b>HTTP 502</b> from upstream", "data": {"kind": "service_outage", "status": 502}}),
                    Answer::NoRights => reply["error"] = json!({"code": -32000, "message": "no rights", "data": {"terminal": true}}),
                    Answer::Plays => reply["result"] = json!({"url": address, "format": {"codec": "wav"}}),
                    Answer::PlaysDecoded(codec) => reply["result"] = json!({"url": address, "format": {"codec": "wav", "source_codec": codec}}),
                }
                *before += 1;
            } else {
                reply["error"] = json!({"code": -32601, "message": "not in this test"});
            }
            if writeln!(plugin_writes, "{reply}").is_err() { break; }
        }
    });
    let written = Arc::new(AtomicU64::new(0));
    api.player = Some(player(Arc::default(), written.clone(), None));
    (api, written, client)
}

/// Plays the queue from its first row until the player is done with it.
fn play_through(api: &mut Chilpa, device: &str) {
    api.spawn(0, device, false);
    assert!(api.plays.current().is_some(), "the play went out");
    until(|| { api.read_player_events(); api.plays.is_empty() });
}

/// The play in front of the window says it passed over that row.
fn passed_over(api: &mut Chilpa, play: u64, index: usize) {
    let path = api.queue[index].clone();
    api.apply_player_event(play, PlayerEvent::Skipped { attempt: 1, index, path: path.into(), message: "refused".into() }, &mut false);
}

fn marked(api: &Chilpa) -> Vec<usize> {
    (0..api.queue.len()).filter(|&index| api.marked_at(index)).collect()
}

#[test]
fn a_queue_whose_source_is_down_ends_as_run_out_and_blames_no_output() {
    if !own("a_queue_whose_source_is_down_ends_as_run_out_and_blames_no_output") { return; }
    let (mut api, written, _client) = with_source(|_, _| Answer::Outage);
    api.replace_queue((0..3).map(track).collect());
    play_through(&mut api, DAC);
    assert_eq!(api.now.error, DOWN);
    assert_eq!(marked(&api), [0, 1, 2], "each track is marked as it fails");
    assert!(api.queue_ran_out() && !api.queue_ended(), "the queue is over, and nothing of it was heard");
    assert_eq!(api.routing.launched(), Some(DAC), "the play did not go on on another output");
    assert!(api.routing.awaiting().is_none() && api.routing.failed_on().is_none(), "the output was not judged");
    assert_eq!(written.load(Ordering::Acquire), 0);
    api.retire_player(crate::plays::Leaving::Drained);
}

#[test]
fn a_track_lost_to_a_short_outage_leaves_the_rest_of_its_source_playing() {
    if !own("a_track_lost_to_a_short_outage_leaves_the_rest_of_its_source_playing") { return; }
    let (mut api, written, _client) = with_source(|reference, _| if reference == "track:3" { Answer::Outage } else { Answer::Plays });
    api.replace_queue((0..12).map(track).collect());
    play_through(&mut api, "file:capture");
    assert_eq!(marked(&api), [3], "only the track that failed is out");
    assert_eq!(written.load(Ordering::Acquire), 11 * u64::from(FRAMES), "the other eleven sounded whole");
    assert!(api.queue_ended());
    assert_eq!(api.now.error, DOWN);
    api.retire_player(crate::plays::Leaving::Drained);
}

#[test]
fn a_queue_that_ends_on_tracks_of_a_source_that_is_down_has_ended() {
    if !own("a_queue_that_ends_on_tracks_of_a_source_that_is_down_has_ended") { return; }
    let (mut api, written, _client) = with_source(|_, _| Answer::Outage);
    let folder = tempfile::tempdir().unwrap();
    let local = folder.path().join("local.wav");
    crate::test_support::wave(&local, FRAMES);
    api.replace_queue(vec![local.display().to_string(), track(1), track(2)]);
    play_through(&mut api, "file:capture");
    assert_eq!(written.load(Ordering::Acquire), u64::from(FRAMES), "the local track sounded");
    assert_eq!(marked(&api), [1, 2]);
    assert!(api.queue_ended(), "nothing left can play, and what played was heard");
    assert_eq!(api.now.error, DOWN);
    api.retire_player(crate::plays::Leaving::Drained);
}

#[test]
fn an_outage_met_reading_ahead_does_not_explain_a_later_failure() {
    if !own("an_outage_met_reading_ahead_does_not_explain_a_later_failure") { return; }
    let (mut api, written, _client) = with_source(|_, before| match before {
        0 => Answer::Outage,
        1 => Answer::Plays,
        _ => Answer::NoRights,
    });
    // The open a read-ahead makes; the player opens the track again on its turn.
    assert!(api.installed_openers().locate(&remote(&track(0))).is_err());
    api.replace_queue(vec![track(0)]);
    play_through(&mut api, "file:capture");
    assert_eq!(written.load(Ordering::Acquire), u64::from(FRAMES), "the second open played");
    assert!(marked(&api).is_empty() && api.now.error.is_empty(), "{}", api.now.error);
    play_through(&mut api, "file:capture");
    assert_eq!(api.now.error, "Skipped 1 unavailable track", "refused for its rights, not for an outage");
    api.retire_player(crate::plays::Leaving::Drained);
}

#[test]
fn an_address_resolved_ahead_clears_the_outage_before_it() {
    if !own("an_address_resolved_ahead_clears_the_outage_before_it") { return; }
    let (mut api, _written, _client) = with_source(|_, _| Answer::Outage);
    let openers = api.installed_openers();
    api.replace_queue(vec![track(0)]);
    api.launched(9, 0, Relaunch::Track);
    assert!(openers.locate(&remote(&track(0))).is_err());
    let file = tempfile::tempfile().unwrap();
    openers.ahead.lock().unwrap().insert(track(0), (std::time::Instant::now(), Located {
        normalization: None, playback: None, extension: None, mime: None, server: String::new(),
        media: chilpa_core::remote::Media::File { file, lease: Arc::new(()) },
    }));
    assert!(openers.locate(&remote(&track(0))).is_ok(), "the address read ahead is used");
    // It opened, and then broke partway.
    passed_over(&mut api, 9, 0);
    assert_eq!(api.now.error, "Skipped 1 unavailable track");
    api.retire_player(crate::plays::Leaving::Drained);
}

#[test]
fn an_outage_met_casting_does_not_reach_the_next_local_play() {
    if !own("an_outage_met_casting_does_not_reach_the_next_local_play") { return; }
    let (mut api, _written, _client) = with_source(|_, before| if before == 0 { Answer::Outage } else { Answer::NoRights });
    // As the cast worker opens a track (`casting/asset.rs`), which tells the
    // window nothing of why it failed.
    let entry = remote(&track(0));
    assert!(crate::servers::convert::as_originals(|| chilpa_core::remote::external(&entry)).is_err());
    api.replace_queue(vec![track(0)]);
    play_through(&mut api, "file:capture");
    assert_eq!(marked(&api), [0]);
    assert_eq!(api.now.error, "Skipped 1 unavailable track", "refused for its rights, not for an outage");
    api.retire_player(crate::plays::Leaving::Drained);
}

#[test]
fn an_outage_and_then_a_missing_file_are_said_as_a_count() {
    if !own("an_outage_and_then_a_missing_file_are_said_as_a_count") { return; }
    let (mut api, _written, _client) = with_source(|_, _| Answer::Outage);
    let folder = tempfile::tempdir().unwrap();
    let local = folder.path().join("local.wav");
    crate::test_support::wave(&local, FRAMES);
    api.replace_queue(vec![track(0), local.display().to_string(), folder.path().join("gone.wav").display().to_string()]);
    api.launched(9, 0, Relaunch::Track);
    assert!(api.installed_openers().locate(&remote(&track(0))).is_err());
    passed_over(&mut api, 9, 0);
    assert_eq!(api.now.error, DOWN);
    // The local track starts, and what follows it is looked at.
    api.now.index = 1;
    api.look_past_unavailable();
    assert_eq!(marked(&api), [0, 2]);
    assert_eq!(api.now.error, "Skipped 2 unavailable tracks");
    api.retire_player(crate::plays::Leaving::Drained);
}

#[test]
fn a_failed_resolve_is_said_in_the_listeners_language() {
    if !own("a_failed_resolve_is_said_in_the_listeners_language") { return; }
    let (mut api, _written, client) = with_source(|_, _| Answer::Outage);
    chilpa_i18n::set_language("es");
    let openers = api.installed_openers();
    let said = openers.locate(&remote(&track(0))).err().unwrap();
    assert_eq!(said, chilpa_i18n::t_args("{} is not responding right now.", &["Fixture music"]));
    assert_ne!(said, DOWN, "it is translated");
    client.stop();
    let said = openers.locate(&remote(&track(0))).err().unwrap();
    assert_eq!(said, chilpa_i18n::t("the plugin is not running"));
    assert_ne!(said, "the plugin is not running", "it is translated");
    api.retire_player(crate::plays::Leaving::Drained);
}

#[test]
fn a_track_is_named_by_what_its_stream_was_decoded_from_not_by_an_earlier_quality() {
    if !own("a_track_is_named_by_what_its_stream_was_decoded_from_not_by_an_earlier_quality") { return; }
    // The quality setting changed between the plays: each stream says its codec.
    let (mut api, _written, _client) = with_source(|_, before| Answer::PlaysDecoded(if before == 0 { "aac" } else { "flac" }));
    let path = track(1);
    api.catalog.list_track(PLUGIN, &json!({"ref": "track:1", "title": "Song", "quality": {"codec": "flac"}}));
    api.catalog.measured(&path, Some("aac"), None, 44_100);
    let shown = |api: &Chilpa| api.catalog.track_by_path(&path).unwrap().0.format.unwrap().quality().format;
    assert_eq!(shown(&api), "AAC");
    for named in ["AAC", "FLAC"] {
        api.replace_queue(vec![path.clone()]);
        play_through(&mut api, "file:capture");
        assert_eq!(shown(&api), named, "its row");
        assert_eq!(api.remote_codec_of(&path, Some("pcm")).as_deref(), Some(named.to_ascii_lowercase().as_str()), "the player bar");
        api.retire_player(crate::plays::Leaving::Drained);
        api.player = Some(player(Arc::default(), Arc::default(), None));
    }
}
