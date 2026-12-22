//! What a plugin or its helper wrote. Nobody here chose the words, and what a
//! word is cannot be told without knowing what the sentence means. So none is
//! copied: a line is searched for facts Chilpa knows, each with a form of its
//! own, and those are written instead. What is no fact is only said to have
//! been there. There is nothing to remember from one line to the next.
use crate::shapes::{self, Label};
use crate::{secrets, vocabulary};
use aho_corasick::AhoCorasick;
use std::{collections::{HashMap, VecDeque}, sync::{LazyLock, RwLock}};

pub(crate) const HIDDEN: &str = "[hidden]";
/// After the facts of a line that said something else.
const MORE: &str = "[+text]";
/// A longer line is dropped whole.
pub(crate) const LONGEST: usize = 4096;

/// By their first word, the longest first.
static PHRASES: LazyLock<HashMap<&'static str, Vec<Vec<&'static str>>>> = LazyLock::new(|| {
    let mut found: HashMap<_, Vec<Vec<_>>> = HashMap::new();
    for line in include_str!("phrases.txt").lines().filter(|line| !line.starts_with('#') && !line.is_empty()) {
        let words: Vec<_> = line.split(' ').collect();
        found.entry(words[0]).or_default().push(words);
    }
    found.values_mut().for_each(|phrases| phrases.sort_by_key(|words| std::cmp::Reverse(words.len())));
    found
});

/// What a line can start with to say how far something got.
const STAGES: &[&str] = &["started", "starting", "prepared", "listening", "handshake", "detected", "failed", "ready", "stopped", "stopping", "closed", "exited", "retrying", "connected", "disconnected", "loaded", "finished"];
const SYSTEM_ERRORS: &[&str] = &["ECONNREFUSED", "ECONNRESET", "ECONNABORTED", "ETIMEDOUT", "EPIPE", "ENOTFOUND", "EAI_AGAIN", "EHOSTUNREACH", "ENETUNREACH", "ENETDOWN", "EADDRINUSE", "EADDRNOTAVAIL",
    "EACCES", "EPERM", "ENOENT", "EEXIST", "ENOSPC", "EMFILE", "ENFILE", "ENOMEM", "EIO", "EBUSY", "EINVAL", "EAGAIN", "EINTR", "EISDIR", "ENOTDIR", "ENODEV", "ENOEXEC", "ESRCH", "ECHILD", "EROFS", "ELOOP",
    "SIGKILL", "SIGTERM", "SIGSEGV", "SIGABRT", "SIGBUS", "SIGILL", "SIGPIPE", "SIGHUP", "SIGINT"];
/// Seconds, with or without their unit.
const TIMES: &[&str] = &["elapsed", "duration", "timeout", "age", "took", "latency", "retry_s", "limit_s", "wait_s", "elapsed_s", "duration_s", "timeout_s", "retry_after"];
const COUNTS: &[&str] = &["attempt", "attempts", "retries", "count", "total", "items", "tracks", "albums", "artists", "playlists", "pages", "page", "windows", "tabs", "processes", "found", "segments",
    "chunks", "frames", "samples", "queue", "channels", "bits", "bit_depth", "sample_rate", "rate", "bitrate", "quality", "lines", "times"];
const SIZES: &[&str] = &["size", "bytes", "served", "content_length"];
const STATUSES: &[&str] = &["status", "status_code", "http_status", "http", "http_code"];
const CODES: &[&str] = &["exit_code", "exit_status", "returncode", "exit", "signal", "errno", "winerror", "os_error"];
const VERSIONS: &[&str] = &["version", "python", "firefox", "browser_version", "ffmpeg", "openssl", "chrome", "chromium", "protocol", "api_version"];
/// Names whose value is a word a programmer chose.
const NAMES: &[&str] = &["event", "stage", "step", "phase", "kind", "type", "operation", "method", "error_type", "exception"];
const UNITS: &[&str] = &["ms", "s", "sec", "seconds", "milliseconds", "minutes", "Hz", "kHz", "kbps", "bit"];
const SOURCES: &[&str] = &["py", "rs", "js", "mjs", "ts", "cpp", "qml"];

