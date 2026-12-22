//! What a plugin or its helper wrote. Nobody here chose the words, so the
//! rule is turned around: a word stays when `words.txt` has it, a number
//! when what stands next to it says it is a code, a measure or a version.
//! Everything else is masked where it stands, so the line can still be read;
//! a line with nothing left is dropped.
use crate::shapes::{self, Label};
use crate::{secrets, vocabulary};

pub(crate) const HIDDEN: &str = "[hidden]";
/// What a number leaves. Always the same, so it does not tell its length.
pub(crate) const NUMBER: &str = "xxx";
/// A longer line is dropped whole: cutting it could part a name from its value.
pub(crate) const LONGEST: usize = 4096;
const MARKS: &str = ":=,;()[]{}<>\"'&?!|*#";
/// What may follow the name of a credential or of a person when neither is
/// being given away.
const STATES: &[&str] = &["expired", "expires", "invalid", "missing", "rejected", "required", "refused", "refresh", "refreshed", "refreshing", "renewed", "renewal",
    "revoked", "not", "was", "is", "are", "were", "has", "did", "does", "could", "cannot", "can", "be", "been", "for", "from", "of", "in", "on", "to", "and", "or", "the", "a", "an",
    "error", "failed", "failure", "denied", "absent", "empty", "wrong", "unavailable", "unsupported", "file", "request", "requested", "response", "check", "verification",
    "exchange", "endpoint", "type", "storage", "found", "with", "by", "while", "after", "before", "http", "status", "code", "stored", "saved", "loaded", "read", "accepted", "used",
    "server", "again", "no", "timeout", "timed", "out", "changed", "closed", "ended", "started", "lost", "logged", "connected", "disconnected", "signed", "opened", "library", "mismatch"];
const UNITS: &[&str] = &["ms", "s", "sec", "min", "hz", "Hz", "kHz", "khz", "KB", "MB", "GB", "KiB", "MiB", "GiB", "B", "%", "kbps"];
/// Names whose number is a measure, by any of their words.
const MEASURES: &[&str] = &["ms", "elapsed", "duration", "count", "total", "timeout", "limit", "rate", "times", "decoded", "seconds", "wait", "attempt", "attempts", "retries",
    "tries", "port", "pid", "ppid", "width", "height", "bits", "channels", "hz"];
/// Those that count bytes or samples, which grow longer.
const SIZES: &[&str] = &["bytes", "size", "frames", "samples", "length", "offset", "position"];
/// Names and words whose number says what went wrong.
const CODES: &[&str] = &["http", "status", "errno", "error", "code", "winerror", "exit", "signal", "attempt", "retry", "try", "step"];
/// What can be counted in words: "3 attempts".
const COUNTED: &[&str] = &["attempts", "tries", "retries", "times", "items", "tracks", "albums", "artists", "playlists", "bytes", "frames", "samples", "pages", "requests",
    "lines", "files", "rows", "windows", "tabs", "processes", "connections", "entries", "seconds", "minutes", "hours", "days", "milliseconds"];
const VERSIONED: &[&str] = &["version", "python", "firefox", "chrome", "chromium", "browser", "chilpa", "protocol", "runtime", "ssl", "ffmpeg", "qt", "windows", "kernel"];

/// What one source of lines left pending. Each stream has its own, so a line
/// of another plugin cannot use it up.
#[derive(Default)]
pub struct Carry { pending: bool, armored: u8 }

#[derive(Debug)]
enum Piece<'a> { Atom(&'a str), Mark(char), Space, Bad }

#[derive(PartialEq, Clone, Copy)]
enum Hiding {
    No,
    /// After a person's name, before the mark that gives its value.
    Named,
    /// Inside that value; how many brackets are open in it.
    Field(usize),
    /// After a person, with no mark: until a word that says what happened.
    Person,
    /// After a credential: only what says its state.
    Credential,
    /// After a credential and a mark: nothing, to the end of the line.
    Rest,
}

