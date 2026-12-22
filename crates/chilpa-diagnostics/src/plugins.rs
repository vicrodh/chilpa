//! What each plugin and its helper say, kept apart from Chilpa's log and
//! within bounds of its own: a noisy plugin loses its own lines.
use crate::{foreign, logs::{self, Entry}};
use std::{collections::{BTreeMap, VecDeque}, sync::{LazyLock, RwLock}, time::Instant};

/// Plugins remembered in one run.
const MOST: usize = 32;
const LINES: usize = 300;
const BYTES: usize = 64 * 1024;
/// Failures have a place of their own, which output cannot take.
const FAILURES: usize = 50;
/// Lines a plugin may say at once, and how many more each second.
const BURST: f64 = 100.0;
const PER_SECOND: f64 = 10.0;
/// What each plugin may write to the log file in one run.
const DISK: usize = 32 * 1024;
/// And all of them together.
const DISK_OF_ALL: usize = 256 * 1024;
/// The longest reason of a failure that is read.
const REASON: usize = 1024;

static IDS: LazyLock<RwLock<Vec<String>>> = LazyLock::new(RwLock::default);

/// Whether `text` is the id of a plugin that ran.
pub(crate) fn is_plugin(text: &str) -> bool {
    IDS.read().unwrap_or_else(|error| error.into_inner()).iter().any(|id| id == text)
}

/// The form of an id: it names a folder and is printed.
pub(crate) fn valid(id: &str) -> bool {
    (1..=128).contains(&id.len()) && !id.starts_with('.') && !id.contains("..")
        && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

#[derive(Default)]
struct Plugin {
    version: String,
    said: VecDeque<Entry>,
    bytes: usize,
    failures: VecDeque<Entry>,
    /// What tells one failure from another, and how often each happened.
    seen: VecDeque<(String, usize)>,
    allowance: Option<(f64, Instant)>,
    dropped: usize,
    written: usize,
}

#[derive(Default)]
pub(crate) struct Plugins { known: BTreeMap<String, Plugin>, written: usize }

/// One plugin as the report shows it.
pub(crate) struct Told { pub id: String, pub version: String, pub failures: Vec<Entry>, pub said: Vec<Entry> }

impl Plugins {
    pub(crate) fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.known.values().flat_map(|plugin| plugin.failures.iter().chain(&plugin.said))
    }
    pub(crate) fn clear(&mut self) {
        for plugin in self.known.values_mut() { plugin.said.clear(); plugin.failures.clear(); plugin.seen.clear(); plugin.bytes = 0; plugin.dropped = 0; }
    }
    pub(crate) fn told(&self) -> Vec<Told> {
        self.known.iter().map(|(id, plugin)| Told { id: id.clone(), version: plugin.version.clone(),
            failures: plugin.failures.iter().map(Entry::shared).collect(), said: plugin.said.iter().map(Entry::shared).collect() }).collect()
    }
    fn of(&mut self, id: &str) -> Option<&mut Plugin> {
        if !self.known.contains_key(id) {
            if !valid(id) || self.known.len() >= MOST { return None; }
            IDS.write().unwrap_or_else(|error| error.into_inner()).push(id.into());
        }
        Some(self.known.entry(id.into()).or_default())
    }
    /// What still fits on the disk.
    fn written(&mut self, id: &str, said: Vec<Entry>) -> Vec<Entry> {
        let Some(plugin) = self.known.get_mut(id) else { return Vec::new() };
        said.into_iter().filter(|entry| { let size = entry.message.len() + 64;
            if plugin.written + size > DISK || self.written + size > DISK_OF_ALL { return false; }
            plugin.written += size; self.written += size; true }).collect()
    }
    fn say(&mut self, id: &str, part: &str, line: Option<String>, now: Instant) -> Vec<Entry> {
        let Some(plugin) = self.of(id) else { return Vec::new() };
        let (left, since) = plugin.allowance.unwrap_or((BURST, now));
        let left = (left + now.saturating_duration_since(since).as_secs_f64() * PER_SECOND).min(BURST);
        let Some(message) = line.filter(|_| left >= 1.0) else {
            plugin.allowance = Some((left, now));
            plugin.dropped += 1;
            return Vec::new();
        };
        plugin.allowance = Some((left - 1.0, now));
        let target = if part.is_empty() { format!("plugin[{id}]") } else { format!("plugin[{id}:{part}]") };
        let entry = |message: String| Entry { ts: logs::now(), level: logs::level_of(&message), target: target.clone(), message, plugin: Some(id.into()) };
        let mut said = Vec::new();
        if plugin.dropped > 0 { said.push(entry(format!("{} lines omitted", std::mem::take(&mut plugin.dropped).min(99_999)))); }
        said.push(entry(message));
        for entry in &said {
            plugin.bytes += entry.message.len();
            plugin.said.push_back(entry.clone());
        }
        while plugin.said.len() > LINES || plugin.bytes > BYTES {
            let Some(old) = plugin.said.pop_front() else { break };
            plugin.bytes -= old.message.len();
        }
        self.written(id, said)
    }
}