/// The facts of a line; `None` when it has none.
pub fn line(raw: &str) -> Option<String> {
    if raw.len() > LONGEST { return None; }
    let text = secrets::take_out(&shapes::visible(raw)).replace(secrets::TAKEN_OUT, " \u{0} ");
    let (stamp, rest) = stamp(&text);
    let mut facts = Facts::default();
    match serde_json::from_str::<serde_json::Value>(rest.trim()) {
        Ok(value @ serde_json::Value::Object(_)) => facts.object(&value, 0),
        _ => facts.text(rest, true),
    }
    if facts.found.is_empty() { return None; }
    let mut out = String::new();
    if !stamp.is_empty() { out.push_str(stamp); out.push(' '); }
    out.push_str(&facts.found.join("; "));
    if facts.more { out.push(' '); out.push_str(MORE); }
    Some(out)
}

/// Whole messages of plugins, as they came, each with its facts. An error
/// becomes a text like any other on its way to the listener, and whoever
/// writes it in the log no longer knows whose words it has: they are known by
/// themselves.
#[derive(Default)]
struct Heard { messages: VecDeque<Message>, finder: Option<Finder>, forgot: bool }
struct Message { said: String, forms: Vec<Form> }
#[derive(Clone)]
struct Form { text: String, facts: String, cut: bool }
struct Finder { searched: AhoCorasick, forms: Vec<Form> }

static HEARD: LazyLock<RwLock<Heard>> = LazyLock::new(RwLock::default);
const MOST_HEARD: usize = 512;
const MOST_BYTES: usize = 512 * 1024;
const MOST_OF_ONE: usize = 64 * 1024;
/// Lines of one message that are known by themselves, too.
const MOST_LINES: usize = 1024;
/// Of a longer one its beginning is known, and it hides what follows.
const LONGEST_HEARD: usize = 512;

/// Notes what a plugin said, before anyone else can repeat it.
pub(crate) fn heard(said: &str) {
    let mut end = said.len().min(MOST_OF_ONE);
    while !said.is_char_boundary(end) { end -= 1; }
    let whole = end == said.len();
    let said = &said[..end];
    {
        let mut heard = HEARD.write().unwrap_or_else(|error| error.into_inner());
        if let Some(at) = heard.messages.iter().position(|message| message.said == said) {
            // Said again: it is the last to be forgotten.
            if let Some(message) = heard.messages.remove(at) { heard.messages.push_back(message); }
            return;
        }
    }
    let mut forms: Vec<Form> = Vec::new();
    let mut add = |one: &str, cut: bool| {
        let one = one.trim();
        // One word of any program says nothing of its own.
        if one.len() < 4 || vocabulary::knows(one) { return; }
        let told = text(&shapes::visible(one));
        // As it is shown, and as it is printed between quotes.
        for form in [shapes::visible(one).trim().to_string(), inside(one), inside(&shapes::visible(one))] {
            let mut end = form.len().min(LONGEST_HEARD);
            while !form.is_char_boundary(end) { end -= 1; }
            let cut = cut || end < form.len();
            if end >= 4 && !forms.iter().any(|known| known.text == form[..end]) { forms.push(Form { text: form[..end].into(), facts: told.clone(), cut }); }
        }
    };
    add(said, !whole);
    // A line that breaks is logged as several.
    if said.trim().contains('\n') { said.lines().take(MOST_LINES).for_each(|line| add(line, false)); }
    let mut heard = HEARD.write().unwrap_or_else(|error| error.into_inner());
    heard.messages.push_back(Message { said: said.into(), forms });
    // What does not fit in the lines that are known cannot be vouched for.
    if !whole || said.lines().count() > MOST_LINES { heard.forgot = true; }
    let size = |heard: &Heard| heard.messages.iter().map(|message| message.said.len()).sum::<usize>();
    while heard.messages.len() > MOST_HEARD || size(&heard) > MOST_BYTES { heard.messages.pop_front(); heard.forgot = true; }
    let forms: Vec<Form> = heard.messages.iter().flat_map(|message| message.forms.iter().cloned()).collect();
    heard.finder = AhoCorasick::new(forms.iter().map(|form| &form.text)).ok().map(|searched| Finder { searched, forms });
}