/// The line without anything but what is known to be harmless; `None` when it
/// is dropped.
pub fn line(carry: &mut Carry, raw: &str) -> Option<String> {
    if raw.len() > LONGEST || raw.contains('\u{fffd}') { carry.pending = true; return None; }
    if let Some(after) = shapes::armor(raw) { carry.armored = after; carry.pending = false; return None; }
    if carry.armored > 0 { carry.armored -= 1; return None; }
    let text = shapes::masked(&shapes::unescaped(&secrets::take_out(&shapes::visible(raw)).replace(secrets::TAKEN_OUT, HIDDEN)));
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
    // Of these years, which no date of birth is.
    if !shape(0, "0000-00-00") || !("2024".."2100").contains(&&text[..4]) { return ("", text); }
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
    // A name nobody knows, or a private one, that a line ends on.
    let (mut hiding, mut useful, mut open) = (Hiding::No, false, false);
    // The last name was a measure: its value does not open a credential's.
    let mut measured = false;
    for (at, piece) in pieces.iter().enumerate() {
        match piece {
            Piece::Space => {
                let covered = matches!(hiding, Hiding::Rest | Hiding::Field(_)) && !out.ends_with([':', '=']);
                if !covered && !out.ends_with(' ') { out.push(' '); }
            }
            Piece::Mark(mark) => {
                hiding = match (hiding, mark) {
                    (Hiding::Rest, _) => continue,
                    (Hiding::Field(depth), '[' | '(' | '{') => { hiding = Hiding::Field(depth + 1); continue; }
                    (Hiding::Field(depth), ']' | ')' | '}') if depth > 0 => { hiding = Hiding::Field(depth - 1); continue; }
                    (Hiding::Field(0), ',' | ';' | '}' | '&') => Hiding::No,
                    (Hiding::Field(_), _) => continue,
                    (Hiding::Named, ':' | '=') => Hiding::Field(0),
                    (Hiding::Person, ',' | ';' | '}' | '&' | ':' | '=') => Hiding::No,
                    (Hiding::Credential, ':' | '=') if !measured => Hiding::Rest,
                    (hiding, _) => hiding,
                };
                out.push(*mark);
            }
            Piece::Bad => {
                if hiding == Hiding::Credential { hiding = Hiding::Rest; }
                open = named(at);
                let end = out.trim_end().len();
                if !matches!(hiding, Hiding::Rest | Hiding::Field(_)) || !out[..end].ends_with(NUMBER) { hide(&mut out); }
            }
            Piece::Atom(atom) => {
                let is_name = named(at);
                let label = shapes::label(atom);
                if matches!(hiding, Hiding::Rest | Hiding::Field(_)) {
                    // One mask for all of it, whatever it was made of.
                    let end = out.trim_end().len();
                    if !out[..end].ends_with(HIDDEN) && !out[..end].ends_with(NUMBER) { mask(&mut out, atom); }
                    continue;
                }
                let numeric = atom.trim_start_matches('-').starts_with(|character: char| character.is_ascii_digit());
                let state = STATES.contains(&atom.trim_end_matches('.').to_ascii_lowercase().as_str());
                let good = masked(atom) || if numeric { !proof && explained(&pieces, at) } else {
                    harmless(atom) && match hiding {
                        Hiding::Person => state,
                        Hiding::Credential => state || label == Label::Credential,
                        _ => true,
                    }
                };
                match hiding {
                    Hiding::Person if state && !numeric => hiding = Hiding::No,
                    Hiding::Credential if !good => hiding = Hiding::Rest,
                    _ => {}
                }
                if good { out.push_str(atom); useful |= !masked(atom); } else { mask(&mut out, atom); }
                open = is_name && (!good || label != Label::Other || hiding != Hiding::No);
                if is_name { measured = measures(atom); }
                match label {
                    Label::Credential if hiding != Hiding::Rest => { hiding = Hiding::Credential; measured = false; }
                    // The id of a plugin is no person's.
                    Label::Person if hiding == Hiding::No && good && !plugin_follows(&pieces, at) => hiding = if is_name { Hiding::Named } else { Hiding::Person },
                    // "signed in as", with whoever it is after it.
                    _ if greets(&pieces, at) => hiding = if hiding == Hiding::No { Hiding::Person } else { hiding },
                    _ => {}
                }
                if !good && label == Label::Person && hiding == Hiding::No { hiding = if is_name { Hiding::Named } else { Hiding::Person }; }
            }
        }
    }
    let ends_open = pieces.iter().rev().find(|piece| !matches!(piece, Piece::Space | Piece::Mark('"' | '\''))).is_some_and(|piece| matches!(piece, Piece::Mark(':' | '=')));
    let out = out.trim();
    let kept = useful.then(|| if stamp.is_empty() { out.to_string() } else { format!("{stamp} {out}") });
    (kept, ends_open && open)
}

/// The word before this one, with nothing but a space between.
fn word_before<'a>(pieces: &[Piece<'a>], at: usize) -> Option<&'a str> {
    match (pieces.get(at.checked_sub(2)?)?, pieces.get(at - 1)?) { (Piece::Atom(atom), Piece::Space) => Some(atom), _ => None }
}

