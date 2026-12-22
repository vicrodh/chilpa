//! What a plugin or its helper wrote. Nobody here chose the words, so the
//! rule is turned around: a line keeps the words of `words.txt`, bounded
//! numbers and names of errors made of those words, and nothing else. What
//! is not understood is `[hidden]`; a line with nothing left is dropped.
use crate::shapes::{self, Label};
use crate::{secrets, vocabulary};

pub(crate) const HIDDEN: &str = "[hidden]";
/// A longer line is dropped whole: cutting it could part a name from its value.
pub(crate) const LONGEST: usize = 4096;
const MARKS: &str = ":=,;()[]{}<>\"'&?!|*#";
/// What may follow a credential's name when nothing is being given away.
const STATES: &[&str] = &["expired", "expires", "invalid", "missing", "rejected", "required", "refused", "refresh", "refreshed", "refreshing", "renewed", "renewal",
    "revoked", "not", "was", "is", "are", "were", "has", "did", "does", "could", "cannot", "can", "be", "been", "for", "from", "of", "in", "on", "to", "and", "or", "the", "a", "an",
    "error", "failed", "failure", "denied", "absent", "empty", "wrong", "unavailable", "unsupported", "file", "request", "requested", "response", "check", "verification",
    "exchange", "endpoint", "type", "storage", "found", "with", "by", "while", "after", "before", "http", "status", "code", "stored", "saved", "loaded", "read", "accepted", "used", "server", "again", "no", "timeout", "timed", "out", "changed", "closed", "ended", "started", "lost"];
const UNITS: &[&str] = &["ms", "s", "sec", "min", "hz", "Hz", "kHz", "khz", "KB", "MB", "GB", "KiB", "MiB", "GiB", "B", "%", "kbps"];
const MEASURES: &[&str] = &["ms", "elapsed", "duration", "bytes", "size", "frames", "samples", "length", "count", "total", "offset", "position", "timeout",
    "limit", "rate", "decoded", "written", "received", "seconds", "sent", "wait", "expected", "actual"];

/// What one source of lines left pending. Each stream has its own, so a line
/// of another plugin cannot use it up.
#[derive(Default)]
pub struct Carry { pending: bool, armored: bool }

#[derive(Debug)]
enum Piece<'a> { Atom(&'a str), Mark(char), Space, Bad }

#[derive(PartialEq, Clone, Copy)]
enum Hiding { No, Named, Field, Rest, AfterCredential }

/// The line without anything but what is known to be harmless; `None` when it
/// is dropped.
pub fn line(carry: &mut Carry, raw: &str) -> Option<String> {
    if raw.len() > LONGEST || raw.contains('\u{fffd}') { carry.pending = true; return None; }
    if let Some(inside) = shapes::armor(raw) { carry.armored = inside; carry.pending = false; return None; }
    if carry.armored { return None; }
    let text = shapes::unescaped(&secrets::take_out(&shapes::visible(raw)).replace(secrets::TAKEN_OUT, HIDDEN));
    let (kept, pending) = kept(&text);
    let was_pending = std::mem::replace(&mut carry.pending, pending);
    if was_pending { None } else { kept }
}

