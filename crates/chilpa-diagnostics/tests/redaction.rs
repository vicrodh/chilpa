//! What may never come out, said the way Chilpa and the way a plugin say it,
//! read from every way out of the log. One process: the log is its own.
mod battery;
use battery::{Case, CASES, FROM_A_PLUGIN};
use chilpa_diagnostics::{bundle, foreign, gate, logs, plugins, redaction, report};
use std::sync::Mutex;

static ALONE: Mutex<()> = Mutex::new(());
const PLUGIN: &str = "org.fixture.source";

/// Everything a person can see, copy, export or upload.
fn outputs() -> Vec<(&'static str, String)> {
    let document = logs::document("all", "");
    vec![("copy all", logs::text_of(&document)), ("window", document), ("export", logs::export()), ("report", report("{}")), ("bundle", bundle("{}"))]
}

fn leaks<'a>(cases: impl Iterator<Item = &'a Case>, say: impl Fn(&[&str])) -> Vec<String> {
    let mut leaked = Vec::new();
    for case in cases {
        logs::clear();
        say(case.lines);
        for (output, text) in outputs() {
            for private in case.private {
                if text.contains(private) { leaked.push(format!("{} | {output}: {private:?} in {text:?}", case.name)); }
            }
        }
    }
    leaked
}

#[test]
fn nothing_private_comes_out_of_the_lines_chilpa_writes() {
    let _alone = ALONE.lock().unwrap_or_else(|error| error.into_inner());
    let leaked = leaks(CASES.iter(), |lines| lines.iter().for_each(|line| logs::append(line)));
    assert!(leaked.is_empty(), "{} leaks:\n{}", leaked.len(), leaked.join("\n"));
}

#[test]
fn nothing_private_comes_out_of_what_a_plugin_writes() {
    let _alone = ALONE.lock().unwrap_or_else(|error| error.into_inner());
    plugins::starting(PLUGIN, "0.1.9");
    let mut leaked = leaks(CASES.iter().chain(FROM_A_PLUGIN), |lines| {
        let mut heard = plugins::listen(PLUGIN, "");
        lines.iter().for_each(|line| heard(Some(line)));
    });
    // The same as the reason of an error, where the lines are one text.
    leaked.extend(leaks(CASES.iter().chain(FROM_A_PLUGIN), |lines| plugins::failed(PLUGIN, &plugins::Failure { operation: "library.list", code: "-32000", kind: lines[0], reason: &lines.join("\n"), ..Default::default() })));
    // And as notes, each a message of its own.
    leaked.extend(leaks(CASES.iter().chain(FROM_A_PLUGIN), |lines| lines.iter().for_each(|line| plugins::say(PLUGIN, line))));
    assert!(leaked.is_empty(), "{} leaks:\n{}", leaked.len(), leaked.join("\n"));
}

#[test]
fn a_line_of_another_plugin_does_not_use_up_what_the_first_left_pending() {
    let _alone = ALONE.lock().unwrap_or_else(|error| error.into_inner());
    for case in CASES.iter().filter(|case| case.lines.len() > 1) {
        logs::clear();
        let (mut one, mut two) = (plugins::listen("org.fixture.one", ""), plugins::listen("org.fixture.two", ""));
        for line in case.lines { one(Some(line)); two(Some("ready")); logs::append("ready"); }
        for (output, text) in outputs() {
            assert!(case.private.iter().all(|private| !text.contains(private)), "{} | {output}: {text}", case.name);
        }
    }
}

#[test]
fn cleaning_twice_changes_nothing() {
    for line in CASES.iter().chain(FROM_A_PLUGIN).flat_map(|case| case.lines) {
        let (own, theirs) = (redaction::clean(line), foreign(line));
        assert_eq!(redaction::clean(&own), own, "{line}");
        assert_eq!(foreign(&theirs), theirs, "{line}");
        assert_eq!(gate(&own), own, "{line}");
        assert_eq!(gate(&theirs), theirs, "{line}");
    }
}