/// A plugin is about to start: from here on the report has a section for it,
/// started or not.
pub fn starting(id: &str, version: &str) {
    // A version is numbers and perhaps how finished it is, or it is not shown.
    let (numbers, rest) = version.split_once('-').unwrap_or((version, ""));
    let short = |part: &str| (1..=3).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit());
    let plain = numbers.split('.').count() <= 3 && numbers.split('.').all(short)
        && rest.split('.').filter(|part| !part.is_empty()).all(|part| short(part) || ["alpha", "beta", "rc", "dev", "pre"].contains(&part.trim_end_matches(|character: char| character.is_ascii_digit())));
    let version = if plain && version.len() <= 24 { version.to_string() } else { foreign::HIDDEN.into() };
    logs::with_plugins(|plugins| {
        if let Some(plugin) = plugins.of(id) { plugin.version = version; }
        ((), Vec::new())
    });
}

/// Takes the lines of one stream of a plugin: its standard error or its
/// helper's. `None` stands for a line that could not be read.
pub fn listen(id: &str, part: &'static str) -> impl FnMut(Option<&str>) + Send + 'static {
    let id = id.to_string();
    move |line| {
        let line = line.and_then(foreign::line);
        logs::with_plugins(|plugins| ((), plugins.say(&id, part, line, Instant::now())));
    }
}

/// One note a plugin sends.
pub fn say(id: &str, line: &str) {
    let line = foreign::line(line);
    logs::with_plugins(|plugins| ((), plugins.say(id, "", line, Instant::now())));
}

/// Why something asked of a plugin failed.
#[derive(Default)]
pub struct Failure<'a> {
    pub operation: &'a str,
    /// What kind of failure it was: a word of Chilpa's or the plugin's number.
    pub code: &'a str,
    /// The plugin's own words.
    pub reason: &'a str,
    /// Chilpa's words, when it is the one that says why.
    pub own_reason: &'a str,
    /// What the plugin added to classify it.
    pub kind: &'a str,
    pub elapsed: std::time::Duration,
}

