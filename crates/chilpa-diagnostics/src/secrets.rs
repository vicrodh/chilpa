//! The secrets Chilpa itself holds, taken out of every text wherever they
//! appear: a helper's key, a server's password, a service's session. They
//! stay in this process's memory, as they already are, and are written
//! nowhere.
use crate::vocabulary;
use std::{collections::VecDeque, sync::{LazyLock, RwLock}};

pub(crate) const TAKEN_OUT: &str = "[private]";
/// The shortest value looked for: a shorter one is part of ordinary words.
const SHORTEST: usize = 6;
const LONGEST: usize = 8192;
/// Values kept, in all their spellings. The oldest leaves first.
const MOST: usize = 4096;
static KNOWN: LazyLock<RwLock<VecDeque<String>>> = LazyLock::new(RwLock::default);

/// Keeps one secret out of every log and report from now on, the ones
/// already in memory included: they are cleaned again on their way out.
pub fn remember(secret: &str) {
    let secret = secret.trim();
    if !(SHORTEST..=LONGEST).contains(&secret.len()) || vocabulary::knows(secret) || secret == TAKEN_OUT { return; }
    let mut known = KNOWN.write().unwrap_or_else(|error| error.into_inner());
    for form in spellings(secret) {
        if known.contains(&form) { continue; }
        if known.len() >= MOST { known.pop_front(); }
        known.push_back(form);
    }
}

/// The same for what Chilpa seals: every text of a JSON value, or the bytes
/// as one text.
pub fn remember_sealed(plain: &[u8]) {
    let Ok(text) = std::str::from_utf8(plain) else { return };
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(value @ (serde_json::Value::Object(_) | serde_json::Value::Array(_) | serde_json::Value::String(_))) => leaves(&value, 0),
        _ => remember(text),
    }
}

fn leaves(value: &serde_json::Value, depth: usize) {
    use serde_json::Value;
    if depth > 16 { return; }
    match value {
        // An address is caught by its shape, whole.
        Value::String(text) if !text.contains("://") => remember(text),
        Value::Array(items) => items.iter().for_each(|item| leaves(item, depth + 1)),
        Value::Object(fields) => fields.values().for_each(|item| leaves(item, depth + 1)),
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

/// `text` without any secret Chilpa knows.
pub(crate) fn take_out(text: &str) -> String {
    let known = KNOWN.read().unwrap_or_else(|error| error.into_inner());
    let mut text = text.to_string();
    let mut lower = text.to_ascii_lowercase();
    for secret in known.iter() {
        while let Some(at) = lower.find(secret.as_str()) {
            text.replace_range(at..at + secret.len(), TAKEN_OUT);
            lower.replace_range(at..at + secret.len(), TAKEN_OUT);
        }
    }
    text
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
}