/// The report of a failure like the ones that arrive with no reason.
#[test]
fn a_failure_says_which_plugin_what_was_asked_and_why() {
    let _alone = ALONE.lock().unwrap_or_else(|error| error.into_inner());
    logs::clear();
    plugins::starting(PLUGIN, "0.1.9");
    plugins::failed(PLUGIN, &plugins::Failure { operation: "library.list", code: "-32000", kind: "service_outage",
        reason: "HTTP 503 from https://api.fixture.invalid/x?user_id=88123456 while loading the library", elapsed: std::time::Duration::from_millis(8500) });
    for (output, text) in outputs() {
        for needed in [PLUGIN, "operation=library.list", "code=-32000", "elapsed_ms=8500", "kind=service_outage", "HTTP 503", "while loading the library"] {
            assert!(text.contains(needed), "{output} lacks {needed}: {text}");
        }
        assert!(!text.contains("88123456") && !text.contains("fixture.invalid"));
    }
    assert!(report("{}").contains("Plugin org.fixture.source 0.1.9\n  Failures\n"));
}

/// Masked, not erased: what a report is read for stays.
#[test]
fn a_masked_line_can_still_be_read() {
    for (said, kept) in [("user 4821 logged in", "user xxx logged in"), ("account mismatch expected=88123456 actual=99123456", "account mismatch expected=xxx actual=xxx"),
        ("enter code 48213 to sign in", "enter code xxx to sign in"), ("refused by 192.168.7.99:8096", "refused by xx.xx.xx.99:8096"),
        ("track 385640363 failed with 503 after 3 attempts", "track xxx failed with 503 after 3 attempts")] {
        assert_eq!(foreign(said), kept);
    }
}

/// No list has every ending a host can have.
#[test]
fn a_server_is_not_located_whatever_its_name_ends_in() {
    for (said, kept) in [("removing source 3 (music.kestrel.ai); stopped", "removing source 3 (music.xx.ai); stopped"),
        ("removing source 3 (kestrel.gg); stopped", "removing source 3 (xx.gg); stopped"),
        ("resolve dns name 'music.kestrel.house:443': failed", "resolve dns name 'music.xx.house:443': failed"),
        ("removing source 3 (kestrel.duckdns.org); stopped", "removing source 3 (xx.org); stopped"),
        ("removing source 3 (music.kestrel.duckdns.org); stopped", "removing source 3 (music.xx.org); stopped"),
        ("removing source 3 (kestrel.fixture.rs); stopped", "removing source 3 (xx.rs); stopped"),
        ("removing source 3 (xn--kstrel-bva.xn--p1ai); stopped", "removing source 3 (xx.xn--p1ai); stopped")] {
        assert_eq!(redaction::clean(said), kept);
    }
    // A dotted name of Chilpa, of a library or of the desktop is no server.
    for line in ["scrobble.kept service=Last.fm listens=3", "listening.record_failed error=closed", "cannot load here: MissingLibraries([libssl.so.3])",
        "org.freedesktop.DBus.Error.ServiceUnknown", "org.mpris.MediaPlayer2 lost", "custom_theme.json was not read", "kernel 7.3.9-gentoo-bfc", "http: status code is 503",
        "FLAC 24/96"] {
        assert_eq!(redaction::clean(line), line);
    }
}

/// A line that only speaks of a key, or a key whose end never came, does not
/// silence the rest of the session.
#[test]
fn a_key_that_never_ends_does_not_silence_the_log() {
    let _alone = ALONE.lock().unwrap_or_else(|error| error.into_inner());
    for (first, lost) in [("could not begin: the private key is missing", 3), ("-----BEGIN PRIVATE KEY-----", 200)] {
        logs::clear();
        logs::append(first);
        let mut heard = plugins::listen(PLUGIN, "");
        heard(Some(first));
        for _ in 0..lost { logs::append("fixture-key-body"); heard(Some("fixture-key-body")); }
        logs::append("audio: ready"); heard(Some("library ready"));
        let text = report("{}");
        assert!(text.contains("audio: ready") && text.contains("library ready"), "{first}: {text}");
    }
    logs::clear();
}

fn facts(rows: serde_json::Value) -> String {
    serde_json::json!({"sections": [{"title": "Playback", "rows": rows}]}).to_string()
}

