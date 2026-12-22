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