/// One text by itself, such as the message of an error.
pub fn text(raw: &str) -> String {
    line(&mut Carry::default(), &raw.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_else(|| HIDDEN.into())
}

/// The date and time a line starts with, and what follows. A zone is left out.
fn stamp(text: &str) -> (&str, &str) {
    let shape = |from: usize, shape: &str| text.as_bytes().get(from..from + shape.len())
        .is_some_and(|bytes| bytes.iter().zip(shape.bytes()).all(|(byte, wanted)| if wanted == b'0' { byte.is_ascii_digit() } else { *byte == wanted }));
    if !shape(0, "0000-00-00") { return ("", text); }
    let mut end = 10;
    if shape(10, " 00:00:00") || shape(10, "T00:00:00") { end = 19; }
    let mut rest = &text[end..];
    if let Some(fraction) = rest.strip_prefix(['.', ',']) { rest = fraction.trim_start_matches(|character: char| character.is_ascii_digit()); }
    if let Some(utc) = rest.strip_prefix('Z') { rest = utc; }
    let zone = rest.trim_start();
    if zone.len() >= 5 && zone.starts_with(['+', '-']) && zone.as_bytes()[1..5].iter().all(u8::is_ascii_digit) { rest = &zone[5..]; }
    // A date stuck to something else is not a stamp.
    if rest.starts_with(|character: char| !character.is_whitespace()) { return ("", text); }
    (&text[..end], rest)
}

fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut found = Vec::new();
    for (index, word) in text.split_whitespace().enumerate() {
        if index > 0 { found.push(Piece::Space); }
        let mut rest = word;
        while !rest.is_empty() {
            if let Some(after) = rest.strip_prefix(HIDDEN) { found.push(Piece::Bad); rest = after; continue; }
            // My own stand-ins come back as they were.
            let (now, later) = rest.split_at(rest.find(HIDDEN).unwrap_or(rest.len()));
            let strange = now.chars().any(|character| !(character.is_ascii_alphanumeric() || "_-.+%/".contains(character) || MARKS.contains(character)));
            if strange || shapes::hidden(now).is_some() {
                found.push(Piece::Bad);
                // Its name may still be waiting for a value.
                if let Some(mark @ (':' | '=')) = now.chars().last() { found.push(Piece::Mark(mark)); }
            } else {
                let mut start = 0;
                for (at, character) in now.char_indices().filter(|(_, character)| MARKS.contains(*character)) {
                    if at > start { found.push(Piece::Atom(&now[start..at])); }
                    found.push(Piece::Mark(character));
                    start = at + 1;
                }
                if start < now.len() { found.push(Piece::Atom(&now[start..])); }
            }
            rest = later;
        }
    }
    found
}

fn kept(text: &str) -> (Option<String>, bool) {
    let (stamp, text) = stamp(text);
    let proof = shapes::proves_identity(&text.to_ascii_lowercase());
    let pieces = pieces(text);
    // The name a value follows: what stands before a colon or an equals sign.
    let named = |at: usize| pieces[at + 1..].iter().find(|piece| !matches!(piece, Piece::Space | Piece::Mark('"' | '\'')))
        .is_some_and(|piece| matches!(piece, Piece::Mark(':' | '=')));
    let mut out = String::new();
    let (mut hiding, mut useful, mut measure, mut row, mut unnamed) = (Hiding::No, false, false, false, false);
    for (at, piece) in pieces.iter().enumerate() {
        match piece {
            Piece::Space => { if !out.ends_with(' ') { out.push(' '); } }
            Piece::Mark(mark) => {
                if !"\"'()".contains(*mark) { row = false; }
                match (hiding, mark) {
                    (Hiding::Rest, _) => continue,
                    (Hiding::Field, ',' | ';' | '}' | '&') => { hiding = Hiding::No; measure = false; }
                    (Hiding::Field, _) => continue,
                    (_, ',' | ';' | '}' | '&') => measure = false,
                    (Hiding::Named, ':' | '=') => hiding = Hiding::Field,
                    (Hiding::AfterCredential, ':' | '=') => { hiding = Hiding::Rest; }
                    _ => {}
                }
                out.push(*mark);
            }
            Piece::Bad => { if hiding == Hiding::AfterCredential { hiding = Hiding::Rest; } unnamed = named(at); row = false; hide(&mut out); }
            Piece::Atom(atom) => {
                if matches!(hiding, Hiding::Rest | Hiding::Field) { hide(&mut out); continue; }
                let label = shapes::label(atom);
                let is_name = named(at);
                unnamed = false;
                let counted = std::mem::take(&mut row);
                let bare = bare_number(atom);
                // Digits in a row are a telephone, a card, a number of a person.
                let beside = bare && (counted || next_atom(&pieces, at).is_some_and(bare_number));
                row = bare;
                let good = if hiding == Hiding::AfterCredential && !is_name {
                    let state = STATES.contains(&atom.trim_end_matches('.').to_ascii_lowercase().as_str()) || (atom.len() == 3 && bare && ('1'..='5').contains(&atom.chars().next().unwrap_or('0')))
                        || (label == Label::Credential && harmless(atom, false));
                    if !state { hiding = Hiding::Rest; }
                    state
                } else { !beside && !(proof && atom.bytes().filter(u8::is_ascii_digit).count() >= 4) && (harmless(atom, measure) || (counted && UNITS.contains(atom))) };
                if good { out.push_str(atom); useful = true; } else { hide(&mut out); if !is_name { measure = false; continue; } }
                if is_name {
                    measure = vocabulary::parts(atom).iter().any(|part| MEASURES.contains(&part.to_ascii_lowercase().as_str()));
                    hiding = match label { Label::Credential => Hiding::AfterCredential, Label::Person if plugin_follows(&pieces, at) => Hiding::No, Label::Person => Hiding::Named, Label::Other => if good { Hiding::No } else { unnamed = true; hiding } };
                } else {
                    // A name measures one value.
                    measure = false;
                    if label == Label::Credential { hiding = Hiding::AfterCredential; }
                }
            }
        }
    }
    let ends_open = pieces.iter().rev().find(|piece| !matches!(piece, Piece::Space | Piece::Mark('"' | '\''))).is_some_and(|piece| matches!(piece, Piece::Mark(':' | '=')));
    let pending = ends_open && (hiding != Hiding::No || unnamed);
    let out = out.trim();
    let kept = useful.then(|| if stamp.is_empty() { out.to_string() } else { format!("{stamp} {out}") });
    (kept, pending)
}

