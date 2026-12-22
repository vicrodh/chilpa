//! The secrets Chilpa itself holds, taken out of every text wherever they
//! appear: a helper's key, a server's password, a service's session. They
//! stay in this process's memory, as they already are, and are written
//! nowhere.
use crate::vocabulary;
use aho_corasick::{AhoCorasick, MatchKind};
use std::{collections::{BTreeMap, VecDeque}, sync::{LazyLock, RwLock}};

pub(crate) const TAKEN_OUT: &str = "[private]";
/// What Chilpa writes in the place of something. A secret that is part of one
/// of these words is not looked for inside it.
const STAND_INS: [&str; 8] = [TAKEN_OUT, crate::shapes::SENSITIVE, "[hidden]", "[identity]", "[identifier]", "[address]", "[path]", "[url]"];
/// The shortest value looked for: a shorter one is part of ordinary words.
const SHORTEST: usize = 6;
const LONGEST: usize = 8192;
/// Values kept of what one plugin stores. It can store a whole catalog; the
/// oldest leave first, and never one of Chilpa's or of another plugin.
const OF_A_PLUGIN: usize = 128;
const BYTES_OF_A_PLUGIN: usize = 16 * 1024;
/// One stored value with more texts than these is a catalog: only the texts
/// under a private name are taken from it.
const A_CATALOG: usize = 64;
const PLUGINS: usize = 32;

#[derive(Default)]
struct Known {
    own: Vec<String>,
    plugins: BTreeMap<String, VecDeque<String>>,
    /// Looks for all of them at once; made again when one is added.
    finder: Option<AhoCorasick>,
}
static KNOWN: LazyLock<RwLock<Known>> = LazyLock::new(RwLock::default);

fn worth(secret: &str) -> Option<&str> {
    let secret = secret.trim();
    ((SHORTEST..=LONGEST).contains(&secret.len()) && !vocabulary::knows(secret) && !STAND_INS.contains(&secret)).then_some(secret)
}

/// Keeps one secret of Chilpa's out of every log and report from now on, the
/// ones already in memory included: they are cleaned again on their way out.
/// Gives back what it was given.
pub fn remember<T: AsRef<str>>(given: T) -> T {
    if let Some(secret) = worth(given.as_ref()) {
        let mut known = KNOWN.write().unwrap_or_else(|error| error.into_inner());
        if !known.own.iter().any(|own| own == secret) {
            known.own.push(secret.into());
            known.finder = None;
        }
    }
    given
}

/// The same for what Chilpa seals: every text of a JSON value, or the bytes
/// as one text.
pub fn remember_sealed(plain: &[u8]) { texts(plain).iter().for_each(|(text, _)| { remember(text); }); }

/// The same for what a plugin keeps in its storage. Gives it back.
pub fn remember_of<T: AsRef<[u8]>>(plugin: &str, given: T) -> T {
    hold(plugin, given.as_ref());
    given
}

fn hold(plugin: &str, plain: &[u8]) {
    let mut found = texts(plain);
    if found.len() > A_CATALOG { found.retain(|(_, private)| *private); }
    // The last ones are kept, so more than those are not even looked at.
    found.drain(..found.len().saturating_sub(OF_A_PLUGIN));
    let mut known = KNOWN.write().unwrap_or_else(|error| error.into_inner());
    if !known.plugins.contains_key(plugin) && known.plugins.len() >= PLUGINS { return; }
    let values = known.plugins.entry(plugin.into()).or_default();
    let mut added = false;
    for secret in found.iter().filter_map(|(text, _)| worth(text)) {
        if values.iter().any(|value| value == secret) { continue; }
        values.push_back(secret.into());
        while values.len() > OF_A_PLUGIN || values.iter().map(String::len).sum::<usize>() > BYTES_OF_A_PLUGIN { values.pop_front(); }
        added = true;
    }
    if added { known.finder = None; }
}

/// The texts of a value, each with whether its name says it is private.
fn texts(plain: &[u8]) -> Vec<(String, bool)> {
    let Ok(text) = std::str::from_utf8(plain) else { return Vec::new() };
    let mut found = Vec::new();
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(value @ (serde_json::Value::Object(_) | serde_json::Value::Array(_) | serde_json::Value::String(_))) => leaves(&value, 0, false, &mut found),
        _ => found.push((text.to_string(), true)),
    }
    found
}

fn leaves(value: &serde_json::Value, depth: usize, private: bool, found: &mut Vec<(String, bool)>) {
    use serde_json::Value;
    if depth > 16 { return; }
    match value {
        // An address is caught by its shape, whole.
        Value::String(text) if !text.contains("://") => found.push((text.clone(), private)),
        Value::Array(items) => items.iter().for_each(|item| leaves(item, depth + 1, private, found)),
        Value::Object(fields) => fields.iter().for_each(|(name, item)| leaves(item, depth + 1, private || crate::shapes::label(name) != crate::shapes::Label::Other, found)),
        _ => {}
    }
}

