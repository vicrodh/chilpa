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
        reason: "HTTP 503 from https://api.fixture.invalid/x?user_id=88123456 while loading the library", elapsed: std::time::Duration::from_millis(8500), ..Default::default() });
    for (output, text) in outputs() {
        for needed in [PLUGIN, "operation=library.list", "code=-32000", "elapsed_ms=8500", "kind=service_outage", "HTTP 503"] {
            assert!(text.contains(needed), "{output} lacks {needed}: {text}");
        }
        assert!(!text.contains("88123456") && !text.contains("fixture.invalid"));
    }
    assert!(report("{}").contains("Plugin org.fixture.source 0.1.9\n  Failures\n"));
}

/// The facts of a line stay, and nothing else of it.
#[test]
fn what_a_plugin_says_is_told_in_facts() {
    for (said, told) in [("login failed for kestrel99", "login failed [+text]"), ("refused by 192.168.7.99:8096: Connection refused", "connection refused [+text]"),
        ("track 385640363 failed with 503 after 3 attempts", "status 503; 3 attempts [+text]"), ("a title nobody foresaw", "[hidden]")] {
        assert_eq!(foreign(said), told);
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
        ("removing source 3 (io.kestrel.dev); stopped", "removing source 3 (xx.dev); stopped"), ("removing source 3 (net.kestrel.dev:8096); stopped", "removing source 3 (xx.dev:8096); stopped"),
        ("web-sign-in: step=reached host=Some(\"io.kestrel.net\")", "web-sign-in: step=reached host=Some(\"xx.net\")"), ("removing source 3 (org.kde.kestrel.net); stopped", "removing source 3 (xx.net); stopped"),
        ("removing source 3 (81.44.23.7.kestrel.net); stopped", "removing source 3 [address] stopped"), ("removing source 3 (qt.kestrel.se); stopped", "removing source 3 (xx.se); stopped"), ("removing source 3 (org.kde.kestrel.club); stopped", "removing source 3 (xx.club); stopped"),
        ("opened alsa_output.usb-Topping_D10s_7C2A91F0B3-00.analog-stereo", "opened alsa_output.usb-Topping_D10s_xxx-00.analog-stereo"),
        ("removing source 3 (media.network); stopped", "removing source 3 (xx.network); stopped"),
        ("asked for user id 88123456 not found", "asked for user id [identity] not found"),
        ("removing source 3 (kestrel.fixture.rs); stopped", "removing source 3 (xx.rs); stopped"),
        ("removing source 3 (xn--kstrel-bva.xn--p1ai); stopped", "removing source 3 (xx.xn--p1ai); stopped")] {
        assert_eq!(redaction::clean(said), kept);
    }
    // A dotted name of Chilpa, of a library or of the desktop is no server.
    for line in ["scrobble.kept service=Last.fm listens=3", "listening.record_failed error=closed", "cannot load here: MissingLibraries([libssl.so.3])",
        "org.freedesktop.DBus.Error.ServiceUnknown", "org.mpris.MediaPlayer2 lost", "custom_theme.json was not read", "kernel 7.3.9-gentoo-bfc", "qt.qpa.wayland: no output", "module QtQuick.Dialogs is not installed", "source-catalog: plugin=org.kestrel.source job=library ok=true", "cast.stall receiver=kitchen", "opened hw:CARD=K7,DEV=0",
        "web-sign-in: step=closed reason=limit elapsed_ms=812", "scrobble.kept service=Last.fm listens=3 why=token", "ratings: a change was not taken (token expired); tried again in 30s",
        "thread 'main' panicked at crates/chilpa-api/src/lib.rs:12:5:", "qrc:/qt/qml/app/chilpa/kit/Components/Row.qml:33: TypeError: Cannot read property 'width' of null", "http: status code is 503",
        "FLAC 24/96", "[playback +  8120.345ms #000212 chilpa-render] render.started format=S32 rate=96000", "[playback + 812.345ms #000213 worker] reserve.parked card=1 turn=3",
        "thread 'chilpa-hotplug' panicked at crates/chilpa-output-routing/src/watch/linux.rs:70:9:", "the return code is 3", "the helper crashed 0xC0000005", "qml: main window constructed"] {
        // Spaces that only align are one.
        assert_eq!(redaction::clean(line), line.split_whitespace().collect::<Vec<_>>().join(" "));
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
        logs::append("audio: ready"); heard(Some("the request timed out"));
        let text = report("{}");
        assert!(text.contains("audio: ready") && text.contains("the request timed out"), "{first}: {text}");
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
    plugins::starting("org.fixture.keeps", "0.1.9");
    chilpa_diagnostics::secrets::remember_of("org.fixture.keeps", "state", br#"{"last_title":"Heron Meadow","output":{"id":"Kestrel Audio K7"},"plugin_id":"org.fixture.keeps","session":"willow-pond-three"}"#);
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

/// What an interface prints is read for facts, and a value on the next line
/// has no sign of whose it is.
#[test]
fn a_value_after_a_line_of_an_interface_does_not_come_out() {
    let _alone = ALONE.lock().unwrap_or_else(|error| error.into_inner());
    logs::clear();
    for line in ["qml: password:", "kestrelpond", "qml: sign_in=kestrelpond", "sign_in_code=482913", "sign-in: kestrelpond"] { logs::append(line); }
    for (output, text) in outputs() { assert!(!text.contains("kestrelpond") && !text.contains("482913"), "{output}: {text}"); }
    logs::append("qml: startup: still reading after 5000 ms; the window opens without");
    assert!(report("{}").contains("still reading after 5000 ms"));
    logs::clear();
}

/// A receiver of the network calls itself what it wants.
#[test]
fn a_device_is_named_and_not_located() {
    let _alone = ALONE.lock().unwrap_or_else(|error| error.into_inner());
    logs::clear();
    for (name, shown) in [("Living room", "Living room"), ("Fosi Audio ZH3", "Fosi Audio ZH3"), ("music.kestrel.net", "music.xx.net"), ("pipewire:alsa_output.usb-FiiO_K7-00.analog-stereo", "pipewire:alsa_output.usb-FiiO_K7-00.analog-stereo")] {
        let document = facts(serde_json::json!([{"label": "Cast destination", "format": "device", "runtime": name}]));
        assert!(bundle(&document).contains(&format!("Cast destination: {shown}\n")), "{name}: {}", bundle(&document));
    }
    for name in ["C:/Users/kestrel", "file:/home/kestrel", "token=kestrelpond", "[/home/kestrel]", "-/home/kestrel", "../kestrel/x", "Kestrel/x.wma"] {
        for format in ["name", "device"] {
            let text = bundle(&facts(serde_json::json!([{"label": "Cast destination", "format": format, "runtime": name}])));
            assert!(!text.to_lowercase().contains("kestrel"), "{name}: {text}");
        }
    }
}

/// An error of a plugin becomes a text like any other, and is said again by
/// parts of Chilpa that do not know whose it is.
#[test]
fn a_sentence_of_a_plugin_is_known_wherever_it_is_repeated() {
    use chilpa_plugin::{native::NativeError, PluginError, Reply};
    let _alone = ALONE.lock().unwrap_or_else(|error| error.into_inner());
    logs::clear();
    let said = ["Subscription of Ana Kestrel ended; 88123456 is not entitled", "the \"kestrelpond\" login failed\nfor music99 again", "contrase\u{f1}a incorrecta: music99"];
    let _ = chilpa_diagnostics::failures::asked(PLUGIN, "track.resolve", || Err::<(), _>(NativeError::Rpc { code: -32000, message: said[0].into(), data: None }));
    let now = std::time::Instant::now();
    chilpa_diagnostics::failures::answered(PLUGIN, "source.browse", &Ok(Reply::Error(said[1].into())), now);
    chilpa_diagnostics::failures::answered(PLUGIN, "source.browse", &Err(PluginError::Crashed(said[2].into())), now);
    let mut document = Vec::new();
    for said in said {
        logs::append(&format!("[playback + 1.5ms #000003 worker] facade.unavailable_passed play=3 index=0 why={said:?}"));
        for line in format!("[playback + 1.5ms #000003 worker] queue.preload_retried path=\"x\" error={said}").lines() { logs::append(line); }
        document.push(serde_json::json!({"label": "Playback error", "runtime": format!("Fixture Source: {said}")}));
    }
    let document = facts(document.into());
    let mut texts = outputs();
    texts.extend([("row report", report(&document)), ("row bundle", bundle(&document))]);
    for (output, text) in texts {
        for private in ["Kestrel", "kestrelpond", "88123456", "music99", "incorrecta"] { assert!(!text.contains(private), "{output}: {private} in {text}"); }
    }
    let text = report(&document);
    for kept in ["facade.unavailable_passed play=3 index=0 why=", "not entitled", "login failed", "Playback error: Fixture Source: "] { assert!(text.contains(kept), "{kept}: {text}"); }
    // What Chilpa says of the same failure is whole.
    let own = report(&facts(serde_json::json!([{"label": "Playback error", "runtime": "the device does not accept S32 at 192000 Hz on hw:1,0"}])));
    assert!(own.contains("the device does not accept S32 at 192000 Hz on hw:1,0"), "{own}");
    chilpa_diagnostics::failures::told(PLUGIN, "desktop.start", "desktop_start", "the helper exited before it was ready, code=3");
    assert!(report("{}").contains("the helper exited before it was ready, code=3"));
    logs::clear();
}

/// The name of a concert is no address of mail.
#[test]
fn a_title_with_an_at_sign_is_whole() {
    let document = facts(serde_json::json!([{"label": "Track album", "format": "name", "runtime": "Live @ Wembley"}]));
    assert!(bundle(&document).contains("Track album: Live @ Wembley\n"));
}

fn refused(message: &str) {
    let _ = chilpa_diagnostics::failures::asked(PLUGIN, "track.resolve", || Err::<(), _>(chilpa_plugin::native::NativeError::Rpc { code: -32000, message: message.into(), data: None }));
}

fn error_row(error: &str) -> String {
    report(&facts(serde_json::json!([{"label": "Playback error", "runtime": chilpa_diagnostics::kept_error(error)}])))
}

/// The error of what is playing stays while a plugin goes on failing.
#[test]
fn a_sentence_is_not_forgotten_while_it_is_shown() {
    let _alone = ALONE.lock().unwrap_or_else(|error| error.into_inner());
    logs::clear();
    let shown = "Subscription of Ana Kestrel ended; kestrel99 is not entitled";
    refused(shown);
    for trace in 0..5 { refused(&(0..61).map(|line| format!("trace {trace} line {line}")).collect::<Vec<_>>().join("\n")); }
    let text = error_row(shown);
    assert!(!text.contains("estrel") && text.contains("not entitled"), "{text}");
    for other in 0..600 { refused(&format!("another failure {other}")); }
    let text = error_row(shown);
    assert!(!text.contains("estrel") && text.contains("Playback error: not entitled"), "{text}");
    // Nor when one that is remembered is a part of it.
    refused("not entitled");
    let text = error_row(shown);
    assert!(!text.contains("estrel"), "{text}");
    refused("invalid token, Ana Kestrel");
    logs::append("sources: it failed: invalid token, Ana Kestrel");
    assert!(report("{}").contains("sources: it failed: invalid token [+text]"), "{}", report("{}"));
    logs::clear();
}

#[test]
fn a_sentence_is_known_however_it_is_printed() {
    let _alone = ALONE.lock().unwrap_or_else(|error| error.into_inner());
    logs::clear();
    let long = format!("rejected {}", "Ana Kestrel ".repeat(400));
    for said in ["\u{1b}[31mAna Kestrel\u{1b}[0m has no plan here", "Ana\u{200b} Kestrel has\u{7} no plan", "Ana Kestrel", "Ana Kestrel lives", "plan of Ana", long.as_str()] {
        refused(said);
        logs::append(&format!("[playback + 1.5ms #000003 worker] facade.unavailable_passed play=3 index=0 why={said:?}"));
        logs::append(&format!("sources: it failed: {said}"));
    }
    // One that is part of another, and two that meet.
    logs::append("sources: Ana Kestrel livesx");
    logs::append("sources: the plan of Ana Kestrel ended");
    for (output, text) in outputs() { assert!(!text.contains("Kestrel") && !text.contains(" Ana"), "{output}: {text}"); }
    logs::clear();
}

/// Why a reply was not understood quotes what was in it.
#[test]
fn a_reply_that_is_not_understood_is_described_and_not_quoted() {
    for (line, shown) in [
        ("it answered something that is not understood: invalid type: string \"kestrel99\", expected a sequence at line 1 column 21", "it answered something that is not understood: invalid type: string, expected a sequence at line 1 column 21"),
        ("failed: invalid value: integer `88123456`, expected u8 at line 1 column 9", "failed: invalid value: integer, expected u8 at line 1 column 9"),
        ("failed: unknown variant `kestrel99`, expected `a` or `b`", "failed: unknown variant [hidden], expected `a` or `b`"),
    ] { assert_eq!(redaction::clean(line), shown); }
}

/// A path ends at its quote, and the fields after it are read.
#[test]
fn what_follows_a_path_is_told() {
    assert_eq!(redaction::clean("player.track_passed_over index=0/12 path=\"/home/kestrel/Lantern Pond/One.flac\" played=0ns why=the file ended early"),
        "player.track_passed_over index=0/12 [path] played=0ns why=the file ended early");
    for line in ["open path=\"/home/kestrel/a \\\"Kestrel Pond\\\" b.flac\" error=gone", "path=\"/home/x/a \\\"b\\\" Kestrel=1.flac\" played=1ns"] {
        assert!(!redaction::clean(line).to_lowercase().contains("kestrel"), "{}", redaction::clean(line));
    }
}
