//! The relay over the real plugin host: what its sandbox and its plugins say
//! decides where a stream is read from.

use super::*;
use serde_json::json;
use std::time::Instant;

/// A sandbox that keeps its plugins off the loopback, and starts none here.
struct OffLoopback(bool);

impl chilpa_bwrap::NativeLauncher for OffLoopback {
    fn availability(&self) -> Result<(), chilpa_bwrap::Unavailable> {
        Ok(())
    }

    fn launch(
        &self,
        _: &chilpa_bwrap::NativePaths,
        _: &str,
        _: usize,
        _: bool,
        _: chilpa_bwrap::Notice,
    ) -> Result<chilpa_bwrap::LaunchedNative, chilpa_plugin::bridge::BridgeError> {
        panic!("nothing is started")
    }

    fn reaches_loopback(&self) -> bool {
        !self.0
    }
}

fn source(off_loopback: bool, capabilities: Value) -> Arc<Natives> {
    let natives = Arc::new(Natives::default());
    crate::natives::tests::with_launcher(&natives, Arc::new(OffLoopback(off_loopback)));
    let manifest: chilpa_plugin::Manifest = serde_json::from_value(
        json!({"id": "test.source", "name": "Fixture", "version": "1.0.0",
        "api_version": 1, "kind": "source", "runtime": "process"}),
    )
    .unwrap();
    crate::natives::tests::remember_source(&natives, manifest, capabilities);
    natives
}

#[test]
fn a_plugin_without_stream_read_off_the_loopback_fails_at_once_and_says_why() {
    let natives = source(true, json!({}));
    let started = Instant::now();
    let refused = playable(&natives, "test.source", "http://127.0.0.1:41234/ticket").unwrap_err();
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(refused, chilpa_i18n::t("this plugin serves the track from inside its sandbox, where Chilpa cannot read it on this system: update the plugin, or choose a quality in its settings that it does not serve that way"));
    assert!(
        !natives.relay.is_listening(),
        "nothing listens for it"
    );
    let direct = "https://cdn.example.org/a.flac";
    assert_eq!(
        playable(&natives, "test.source", direct).unwrap(),
        direct,
        "a quality served from the network still plays"
    );
}

#[test]
fn a_plugin_with_stream_read_off_the_loopback_is_relayed() {
    let natives = source(true, json!({"stream_read": 1}));
    let relayed = playable(&natives, "test.source", "http://127.0.0.1:41234/ticket").unwrap();
    assert!(
        relayed.starts_with("http://127.0.0.1:") && !relayed.contains("41234/ticket"),
        "{relayed}"
    );
    natives.stop("test.source");
    assert!(
        !natives.relay.is_listening(),
        "the listener closed with the plugin"
    );
}

#[test]
fn where_the_engine_reaches_the_loopback_a_stream_of_the_channel_is_still_relayed() {
    let natives = source(false, json!({"stream_read": 1}));
    let relayed = playable(&natives, "test.source", "stream:t1").unwrap();
    assert!(relayed.starts_with("http://127.0.0.1:") && !relayed.contains("t1"), "{relayed}");
    natives.stop("test.source");
    assert!(!natives.relay.is_listening());
    let without = source(false, json!({}));
    assert_eq!(
        playable(&without, "test.source", "stream:t1").unwrap_err(),
        chilpa_i18n::t("the source gave no address to play")
    );
    assert!(!without.relay.is_listening(), "nothing listens for it");
}

#[test]
fn where_the_engine_reaches_the_loopback_an_address_is_handed_over_as_it_came() {
    let loopback = "http://127.0.0.1:41234/ticket";
    for capabilities in [json!({}), json!({"stream_read": 1})] {
        let natives = source(false, capabilities);
        assert_eq!(
            playable(&natives, "test.source", loopback).unwrap(),
            loopback
        );
        assert!(!natives.relay.is_listening());
    }
}