/// How a program may print it: as it is, escaped, in an address, in base64
/// at any of its three offsets, in hexadecimal. Lowercase, as it is compared.
fn spellings(secret: &str) -> Vec<String> {
    let bytes = secret.as_bytes();
    let mut forms = vec![secret.to_string()];
    let escaped = serde_json::Value::from(secret).to_string();
    forms.push(escaped[1..escaped.len() - 1].to_string());
    forms.push(bytes.iter().map(|byte| if byte.is_ascii_alphanumeric() || b"-_.~".contains(byte) { (*byte as char).to_string() } else { format!("%{byte:02X}") }).collect());
    if bytes.len() >= 8 {
        forms.push(bytes.iter().map(|byte| format!("{byte:02x}")).collect());
        for offset in 0..3 {
            let mut padded = vec![0; offset];
            padded.extend_from_slice(bytes);
            let all = base64(&padded);
            // Only the characters no neighbour changes.
            let (from, to) = ([0, 2, 3][offset], padded.len() * 8 / 6);
            forms.push(all[from..to].to_string());
            forms.push(all[from..to].replace('+', "-").replace('/', "_"));
        }
    }
    let mut forms: Vec<_> = forms.into_iter().map(|form| form.to_ascii_lowercase()).collect();
    forms.sort();
    forms.dedup();
    forms
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let word = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        for digit in 0..=chunk.len() { out.push(DIGITS[(word >> (18 - 6 * digit) & 63) as usize] as char); }
    }
    out
}

fn finder() -> Option<AhoCorasick> {
    if let Some(finder) = &KNOWN.read().unwrap_or_else(|error| error.into_inner()).finder { return Some(finder.clone()); }
    let mut known = KNOWN.write().unwrap_or_else(|error| error.into_inner());
    let forms = known.own.iter().chain(known.plugins.values().flatten()).flat_map(|secret| spellings(secret));
    known.finder = Some(AhoCorasick::builder().ascii_case_insensitive(true).match_kind(MatchKind::LeftmostLongest).build(forms).ok()?);
    known.finder.clone()
}

/// `text` without any secret Chilpa knows. Read once from end to end, so what
/// is put in is not looked at again. Without the means to look, nothing of
/// the text is given.
pub(crate) fn take_out(text: &str) -> String {
    let Some(finder) = finder() else { return crate::shapes::SENSITIVE.into() };
    let own: Vec<(usize, usize)> = STAND_INS.iter().flat_map(|word| text.match_indices(word).map(|(at, word)| (at, at + word.len()))).collect();
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for found in finder.find_iter(text) {
        if own.iter().any(|(start, end)| *start <= found.start() && found.end() <= *end) { continue; }
        out.push_str(&text[from..found.start()]);
        out.push_str(TAKEN_OUT);
        from = found.end();
    }
    out.push_str(&text[from..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_known_secret_leaves_in_every_spelling() {
        let secret = "kestrel+7/lantern pond";
        remember_sealed(br#"{"server":"https://fixture.invalid","key":"kestrel+7/lantern pond"}"#);
        for form in [secret.to_string(), secret.to_uppercase(), "kestrel%2B7%2Flantern%20pond".into(), base64(secret.as_bytes()),
            base64(format!("x:{secret}").as_bytes()), base64(format!("xy:{secret}").as_bytes()),
            secret.bytes().map(|byte| format!("{byte:02x}")).collect()] {
            let out = take_out(&format!("sent {form} today"));
            assert!(out.contains(TAKEN_OUT) && out.starts_with("sent ") && out.ends_with(" today"), "{form}: {out}");
            assert!(!out.to_lowercase().contains("lantern"), "{out}");
        }
    }
    #[test]
    fn ordinary_words_are_not_taken_for_secrets() {
        remember("library"); remember("ana"); remember("");
        assert_eq!(take_out("the library of ana"), "the library of ana");
    }
    #[test]
    fn a_secret_that_is_part_of_a_stand_in_ends() {
        remember("privat");
        let once = take_out("a privat b");
        assert_eq!(once, "a [private] b");
        assert_eq!(take_out(&once), once);
    }
    #[test]
    fn what_a_plugin_stores_does_not_push_out_a_secret_of_chilpa() {
        remember("heron-meadow-one");
        let many: Vec<String> = (0..20_000).map(|index| format!("stored title {index} y")).collect();
        remember_of("org.fixture.storage", &serde_json::to_vec(&serde_json::json!({"cached": many, "token": "marsh-lantern-two"})).unwrap());
        for index in 0..1000 { remember_of("org.fixture.storage", format!("filler value {index} z").as_bytes()); }
        assert_eq!(take_out("at heron-meadow-one"), "at [private]");
        assert_eq!(take_out("stored title 19999 y"), "stored title 19999 y", "a catalog is no secret");
        assert_eq!(take_out("filler value 999 z"), "[private]");
        remember_of("org.fixture.other", br#"{"session":"marsh-lantern-two"}"#);
        assert_eq!(take_out("marsh-lantern-two"), "[private]");
    }
}
