//! The secrets Chilpa itself holds, taken out of every text wherever they
//! appear: a helper's key, a server's password, a service's session. They
//! stay in this process's memory, as they already are, and are written
//! nowhere.
use crate::{shapes::{self, Label}, vocabulary};
use aho_corasick::AhoCorasick;
use std::{collections::{BTreeMap, VecDeque}, sync::{Arc, LazyLock, Mutex, RwLock}};

pub(crate) const TAKEN_OUT: &str = "[private]";
/// What Chilpa writes in the place of something. A secret that is part of one
/// of these words is not looked for inside it.
const STAND_INS: [&str; 8] = [TAKEN_OUT, shapes::SENSITIVE, "[hidden]", "[identity]", "[identifier]", "[address]", "[path]", "[url]"];
/// The shortest value looked for: a shorter one is part of ordinary words.
const SHORTEST: usize = 6;
const LONGEST: usize = 8192;
/// Values kept of what one plugin stores. The oldest leave first, and never
/// one of Chilpa's or of another plugin.
const OF_A_PLUGIN: usize = 128;
const BYTES_OF_A_PLUGIN: usize = 16 * 1024;
const PLUGINS: usize = 64;

/// The secrets of one owner and what looks for all of them at once. Each
/// owner has its own, so a new secret costs only what that owner keeps.
#[derive(Default, Clone)]
struct Kept { values: VecDeque<String>, people: VecDeque<String>, finder: Option<Arc<AhoCorasick>> }

impl Kept {
    /// Whether it is new. People have a place of their own, so that a list of
    /// them cannot push out a token.
    fn hold(&mut self, secret: &str, person: bool, bounded: bool) -> bool {
        if self.values.iter().chain(&self.people).any(|value| value == secret) { return false; }
        let of = if person { &mut self.people } else { &mut self.values };
        of.push_back(secret.into());
        while bounded && (of.len() > OF_A_PLUGIN || of.iter().map(String::len).sum::<usize>() > BYTES_OF_A_PLUGIN) { of.pop_front(); }
        true
    }
}

/// By owner; Chilpa's own are under the empty name.
type Known = BTreeMap<String, Arc<Kept>>;
/// Read by whoever cleans a line, the log's lock taken: nothing slow is done
/// while this one is.
static KNOWN: LazyLock<RwLock<Known>> = LazyLock::new(RwLock::default);
/// Taken by whoever adds a secret, for as long as its finder takes to make.
static ADDING: Mutex<()> = Mutex::new(());

fn known() -> Known { KNOWN.read().unwrap_or_else(|error| error.into_inner()).clone() }

fn worth(secret: &str) -> Option<&str> {
    let secret = secret.trim();
    ((SHORTEST..=LONGEST).contains(&secret.len()) && !vocabulary::knows(secret) && !STAND_INS.contains(&secret) && !crate::plugins::is_plugin(secret)).then_some(secret)
}

/// Adds to what `owner` keeps. When it returns the secrets are looked for.
fn add<'a>(owner: &str, secrets: impl Iterator<Item = (&'a str, bool)>) {
    let _adding = ADDING.lock().unwrap_or_else(|error| error.into_inner());
    let known = known();
    if !owner.is_empty() && !known.contains_key(owner) && known.len() > PLUGINS { return; }
    let mut kept = known.get(owner).map(|kept| Kept::clone(kept)).unwrap_or_default();
    let mut added = false;
    for (secret, person) in secrets { added |= kept.hold(secret, person, !owner.is_empty()); }
    if !added { return; }
    let forms = kept.values.iter().chain(&kept.people).flat_map(|secret| spellings(secret));
    kept.finder = AhoCorasick::builder().ascii_case_insensitive(true).build(forms).ok().map(Arc::new);
    KNOWN.write().unwrap_or_else(|error| error.into_inner()).insert(owner.into(), Arc::new(kept));
}

/// Keeps one secret of Chilpa's out of every log and report from now on, the
/// ones already in memory included: they are cleaned again on their way out.
/// Gives back what it was given.
pub fn remember<T: AsRef<str>>(given: T) -> T {
    add("", worth(given.as_ref()).into_iter().map(|secret| (secret, false)));
    given
}

/// The same for what Chilpa seals: every text of a JSON value, or the bytes
/// as one text.
pub fn remember_sealed(plain: &[u8]) { add("", texts("", plain).iter().filter_map(|(text, _)| Some((worth(text)?, false)))); }