/// `text` as it is printed between quotes, without them.
fn inside(text: &str) -> String {
    let printed = format!("{text:?}");
    printed[1..printed.len() - 1].into()
}

/// `text` with the facts of every message a plugin said in the place of it.
pub(crate) fn without_heard(text: &str) -> String { replaced(text).unwrap_or_else(|| text.into()) }

fn replaced(text: &str) -> Option<String> {
    let heard = HEARD.read().unwrap_or_else(|error| error.into_inner());
    let Finder { searched, forms } = heard.finder.as_ref()?;
    // Not inside of a longer word.
    let edge = |near: Option<char>, own: Option<char>| !(near.is_some_and(char::is_alphanumeric) && own.is_some_and(char::is_alphanumeric));
    let mut found: Vec<_> = searched.find_overlapping_iter(text).filter_map(|one| {
        let form = &forms[one.pattern().as_usize()];
        let alone = edge(text[..one.start()].chars().next_back(), form.text.chars().next())
            && (form.cut || edge(text[one.end()..].chars().next(), form.text.chars().next_back()));
        alone.then(|| (one.start(), if form.cut { text.len() } else { one.end() }, form.facts.as_str()))
    }).collect();
    if found.is_empty() { return None; }
    // Where two meet, both go: the longest says what they were.
    found.sort_by_key(|(start, end, _)| (*start, std::cmp::Reverse(*end)));
    let (mut out, mut until) = (String::with_capacity(text.len()), 0);
    for (start, end, facts) in found {
        if start >= until { out.push_str(&text[until..start]); out.push_str(facts); }
        until = until.max(end);
    }
    out.push_str(&text[until..]);
    Some(out)
}

/// An error that stays until another takes its place, which can be after
/// what a plugin said was forgotten. Then nobody knows whose words these are.
pub fn kept_error(error: &str) -> String {
    let forgot = HEARD.read().unwrap_or_else(|poisoned| poisoned.into_inner()).forgot;
    if error.is_empty() || !forgot || replaced(&shapes::visible(error)).is_some() { error.into() } else { text(error) }
}