pub fn failed(id: &str, failure: &Failure<'_>) {
    let reason = if failure.reason.len() > REASON { foreign::HIDDEN.into() } else if !failure.own_reason.is_empty() { crate::redaction::clean(failure.own_reason) } else if failure.reason.is_empty() { String::new() } else { foreign::text(failure.reason) };
    // A code of the protocol, an exit code, or a word of Chilpa's.
    let number = failure.code.strip_prefix('-').unwrap_or(failure.code);
    let code = if number.bytes().all(|byte| byte.is_ascii_digit()) && number.len() > if number == failure.code { 3 } else { 5 } { foreign::HIDDEN } else if number != failure.code { failure.code } else { foreign::identifier(failure.code) };
    let same = format!("operation={} code={code}", foreign::identifier(failure.operation));
    let mut why = String::new();
    if !failure.kind.is_empty() { why.push_str(&format!(" {}", foreign::field("kind", failure.kind).unwrap_or_else(|| format!("kind={}", foreign::HIDDEN)))); }
    if !reason.is_empty() { why.push_str(&format!(" reason={reason}")); }
    logs::with_plugins(|plugins| {
        let Some(plugin) = plugins.of(id) else { return ((), Vec::new()) };
        // One that repeats is counted in place, so it cannot push out the
        // others; the file gets it again each time the count doubles.
        let key = format!("{same}{why}");
        let mut times = 1;
        if let Some(at) = plugin.seen.iter().position(|(seen, _)| *seen == key) {
            times += plugin.seen.remove(at).map_or(0, |(_, times)| times);
            plugin.failures.remove(at);
        }
        let counted = if times > 1 { format!(" times={}", times.min(99_999)) } else { String::new() };
        let message = format!("error: {same} elapsed_ms={}{counted}{why}", failure.elapsed.as_millis());
        let entry = Entry { ts: logs::now(), level: "error", target: format!("plugin[{id}]"), message, plugin: Some(id.into()) };
        plugin.failures.push_back(entry.clone());
        plugin.seen.push_back((key, times));
        while plugin.failures.len() > FAILURES { plugin.failures.pop_front(); plugin.seen.pop_front(); }
        ((), if times.is_power_of_two() { plugins.written(id, vec![entry]) } else { Vec::new() })
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_noisy_plugin_loses_its_own_lines_and_no_failure() {
        let (mut plugins, start) = (Plugins::default(), Instant::now());
        for _ in 0..10_000 { plugins.say("org.fixture.noisy", "", Some("ready".into()), start); }
        plugins.say("org.fixture.quiet", "", Some("ready".into()), start);
        assert_eq!(plugins.known["org.fixture.noisy"].said.len(), BURST as usize);
        assert_eq!(plugins.known["org.fixture.quiet"].said.len(), 1);
        plugins.say("org.fixture.noisy", "", Some("ready again".into()), start + Duration::from_secs(1));
        let said: Vec<_> = plugins.known["org.fixture.noisy"].said.iter().map(|entry| entry.message.as_str()).collect();
        assert_eq!(said[said.len() - 2..], ["9900 lines omitted", "ready again"]);
        for step in 2..5_000 { plugins.say("org.fixture.noisy", "", Some("ready ".repeat(100)), start + Duration::from_secs(step)); }
        let noisy = &plugins.known["org.fixture.noisy"];
        assert!(noisy.said.len() <= LINES && noisy.bytes <= BYTES);
        assert_eq!(noisy.bytes, noisy.said.iter().map(|entry| entry.message.len()).sum::<usize>());
    }
    #[test]
    fn only_so_much_of_them_reaches_the_disk() {
        let (mut plugins, start) = (Plugins::default(), Instant::now());
        let written: usize = (0..5_000).flat_map(|step| plugins.say("org.fixture.disk", "", Some("ready ".repeat(100)), start + Duration::from_secs(step)))
            .map(|entry| entry.message.len()).sum();
        assert!(written > 0 && written <= DISK);
    }
    #[test]
    fn an_id_that_is_not_one_has_no_section() {
        let mut plugins = Plugins::default();
        for id in ["", "../key", ".hidden", "a/b", "ana perez", "a..b"] { assert!(plugins.of(id).is_none(), "{id}"); }
        for index in 0..MOST { assert!(plugins.of(&format!("org.fixture.many{index}")).is_some()); }
        assert!(plugins.of("org.fixture.one-more").is_none());
    }
    /// What is kept, before the second cleaning it gets on its way out.
    #[test]
    fn nothing_private_is_kept_in_memory() {
        let mut plugins = Plugins::default();
        for case in crate::battery::CASES {
            for line in case.lines {
                let line = foreign::line(line);
                plugins.say("org.fixture.memory", "", line, Instant::now());
            }
            for entry in plugins.entries() {
                assert!(case.private.iter().all(|private| !entry.message.contains(private)), "{}: {}", case.name, entry.message);
            }
            plugins.clear();
        }
    }
}