/// The same for what a plugin keeps in its storage under `key`, when a name
/// or its shape says it is private: it also keeps there what it plays, and on
/// what. Gives it back.
pub fn remember_of<T: AsRef<[u8]>>(plugin: &str, key: &str, given: T) -> T {
    let mut found = texts(key, given.as_ref());
    found.retain(|(text, label)| *label != Label::Other || shapes::hidden(text) == Some("[identifier]"));
    let (people, own): (Vec<_>, Vec<_>) = found.iter().filter_map(|(text, label)| Some((worth(text)?, *label == Label::Person))).partition(|(_, person)| *person);
    // The last ones are kept, so more than those are not even looked at.
    let last = |of: &[(&'_ str, bool)]| of.len().saturating_sub(OF_A_PLUGIN);
    add(plugin, people[last(&people)..].iter().chain(&own[last(&own)..]).copied());
    given
}

/// The texts of a value, each with what the names around it say of it.
fn texts(key: &str, plain: &[u8]) -> Vec<(String, Label)> {
    let Ok(text) = std::str::from_utf8(plain) else { return Vec::new() };
    let mut found = Vec::new();
    let label = named(key, Label::Other);
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(value @ (serde_json::Value::Object(_) | serde_json::Value::Array(_) | serde_json::Value::String(_))) => leaves(&value, 0, label, false, &mut found),
        // One long word by itself is a token far more often than a title.
        _ => {
            let word = text.trim();
            let alone = label == Label::Other && word.len() >= 16 && !word.contains(char::is_whitespace) && !shapes::device(word);
            found.push((text.to_string(), if alone { Label::Credential } else { label }));
        }
    }
    found
}

fn is_thing(name: &str) -> bool {
    const THINGS: &[&str] = &["plugin", "device", "output", "track", "album", "artist", "playlist", "genre", "item", "source", "image", "station", "show", "episode"];
    vocabulary::parts(name).iter().any(|part| THINGS.contains(&part.to_ascii_lowercase().trim_end_matches('s')))
}

/// What `name` says of its value, inside one that `around` already told of.
/// The id of a track or of a device is no person's.
fn named(name: &str, around: Label) -> Label {
    match shapes::label(name) {
        Label::Credential => Label::Credential,
        Label::Person if around == Label::Other && is_thing(name) => Label::Other,
        Label::Person if around != Label::Credential => Label::Person,
        _ => around,
    }
}

/// `thing` when it is inside one that is named after no person: its id is not
/// a person's either.
fn leaves(value: &serde_json::Value, depth: usize, label: Label, thing: bool, found: &mut Vec<(String, Label)>) {
    use serde_json::Value;
    if depth > 16 { return; }
    match value {
        // An address is caught by its shape, whole.
        Value::String(text) if !text.contains("://") => found.push((text.clone(), label)),
        // An id or a code that is a number, when its name says so.
        Value::Number(number) if label != Label::Other => found.push((number.to_string(), label)),
        Value::Array(items) => items.iter().for_each(|item| leaves(item, depth + 1, label, thing, found)),
        Value::Object(fields) => fields.iter().for_each(|(name, item)| {
            let label = if thing && matches!(name.as_str(), "id" | "ids") { label } else { named(name, label) };
            leaves(item, depth + 1, label, is_thing(name), found)
        }),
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

/// `text` without any secret Chilpa knows. All are looked for in the text as
/// it came, so what is put in is not looked at again. Without the means to
/// look, nothing of the text is given.
pub(crate) fn take_out(text: &str) -> String {
    let own: Vec<(usize, usize)> = STAND_INS.iter().flat_map(|word| text.match_indices(word).map(|(at, word)| (at, at + word.len()))).collect();
    let mut found = Vec::new();
    for kept in known().values() {
        let Some(finder) = &kept.finder else { return shapes::SENSITIVE.into() };
        found.extend(finder.find_overlapping_iter(text).map(|at| (at.start(), at.end())).filter(|at| !own.iter().any(|(start, end)| *start <= at.0 && at.1 <= *end)));
    }
    found.sort_unstable();
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (start, end) in found {
        // Two that share a part leave together.
        if start >= from { out.push_str(&text[from..start]); out.push_str(TAKEN_OUT); }
        from = from.max(end);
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
        remember_of("org.fixture.storage", "cache", &serde_json::to_vec(&serde_json::json!({"cached": many, "token": "marsh-lantern-two"})).unwrap());
        for index in 0..1000 { remember_of("org.fixture.storage", "session", format!("filler value {index} z").as_bytes()); }
        assert_eq!(take_out("at heron-meadow-one"), "at [private]");
        assert_eq!(take_out("stored title 19999 y"), "stored title 19999 y", "a catalog is no secret");
        assert_eq!(take_out("filler value 999 z"), "[private]");
        remember_of("org.fixture.other", "state", br#"{"session":"marsh-lantern-two"}"#);
        assert_eq!(take_out("marsh-lantern-two"), "[private]");
        // More people than fit do not push out the token beside them.
        let people: Vec<String> = (0..500).map(|index| format!("member {index} w")).collect();
        remember_of("org.fixture.people", "cache", &serde_json::to_vec(&serde_json::json!({"token": "osprey-lantern-four", "users": people})).unwrap());
        assert_eq!(take_out("osprey-lantern-four"), "[private]");
    }
    #[test]
    fn two_secrets_that_share_a_part_leave_together() {
        remember("wren-orchard-five");
        remember_of("org.fixture.shares", "token", b"orchard-five-stone");
        assert_eq!(take_out("a wren-orchard-five-stone b"), "a [private] b");
        remember("five-stone-bridge");
        assert_eq!(take_out("a wren-orchard-five-stone-bridge b"), "a [private] b");
    }
    #[test]
    fn an_id_that_is_a_number_is_known_and_people_do_not_push_out_a_token() {
        remember_of("org.fixture.numbers", "state", br#"{"user_id":88123456,"session":"heath-lantern-six","count":99123456}"#);
        assert_eq!(take_out("88123456 99123456"), "[private] 99123456");
        let people: Vec<String> = (0..500).map(|index| format!("friend {index} v")).collect();
        remember_of("org.fixture.numbers", "friends", &serde_json::to_vec(&serde_json::json!({"users": people})).unwrap());
        assert_eq!(take_out("heath-lantern-six"), "[private]");
    }
}