/// What is playing and on what is data with a field of its own.
#[test]
fn a_title_and_a_device_are_shown_as_they_are() {
    let _alone = ALONE.lock().unwrap_or_else(|error| error.into_inner());
    logs::clear();
    let shown = ["AC/DC", "Secret Garden", "Face A / Face B", "FLAC 24/96", "The Password Is Courage", "User 1: Login", "Kestrel.ai Sessions"];
    let rows: Vec<_> = shown.iter().map(|name| serde_json::json!({"label": "Track title", "format": "name", "runtime": name})).collect();
    let document = facts(rows.into());
    for text in [report(&document), bundle(&document)] {
        for name in shown { assert!(text.contains(&format!("Track title: {name}\n")), "{name}: {text}"); }
        assert_eq!(gate(&text), text);
        assert!(chilpa_diagnostics::still_clean(&text));
    }
    // A file with no tags has its path for a title.
    for (name, private) in [("/home/kestrel/Lantern Pond/x.flac", "Lantern"), (r"C:\Users\Kestrel Lantern\x.flac", "Lantern"), ("Kestrel/Lantern Pond/x.flac", "Lantern"),
        ("https://fixture.invalid/x?key=kestrel", "kestrel"), ("Receiver 192.168.7.41", "192.168.7.41"), ("Player 3c:22:fb:9a:10:7e", "3c:22"), ("kestrel@fixture.invalid", "kestrel"), ("one\nALSA: lantern", "\nALSA")] {
        let document = facts(serde_json::json!([{"label": "Track title", "format": "name", "runtime": name, "saved": name}]));
        for text in [report(&document), bundle(&document)] { assert!(!text.contains(private), "{text}"); }
    }
}

/// A plugin keeps what is playing too: only what its name says is private is
/// a secret.
#[test]
fn what_a_plugin_stores_does_not_mask_what_is_playing() {
    let _alone = ALONE.lock().unwrap_or_else(|error| error.into_inner());
    chilpa_diagnostics::secrets::remember_of("org.fixture.keeps", "state", br#"{"last_title":"Heron Meadow","output":{"device_id":"Kestrel Audio K7"},"plugin_id":"org.fixture.keeps","session":"willow-pond-three"}"#);
    let line = redaction::clean("Heron Meadow on Kestrel Audio K7 by org.fixture.keeps with willow-pond-three");
    assert_eq!(line, "Heron Meadow on Kestrel Audio K7 by org.fixture.keeps with [private]");
}

/// The log's lock is taken by whoever writes a line, the window among them.
#[test]
fn a_new_secret_does_not_hold_up_the_log() {
    let _alone = ALONE.lock().unwrap_or_else(|error| error.into_inner());
    for plugin in 0..32 {
        let stored: Vec<String> = (0..128).map(|index| format!("lantern-{plugin}-{index}-{}", "pond".repeat(25))).collect();
        chilpa_diagnostics::secrets::remember_of(&format!("org.fixture.full{plugin}"), "state", &serde_json::to_vec(&serde_json::json!({"tokens": stored})).unwrap());
    }
    let started = std::time::Instant::now();
    logs::append("audio: ready");
    let took = started.elapsed();
    logs::clear();
    assert!(took < std::time::Duration::from_millis(250), "{took:?}");
}

/// What was reviewed is what leaves, whatever the lines were made of.
#[test]
fn the_last_look_settles_at_once() {
    let parts = ["music.kestrel.ai", "key", "=", ":", "/a/b", "24/96", "x7Kp2qLm9", "192.168.7.41", "[path]", "[hidden]", "(", ")", "\"", "user", "ready", "3c:22:fb:9a:10:7e", "[", "]", ",", "\\", "@", ".", " ", " ", " ", "\n", "xxx", "é"];
    let mut seed = 7u64;
    for _ in 0..20_000 {
        let text: String = (0..12).map(|_| { seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407); parts[(seed >> 33) as usize % parts.len()] }).collect();
        let once = gate(&text);
        assert_eq!(gate(&once), once, "{text:?}");
        let own = gate(&redaction::clean(&text));
        assert_eq!(gate(&own), own, "{text:?}");
    }
}