fn next_atom<'a>(pieces: &[Piece<'a>], at: usize) -> Option<&'a str> {
    for piece in &pieces[at + 1..] {
        match piece { Piece::Atom(atom) => return Some(atom), Piece::Space | Piece::Mark('(' | ')' | '"' | '\'') => {}, _ => return None }
    }
    None
}

/// `plugin_id=` a plugin there is.
fn plugin_follows(pieces: &[Piece<'_>], at: usize) -> bool {
    pieces[at + 1..].iter().find_map(|piece| match piece { Piece::Atom(atom) => Some(*atom), Piece::Bad => Some(""), _ => None }).is_some_and(crate::plugins::is_plugin)
}

/// Says once that something was here.
fn hide(out: &mut String) {
    let end = out.trim_end_matches([' ', '"', '\'', '(', ')', '[', '.', '-']).len();
    let own = out[..end].ends_with(HIDDEN.trim_end_matches(']')) || out[..end].ends_with(HIDDEN);
    if own { out.truncate(out.trim_end_matches(' ').len()); } else { out.push_str(HIDDEN); }
}

fn bare_number(atom: &str) -> bool {
    atom.bytes().all(|byte| byte.is_ascii_digit())
}

fn harmless(atom: &str, measure: bool) -> bool {
    let atom = atom.trim_end_matches('.');
    if atom.is_empty() || crate::plugins::is_plugin(atom) || matches!(atom, "-" | "--" | "->" | "HTTP/1.0" | "HTTP/1.1" | "HTTP/2" | "HTTP/3" | "I/O") { return true; }
    if atom.contains(['/', '+']) { return false; }
    let digits = |text: &str, most: usize| !text.is_empty() && text.len() <= most && text.bytes().all(|byte| byte.is_ascii_digit());
    let most = if measure { 12 } else { 5 };
    let number = atom.strip_prefix('-').unwrap_or(atom);
    let decimal = |text: &str, most: usize| match text.split_once('.') { Some((whole, part)) => digits(whole, most) && digits(part, 3), None => digits(text, most) };
    if decimal(number, most) { return true; }
    if UNITS.iter()
        .any(|unit| number.strip_suffix(unit).is_some_and(|number| decimal(number, 12))) { return true; }
    let version = atom.strip_prefix(['v', 'V']).unwrap_or(atom).split('.').collect::<Vec<_>>();
    if version.len() == 3 && version.iter().all(|part| digits(part, 3)) { return true; }
    // A status of Windows, which says what failed.
    if atom.len() == 10 && (atom.starts_with("0x8") || atom.starts_with("0xC") || atom.starts_with("0xc")) && atom[2..].bytes().all(|byte| byte.is_ascii_hexdigit()) { return true; }
    if atom.contains('%') { return false; }
    if vocabulary::knows(atom) { return true; }
    let parts = vocabulary::parts(atom);
    let (numbers, names): (Vec<&str>, Vec<&str>) = parts.iter().partition(|part| digits(part, usize::MAX));
    !names.is_empty() && names.iter().all(|part| vocabulary::knows(part))
        && (numbers.is_empty() || (numbers.len() == 1 && numbers[0].len() <= 3 && shapes::label(atom) == Label::Other))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn one(text: &str) -> String { line(&mut Carry::default(), text).unwrap_or_default() }

    #[test]
    fn what_explains_a_failure_survives() {
        for line in ["HTTP 503 while loading the library after 8500 ms", "TimeoutError: the request timed out", "browser.py:123 failed",
            "connection refused (ECONNREFUSED)", "token expired", "the session token was rejected with 401", "0.512s started python=3.12.1 frozen=false",
            "{\"event\": \"capture_failed\", \"attempt\": 2, \"elapsed_ms\": 1234567}", "retry in 30 s", "code=-32000", "CreateProcess failed 0x80070005"] {
            assert_eq!(one(line), line);
        }
        assert_eq!(one("2026-12-22T04:12:33Z {\"event\": \"playback_start\"}"), "2026-12-22T04:12:33 {\"event\": \"playback_start\"}");
        assert_eq!(one("2026-12-22 04:12:33 -0600"), "", "a stamp by itself says nothing");
    }
    #[test]
    fn what_is_not_known_to_be_harmless_does_not() {
        assert_eq!(one("could not open Midnight Lantern by Kestrel"), "could not open [hidden] by [hidden]");
        assert_eq!(one("track 385640363 failed"), "track [hidden] failed");
        assert_eq!(one("call 55 1234 5678 now"), "call [hidden] now");
        assert_eq!(one("elapsed=5s 88123456"), "elapsed=5s [hidden]");
        assert_eq!(one("password is retry"), "password is [hidden]");
        assert_eq!(one("h u n t e r"), "");
        assert_eq!(one("contraseña: retry"), "[hidden]: retry");
    }
    #[test]
    fn a_line_keeps_its_shape_around_what_is_hidden() {
        assert_eq!(one(r#"{"event":"login","user":{"id":88123456,"name":"Jo Kestrel"}}"#), r#"{"event":"login","user":[hidden],"name":"[hidden]"}}"#);
        assert_eq!(one("user=kestrel plan=retry; ready"), "user=[hidden]; ready");
    }
    #[test]
    fn a_line_cleaned_again_stays_as_it_was() {
        for text in ["could not open Midnight Lantern by Kestrel", "{\"event\": \"x\", \"key\": \"abc\", \"n\": 3}", "user=ana, retry 3", "Authorization: Bearer abc",
            "open /home/ana/x y z failed: 3", "id: 5; code=7", "token abc", "a (b) [c] \"d\" failed", "device 3c:22:fb:9a:10:7e lost"] {
            let first = one(text);
            assert_eq!(one(&first), first, "{text}");
        }
    }
    #[test]
    fn a_pending_value_is_of_its_own_stream() {
        let (mut first, mut second) = (Carry::default(), Carry::default());
        assert_eq!(line(&mut first, "Authorization:").as_deref(), Some("Authorization:"));
        assert_eq!(line(&mut second, "ready").as_deref(), Some("ready"));
        assert_eq!(line(&mut first, "retry"), None);
        assert_eq!(line(&mut first, "retry").as_deref(), Some("retry"));
        assert_eq!(line(&mut first, "-----BEGIN PRIVATE KEY-----"), None);
        assert_eq!(line(&mut second, "ready").as_deref(), Some("ready"));
        assert_eq!(line(&mut first, "retry"), None);
        assert_eq!(line(&mut first, "-----END PRIVATE KEY-----"), None);
        assert_eq!(line(&mut first, "retry").as_deref(), Some("retry"));
    }
    #[test]
    fn a_line_that_cannot_be_read_is_dropped() {
        assert_eq!(one(&"ready ".repeat(LONGEST)), "");
        assert_eq!(one("ready \u{fffd}"), "");
    }
}