fn greets(pieces: &[Piece<'_>], at: usize) -> bool {
    let is = |atom: Option<&str>, words: &[&str]| atom.is_some_and(|atom| words.iter().any(|word| atom.eq_ignore_ascii_case(word)));
    let Piece::Atom(atom) = &pieces[at] else { return false };
    is(Some(atom), &["hello", "hi", "welcome"]) || (is(Some(atom), &["as"]) && is(word_before(pieces, at), &["in", "logged", "signed", "authenticated"]))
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

/// A number leaves a number's mask, and a run of them only one: how many
/// there were can be the length of a password.
fn mask(out: &mut String, atom: &str) {
    if !atom.starts_with(|character: char| character.is_ascii_digit() || character == '-') && atom != NUMBER { return hide(out); }
    let end = out.trim_end_matches([' ', ',', ';', ':', '-', '|']).len();
    if out[..end].ends_with(NUMBER) { out.truncate(end); } else { out.push_str(NUMBER); }
}

/// What this module or `shapes` left there before.
fn masked(atom: &str) -> bool {
    atom == NUMBER || atom == "xx" || atom.strip_prefix("xx.xx.xx.").is_some_and(|last| digits(last.trim_end_matches('.'), 3))
}

fn digits(text: &str, most: usize) -> bool {
    !text.is_empty() && text.len() <= most && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn measures(name: &str) -> bool {
    has_part(name, MEASURES) || has_part(name, SIZES) || has_part(name, CODES)
}

fn has_part(name: &str, of: &[&str]) -> bool {
    vocabulary::parts(name).iter().any(|part| of.contains(&part.to_ascii_lowercase().as_str()))
}

/// Whether what stands next to a number says what it is. Without that it can
/// be an id, a telephone, a code to sign in, a byte of a key.
fn explained(pieces: &[Piece<'_>], at: usize) -> bool {
    let Piece::Atom(atom) = &pieces[at] else { return false };
    let atom = atom.trim_end_matches('.');
    let number = atom.strip_prefix('-').unwrap_or(atom);
    let decimal = |text: &str, most: usize| match text.split_once('.') { Some((whole, part)) => digits(whole, most) && digits(part, 3), None => digits(text, most) };
    if UNITS.iter().any(|unit| number.strip_suffix(unit).is_some_and(|number| decimal(number, 7))) { return true; }
    // A status of Windows, which says what failed.
    if atom.len() == 10 && (atom.starts_with("0x8") || atom.starts_with("0xC") || atom.starts_with("0xc")) && atom[2..].bytes().all(|byte| byte.is_ascii_hexdigit()) { return true; }
    let version = || atom.split('.').count() <= 3 && atom.split('.').all(|part| digits(part, 3));
    // Windows numbers its network errors from 10000.
    let code = || digits(number, 3) || (digits(number, 5) && (atom.starts_with('-') || number.starts_with("100") || number.starts_with("110")));
    // What follows a person or a credential is theirs, whatever comes next.
    if word_before(pieces, at).is_some_and(|word| shapes::label(word) != Label::Other) { return false; }
    if let (Some(Piece::Space), Some(Piece::Atom(next))) = (pieces.get(at + 1), pieces.get(at + 2)) {
        let next = next.trim_end_matches('.');
        if UNITS.contains(&next) && decimal(number, 7) { return true; }
        if COUNTED.iter().any(|word| next.eq_ignore_ascii_case(word)) && digits(number, 5) { return true; }
    }
    if let Some(word) = word_before(pieces, at) {
        let is = |words: &[&str]| words.iter().any(|known| word.eq_ignore_ascii_case(known));
        if is(&["with", "got", "returned", "answered"]) && digits(number, 3) && ('4'..='5').contains(&number.chars().next().unwrap_or('0')) { return true; }
        if (is(CODES) && code()) || (is(&["line"]) && digits(number, 5)) || (is(VERSIONED) && version()) { return true; }
    }
    // The name before the mark, whatever quotes and spaces lie between.
    let mut before = pieces[..at].iter().rev().filter(|piece| !matches!(piece, Piece::Space | Piece::Mark('"' | '\'')));
    let (Some(Piece::Mark(':' | '=')), Some(Piece::Atom(name))) = (before.next(), before.next()) else { return false };
    if masked(name) && name.contains('.') { return digits(number, 5); }
    if shapes::label(name) != Label::Other { return false; }
    let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
    (has_part(name, SIZES) && decimal(number, 12)) || (has_part(name, MEASURES) && decimal(number, 7)) || (has_part(name, CODES) && code())
        || (has_part(name, VERSIONED) && version()) || (matches!(ending, "py" | "rs" | "js" | "cpp" | "qml") && digits(number, 5)) || (has_part(name, &["line"]) && digits(number, 5))
}

fn harmless(atom: &str) -> bool {
    let atom = atom.trim_end_matches('.');
    if atom.is_empty() || crate::plugins::is_plugin(atom) || matches!(atom, "-" | "--" | "->" | "HTTP/1.0" | "HTTP/1.1" | "HTTP/2" | "HTTP/3" | "I/O") { return true; }
    if atom.contains(['/', '+', '%']) { return false; }
    if vocabulary::knows(atom) || UNITS.contains(&atom) { return true; }
    if atom.strip_prefix(['v', 'V']).is_some_and(|version| version.split('.').count() == 3 && version.split('.').all(|part| digits(part, 3))) { return true; }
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
        assert_eq!(one("track 385640363 failed"), "track xxx failed");
        assert_eq!(one("call 55 1234 5678 now"), "call xxx now");
        assert_eq!(one("elapsed=5s 88123456"), "elapsed=5s xxx");
        assert_eq!(one("password is retry"), "password is [hidden]");
        assert_eq!(one("h u n t e r"), "");
        assert_eq!(one("contraseña: retry"), "[hidden]: retry");
    }
    #[test]
    fn a_line_keeps_its_shape_around_what_is_hidden() {
        assert_eq!(one(r#"{"event":"login","user":{"id":88123456,"name":"Jo Kestrel"}}"#), r#"{"event":"login","user":[hidden]}"#);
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