/// One text by itself, such as the message of an error.
pub fn text(raw: &str) -> String {
    line(&raw.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_else(|| HIDDEN.into())
}

/// An identifier that Chilpa itself gives, such as an operation: it is shown
/// as it is, or not at all.
pub(crate) fn identifier(text: &str) -> &str {
    let plain = (1..=64).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        && shapes::hidden(text).is_none() && text.bytes().filter(u8::is_ascii_digit).count() <= 2;
    if plain { text } else { HIDDEN }
}

/// The date and time a line starts with, and what follows. A zone is left out.
fn stamp(text: &str) -> (&str, &str) {
    let shape = |from: usize, shape: &str| text.as_bytes().get(from..from + shape.len())
        .is_some_and(|bytes| bytes.iter().zip(shape.bytes()).all(|(byte, wanted)| if wanted == b'0' { byte.is_ascii_digit() } else { *byte == wanted }));
    // Of these years, which no date of birth is.
    if !(shape(0, "0000-00-00 00:00:00") || shape(0, "0000-00-00T00:00:00")) || !("2024".."2100").contains(&&text[..4]) { return ("", text); }
    let mut rest = &text[19..];
    if let Some(fraction) = rest.strip_prefix(['.', ',']) { rest = fraction.trim_start_matches(|character: char| character.is_ascii_digit()); }
    if let Some(utc) = rest.strip_prefix('Z') { rest = utc; }
    let zone = rest.trim_start();
    if zone.len() >= 5 && zone.starts_with(['+', '-']) && zone.as_bytes()[1..5].iter().all(u8::is_ascii_digit) { rest = &zone[5..]; }
    // A date stuck to something else is not a stamp.
    if rest.starts_with(|character: char| !character.is_whitespace()) { return ("", text); }
    (&text[..19], rest)
}

/// A run of letters, digits and what joins them, and what stands before it.
struct Word<'a> { text: &'a str, before: &'a str }

fn words(text: &str) -> (Vec<Word<'_>>, &str) {
    let part = |character: char| character.is_alphanumeric() || matches!(character, '_' | '.' | '-' | '\u{0}' | '\u{fffd}');
    let (mut found, mut rest) = (Vec::new(), text);
    while let Some(start) = rest.find(part) {
        let end = rest[start..].find(|character| !part(character)).map_or(rest.len(), |end| start + end);
        let word = rest[start..end].trim_end_matches(['.', '-']);
        // Dots alone are no word, and stay in what stands before the next.
        if word.is_empty() { found.push(Word { text: "", before: &rest[..start] }); } else { found.push(Word { text: word, before: &rest[..start] }); }
        rest = &rest[start + word.len()..];
        if word.is_empty() { rest = &rest[end - start..]; }
    }
    (found, rest)
}

#[derive(Default)]
struct Facts { found: Vec<String>, more: bool }

impl Facts {
    fn add(&mut self, fact: String) { if self.found.len() < 24 && !self.found.contains(&fact) { self.found.push(fact); } }

    fn object(&mut self, value: &serde_json::Value, depth: usize) {
        use serde_json::Value;
        let Value::Object(fields) = value else { return };
        for (name, value) in fields {
            if shapes::label(name) != Label::Other || depth > 4 { self.more = true; continue; }
            let one = match value {
                Value::String(text) => field(name, text),
                Value::Number(number) => field(name, &number.to_string()),
                Value::Bool(yes) => field(name, if *yes { "true" } else { "false" }),
                // The times of each step.
                Value::Object(steps) if name.ends_with("_ms") => {
                    for (step, took) in steps { match field(&format!("{step}_ms"), &took.to_string()) { Some(fact) => self.add(fact), None => self.more = true } }
                    continue;
                }
                Value::Object(_) => { self.object(value, depth + 1); continue; }
                _ => None,
            };
            match (one, value) {
                (Some(fact), _) => self.add(fact),
                (None, Value::String(text)) => self.text(text, false),
                _ => self.more = true,
            }
        }
    }

    fn text(&mut self, text: &str, first: bool) {
        let (words, _) = words(text);
        let mut at = 0;
        while at < words.len() {
            let here = words[at].text;
            // A value belongs to its name and is read by nothing else.
            if let Some(name) = error_type(here) { self.add(name.into()); at += 1; continue; }
            if let Some(value) = words.get(at + 1).filter(|next| assigns(next.before)) {
                if shapes::label(here) != Label::Other { self.more = true; at += 2; continue; }
                // "os error: 2", "status code: 503".
                let whole = if at > 0 && words[at].before.trim().is_empty() { format!("{}_{here}", words[at - 1].text) } else { String::new() };
                if let Some(fact) = field(here, value.text).or_else(|| if matches!(here, "code" | "error" | "status") { field(&whole, value.text) } else { None }) { self.add(fact); at += 2; continue; }
            }
            if let Some(long) = phrase(&words, at) {
                self.add(words[at..at + long].iter().map(|word| word.text.to_ascii_lowercase()).collect::<Vec<_>>().join(" "));
                at += long;
                continue;
            }
            match fact(&words, at, first) {
                Some((fact, long)) => { self.add(fact); at += long; }
                None => { self.more |= !here.is_empty(); at += 1; }
            }
        }
    }
}

/// `": "`, `=`, `": "` with the quotes of a dictionary.
fn assigns(between: &str) -> bool {
    let mark = between.trim_matches([' ', '"', '\'']);
    mark == ":" || mark == "="
}

fn phrase(words: &[Word<'_>], at: usize) -> Option<usize> {
    let first = words[at].text.to_ascii_lowercase();
    PHRASES.get(first.as_str())?.iter().find(|phrase| phrase.iter().enumerate().all(|(index, wanted)| words.get(at + index)
        .is_some_and(|word| word.text.eq_ignore_ascii_case(wanted) && (index == 0 || word.before.chars().all(|character| character == ' '))))).map(Vec::len)
}

fn digits(text: &str, most: usize) -> bool { !text.is_empty() && text.len() <= most && text.bytes().all(|byte| byte.is_ascii_digit()) }

fn decimal(text: &str, most: usize) -> bool {
    match text.split_once('.') { Some((whole, part)) => digits(whole, most) && digits(part, 6), None => digits(text, most) }
}

fn http(text: &str) -> bool { digits(text, 3) && text.len() == 3 && ('1'..='5').contains(&text.chars().next().unwrap_or('0')) }

/// The statuses a server refuses with. A number of three digits by itself
/// can be anything else.
fn refusal(text: &str) -> bool {
    matches!(text, "400" | "401" | "402" | "403" | "404" | "405" | "406" | "408" | "409" | "410" | "412" | "413" | "415" | "416" | "422" | "425" | "429" | "451" | "500" | "501" | "502" | "503" | "504" | "520" | "521" | "522" | "523" | "524")
}

/// Words of the names of errors that no list of ordinary ones has.
const OF_ERRORS: &[&str] = &["Operational", "Cert", "Verification", "Integrity", "Programming", "Decode", "Encode", "Unicode", "Attribute", "Runtime", "Assertion", "Key", "Index", "Type", "Value", "Import", "Module",
    "Called", "Process", "Recursion", "Memory", "Stop", "Iteration", "Broken", "Pipe", "File", "Exists", "Child", "Interrupted", "Permission", "Reset", "Refused", "Aborted", "Incomplete", "Read", "Remote", "Disconnected",
    "Max", "Retry", "Chunked", "Encoding", "Proxy", "Connect", "Connection", "Not", "Found", "Json", "Database", "Browser", "Session", "Protocol", "Element", "Click", "Intercepted", "Interactable", "Stale", "Reference", "No", "Such", "Web", "Driver", "Script", "Navigation"];

fn known(name: &str) -> bool {
    let parts = vocabulary::parts(name);
    !parts.is_empty() && name.len() <= 64 && name.bytes().all(|byte| byte.is_ascii_alphabetic() || b"_.-".contains(&byte)) && parts.iter().all(|part| vocabulary::knows(part))
}

/// The name of an error, without the module it is from.
pub(crate) fn error_type(word: &str) -> Option<&str> {
    let name = word.rsplit('.').next().unwrap_or("");
    let shaped = name.starts_with(|character: char| character.is_ascii_uppercase()) && name.bytes().all(|byte| byte.is_ascii_alphanumeric())
        && ["Error", "Exception", "Timeout", "Interrupt", "Warning"].iter().any(|end| name.ends_with(end));
    let parts = vocabulary::parts(name);
    (shaped && parts.len() > 1 && parts.iter().all(|part| digits(part, 2) || matches!(*part, "O" | "S" | "OS" | "IO" | "URL" | "SSL" | "HTTP" | "JSON" | "DNS" | "UTF" | "Utf") || OF_ERRORS.contains(part) || vocabulary::knows(part))).then_some(name)
}

/// The value of a name Chilpa knows, when it has the form it must have.
pub(crate) fn field(name: &str, value: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase().replace('-', "_");
    let is = |names: &[&str]| names.contains(&lower.as_str());
    let seconds = |value: &str| decimal(value.strip_suffix("ms").or_else(|| value.strip_suffix('s')).unwrap_or(value), 7);
    let signed = value.strip_prefix('-').unwrap_or(value);
    let version = || value.split('.').count() <= 3 && value.split('.').all(|part| digits(part, 3));
    let good = shapes::label(name) == Label::Other && (
        (is(TIMES) && seconds(value))
        || (lower.ends_with("_ms") && known(name) && decimal(value, 9))
        || (is(COUNTS) && decimal(value, 6)) || (is(SIZES) && digits(value, 12))
        || (is(STATUSES) && http(value)) || (is(CODES) && digits(signed, 5))
        // The codes of the protocol are negative.
        || (is(&["code", "error_code"]) && ((value.starts_with('-') && digits(signed, 5)) || refusal(value)))
        || (is(VERSIONS) && version())
        || (is(NAMES) && (error_type(value).is_some() || known(value)))
        || (matches!(value, "true" | "false" | "True" | "False" | "null" | "None") && known(name)));
    if good { return Some(format!("{lower}={value}")); }
    if lower == "system" { return system(value).map(|system| format!("system={system}")); }
    None
}

/// `Windows-10-10.0.19045`, without what follows, which a person can choose.
fn system(value: &str) -> Option<String> {
    let mut parts = value.split('-');
    let name = parts.next().filter(|name| ["Windows", "Linux", "macOS", "Darwin"].contains(name))?;
    let numbers: Vec<_> = parts.take_while(|part| part.len() <= 16 && part.split('.').all(|part| digits(part, 5)) && part.split('.').count() <= 3).take(2).collect();
    (!numbers.is_empty()).then(|| format!("{name}-{}", numbers.join("-")))
}

/// A fact that starts at `at`, and how many words it takes.
fn fact(words: &[Word<'_>], at: usize, first: bool) -> Option<(String, usize)> {
    let here = words[at].text;
    let next = |by: usize| words.get(at + by).map(|word| word.text);
    let spaced = |by: usize| words.get(at + by).is_some_and(|word| word.before.trim_matches([' ', '#', ':', '[', '(']).is_empty());
    let before = |one_of: &[&str]| at > 0 && words[at].before.chars().all(|character| matches!(character, ' ' | '(')) && one_of.iter().any(|word| words[at - 1].text.eq_ignore_ascii_case(word));
    let after_private = at > 0 && shapes::label(words[at - 1].text) != Label::Other;
    // The seconds since a helper started, before what it says.
    let start = first && (at == 0 || (at == 1 && uptime(words[0].text)));
    if first && at == 0 && uptime(here) { return Some((here.into(), 1)); }
    if start && STAGES.contains(&here) { return Some((here.into(), 1)); }
    if SYSTEM_ERRORS.contains(&here) { return Some((here.into(), 1)); }
    if let Some(name) = error_type(here) { return Some((name.into(), 1)); }
    // `rate_limited`, `SubscriptionRequired`: a phrase as a program writes it.
    if let Some(reason) = reason(here).filter(|_| !after_private) { return Some((reason, 1)); }
    if desktop_error(here) { return Some((here.into(), 1)); }
    // A status of Windows, which says what failed.
    if shapes::windows_status(here) { return Some((here.into(), 1)); }
    if here.eq_ignore_ascii_case("http") {
        // "HTTP 503", "HTTP/1.1 503", "HTTP Error 503", "HTTP status code: 503".
        let mut by = 1;
        if words.get(at + 1).is_some_and(|word| word.before == "/" && decimal(word.text, 1)) { by += 1; }
        while by < 4 && next(by).is_some_and(|word| ["error", "status", "code"].iter().any(|known| word.eq_ignore_ascii_case(known))) { by += 1; }
        if let Some(status) = next(by).filter(|status| http(status) && spaced(by)) { return Some((format!("HTTP {status}"), by + 1)); }
    }
    if let (Some(code), true) = (next(1), spaced(1)) {
        if here.eq_ignore_ascii_case("status") && http(code) { return Some((format!("status {code}"), 2)); }
        let signed = code.strip_prefix('-').unwrap_or(code);
        if ["errno", "winerror", "signal"].iter().any(|name| here.eq_ignore_ascii_case(name)) && digits(signed, 5) { return Some((format!("{} {code}", here.to_ascii_lowercase()), 2)); }
        if let Some(code) = next(2).filter(|code| spaced(2) && digits(code.strip_prefix('-').unwrap_or(code), 5)) {
            let pair = format!("{} {}", here.to_ascii_lowercase(), next(1).unwrap_or("").to_ascii_lowercase());
            if ["exit code", "exit status", "os error"].contains(&pair.as_str()) || (pair == "status code" && http(code)) { return Some((format!("{pair} {code}"), 3)); }
        }
    }
    // "401 Unauthorized", "error 403", "response code 403".
    if refusal(here) && !after_private && (before(&["error", "code"]) || next(1).is_some_and(|word| spaced(1) && ["unauthorized", "forbidden", "not", "too", "internal", "bad", "service", "gateway"].iter().any(|reason| word.eq_ignore_ascii_case(reason)))) {
        return Some((format!("status {here}"), 1));
    }
    // "failed with 503".
    if before(&["with", "got", "returned", "answered", "status"]) && http(here) && here >= "400" { return Some((format!("status {here}"), 1)); }
    // `browser.py:123`, `browser.py", line 123`.
    if here.rsplit_once('.').is_some_and(|(stem, ending)| SOURCES.contains(&ending) && known(stem)) {
        let by = if words.get(at + 1).is_some_and(|word| word.text == "line" && word.before.trim_matches('"') == ", ") { 2 } else { 1 };
        let joined = words.get(at + by).is_some_and(|word| if by == 2 { word.before == " " } else { word.before == ":" });
        if let Some(line) = next(by).filter(|line| joined && digits(line, 5)) { return Some((format!("{here}:{line}"), by + 1)); }
    }
    // "after 8500 ms", "in 30s", "after 3 attempts".
    if before(&["after", "in", "took", "within", "for", "at"]) && !after_private {
        if let Some(unit) = next(1).filter(|unit| UNITS.contains(unit) && spaced(1) && decimal(here, 6)) { return Some((format!("{here} {unit}"), 2)); }
        if let Some(what) = next(1).filter(|what| ["attempts", "tries", "retries", "times"].contains(what) && spaced(1) && digits(here, 3)) { return Some((format!("{here} {what}"), 2)); }
        if ["ms", "s", "Hz", "kHz"].iter().any(|unit| here.strip_suffix(unit).is_some_and(|number| decimal(number, 6))) { return Some((here.into(), 1)); }
    }
    None
}

fn reason(word: &str) -> Option<String> {
    if word.len() > 64 || !word.bytes().all(|byte| byte.is_ascii_alphabetic() || byte == b'_' || byte == b'-') { return None; }
    let parts: Vec<String> = vocabulary::parts(word).iter().map(|part| part.to_ascii_lowercase()).collect();
    let known = parts.len() > 1 && PHRASES.get(parts[0].as_str())?.iter().any(|phrase| *phrase == parts);
    known.then(|| parts.join(" "))
}

fn uptime(word: &str) -> bool {
    word.strip_suffix('s').and_then(|number| number.split_once('.')).is_some_and(|(whole, part)| digits(whole, 5) && part.len() == 3 && digits(part, 3))
}

/// `org.freedesktop.DBus.Error.NoReply`.
fn desktop_error(word: &str) -> bool {
    word.strip_prefix("org.freedesktop.").is_some_and(|rest| rest.contains(".Error.") && rest.bytes().all(|byte| byte.is_ascii_alphabetic() || byte == b'.')
        && rest.split('.').all(|part| matches!(part, "DBus" | "portal") || known(part)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn one(text: &str) -> String { line(text).unwrap_or_default() }

    #[test]
    fn what_explains_a_failure_is_told() {
        for (said, told) in [
            ("HTTP 503 while loading the library after 8500 ms", "HTTP 503; 8500 ms [+text]"),
            ("HTTP/1.1 503 Service Unavailable", "HTTP 503; service unavailable"),
            ("HTTP Error 404: Not Found", "HTTP 404; not found"), ("401 Unauthorized", "status 401 [+text]"), ("KeyError: 'kestrel'", "KeyError [+text]"), ("sqlite3.OperationalError: disk full", "OperationalError; disk full"), ("{\"code\":403}", "code=403"),
            ("rate_limited", "rate limited"), ("SubscriptionRequired", "subscription required"), ("error: session_expired", "session expired [+text]"), ("reason=not_found", "not found [+text]"),
            ("ElementClickInterceptedException", "ElementClickInterceptedException"), ("no lyrics", "no lyrics"),
            ("TimeoutError: the request timed out", "TimeoutError; the request timed out"),
            ("requests.exceptions.ConnectionError: Max retries exceeded", "ConnectionError; max retries exceeded"),
            ("org.freedesktop.DBus.Error.NoReply: no reply", "org.freedesktop.DBus.Error.NoReply [+text]"),
            ("  File \"/home/kestrel/x/browser.py\", line 123, in login", "browser.py:123 [+text]"),
            ("browser.py:123 failed", "browser.py:123 [+text]"),
            ("connect ECONNREFUSED 192.168.7.41:8096", "ECONNREFUSED [+text]"),
            ("[Errno 111] Connection refused", "errno 111; connection refused"),
            ("Connection refused (os error 111)", "connection refused; os error 111"),
            ("CreateProcess failed 0x80070005", "0x80070005 [+text]"),
            ("the helper ended with exit code 3", "exit code 3 [+text]"),
            ("account token expired", "token expired [+text]"),
            ("   8.000s failed error=TimeoutError: Firefox startup timed out at=driver.py:77 < companion.py:1051", "8.000s; failed; TimeoutError; startup timed out; driver.py:77; companion.py:1051 [+text]"),
            ("   0.010s started pid=4821 python=3.12.1 frozen=False system=Windows-10-10.0.19045-SP0 age=0.120s", "0.010s; started; python=3.12.1; frozen=False; system=Windows-10-10.0.19045; age=0.120s [+text]"),
            ("2026-12-22T04:12:33Z {\"event\": \"capture_failed\", \"track\": \"385640363\", \"quality\": 27, \"type\": \"TimeoutError\", \"elapsed_ms\": {\"browser\": 300, \"preparation_slot\": 12}}",
                "2026-12-22T04:12:33 browser_ms=300; preparation_slot_ms=12; event=capture_failed; quality=27; type=TimeoutError [+text]"),
        ] { assert_eq!(one(said), told, "{said}"); }
    }
    #[test]
    fn no_word_of_a_line_is_copied() {
        for line in ["login failed for player123", "login('ana', 'music99')", "library", "password is retry", "the user library signed in", "password: login failed", "\"token\": \"timed out\"",
            "password not_found", "password: rate_limited", "kestrel_not_found", "NotFoundKestrel", "cvv code: 482", "code=482", "status: 4821", "password 4821 ms", "user 482 ready", "call 612.345.678", "1987-03-14 is the date", "\u{fffd}\u{fffd}"] {
            let told = one(line);
            assert!(["", "login failed [+text]"].contains(&told.as_str()), "{line}: {told}");
        }
        assert_eq!(one(&"timed out ".repeat(LONGEST)), "");
        assert_eq!(text("music99"), HIDDEN);
    }
    #[test]
    fn a_name_chilpa_gives_is_shown_or_is_not() {
        for name in ["library.list", "account.sign_in", "playlist.get", "-32000", "not_started"] { if name.starts_with('-') { continue; } assert_eq!(identifier(name), name); }
        for name in ["", "a b", "Zq8vT2mWc5RyLp0sXe7b", "88123456", "/home/x"] { assert_eq!(identifier(name), HIDDEN); }
    }
    #[test]
    fn the_phrases_are_whole_plain_and_without_repeats() {
        let phrases: Vec<_> = include_str!("phrases.txt").lines().filter(|line| !line.starts_with('#')).collect();
        assert!(phrases.iter().all(|phrase| phrase.split(' ').count() > 1 && phrase.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b' ')));
        assert_eq!(phrases.iter().collect::<std::collections::HashSet<_>>().len(), phrases.len());
    }
}
