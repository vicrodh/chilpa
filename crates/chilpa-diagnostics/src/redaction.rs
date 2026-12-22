//! I redact before a line enters memory, disk, the window or an export.
//! These are the lines Chilpa and its libraries write; what a plugin wrote
//! goes through `foreign`, which keeps only what it knows to be harmless.
use crate::shapes::{self, Label, SENSITIVE};
use crate::{secrets, vocabulary};

/// Only explicitly typed library version facts may bypass address detection.
pub fn version(text: &str) -> String {
    if text.len() <= 32 && text.split('.').count() <= 4
        && text.split('.').all(|part| !part.is_empty() && part.len() <= 8 && part.bytes().all(|byte| byte.is_ascii_digit())) {
        text.into()
    } else {
        clean(text)
    }
}

pub fn clean(text: &str) -> String {
    let text = shapes::unescaped(&secrets::take_out(&shapes::visible(text)));
    let lower = text.to_ascii_lowercase();
    if ["password", "passwd", "passphrase", "token", "bearer", "authorization", "cookie", "secret", "credential",
        "api_key", "api-key", "apikey", "access_key", "session=", "session_id", "sessionid", "private key", "username", "user_name",
        "signature", "client_id", "client-id"].iter().any(|key| lower.contains(key)) || shapes::proves_identity(&lower) {
        return SENSITIVE.into();
    }
    labelled(&words(&text))
}

/// Endings of a file's name, where a path with spaces in it stops.
fn ends_a_file(word: &str) -> bool {
    let word = word.trim_end_matches(|character: char| !character.is_alphanumeric());
    word.rsplit_once('.').is_some_and(|(_, ending)| ["flac", "mp3", "m4a", "ogg", "oga", "opus", "wav", "aiff", "aif", "dsf", "dff", "ape", "wv", "cue", "iso",
        "jpg", "jpeg", "png", "webp", "avif", "json", "log", "db", "so", "conf", "toml", "qml", "rs", "txt", "lrc", "m3u", "m3u8", "zip", "exe", "dll", "py"]
        .contains(&ending.to_ascii_lowercase().as_str()))
}

/// A word any program writes, by itself.
fn ordinary(word: &str) -> bool {
    let word = word.trim_matches(|character: char| !character.is_alphanumeric());
    word.is_empty() || word.bytes().all(|byte| byte.is_ascii_digit()) || vocabulary::knows(word)
}

fn words(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<&str> = Vec::with_capacity(words.len());
    let mut at = 0;
    while at < words.len() {
        let word = words[at];
        if let Some(stand_in) = shapes::hidden(word) {
            out.push(stand_in);
            at = if stand_in == "[path]" { path_end(&words, at) } else { at } + 1;
            continue;
        }
        let before = |back: usize, one_of: &[&str]| at.checked_sub(back).is_some_and(|index| one_of.iter().any(|name| words[index].eq_ignore_ascii_case(name)));
        let named = before(1, &["user", "account", "username", "login"]) || (before(1, &["as"]) && before(2, &["in", "logged", "signed", "authenticated"]));
        if named && !ordinary(word) {
            out.push("[identity]");
            while at + 1 < words.len() && !ordinary(words[at + 1]) && shapes::hidden(words[at + 1]).is_none() { at += 1; }
        } else { out.push(word); }
        at += 1;
    }
    out.join(" ")
}

/// The last word of the path that starts at `start`. A name with spaces in it
/// goes on for as long as a later word belongs to a path or is no word a
/// program writes.
fn path_end(words: &[&str], start: usize) -> usize {
    let begins = words[start];
    if let Some(quote @ ('"' | '\'')) = begins.chars().next() {
        if begins[1..].contains(quote) { return start; }
        if let Some(end) = (start + 1..words.len()).find(|&at| words[at].contains(quote)) { return end; }
    }
    let mut end = start;
    loop {
        if ends_a_file(words[end]) { return end; }
        let next = (end + 1..words.len()).find(|&at| ends_a_file(words[at]) || shapes::hidden(words[at]) == Some("[path]"));
        match next { Some(at) => end = at, None => break }
    }
    while end + 1 < words.len() && !ordinary(words[end + 1]) && shapes::hidden(words[end + 1]).is_none() { end += 1; }
    end
}

/// Takes out what a name says is private: the whole line for a credential,
/// the value for a person.
fn labelled(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(mark) = rest.find([':', '=']) {
        let before = rest[..mark].trim_end_matches([' ', '"', '\'']);
        let name = before.rsplit(|character: char| !(character.is_ascii_alphanumeric() || "_-.".contains(character))).next().unwrap_or("");
        let after = &rest[mark + 1..];
        out.push_str(&rest[..=mark]);
        rest = after;
        match shapes::label(name) {
            Label::Credential => return SENSITIVE.into(),
            Label::Person if !after.trim_start().starts_with("[identity]") => {
                let end = after.find([',', ';', '}', '&', ')']).unwrap_or(after.len());
                if after[..end].trim().is_empty() { continue; }
                out.push_str("[identity]");
                rest = &after[end..];
            }
            _ => {}
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numeric_versions_are_an_explicit_bounded_exception() {
        assert_eq!(version("1.2.15.3"), "1.2.15.3");
        assert_eq!(version(""), "");
        assert_eq!(clean("endpoint 192.168.1.2"), "endpoint [address]");
        assert_eq!(clean("1.2.15.3"), "[address]");
        for value in ["password=fixture", "/home/fixture/1.2.15.3", "https://fixture.invalid/1.2.15.3", "1.2.15.3 person@fixture.invalid"] {
            assert!(!version(value).contains("fixture"));
        }
        assert_eq!(version(&"1".repeat(33)), "[identifier]");
    }
    #[test]
    fn private_fields_and_locations_never_reach_the_sink() {
        for input in ["Authorization: Bearer fixture", "password=fixture", "{\"api_key\":\"fixture\"}", "token fixture", "cookie fixture"] {
            assert!(!clean(input).contains("fixture"));
        }
        assert_eq!(clean("read /home/person/music.flac from https://example.invalid/a?key=fixture"), "read [path] from [url]");
        assert_eq!(clean("user person@example.invalid C:\\Users\\person\\Music"), "user [identity] [path]");
        assert_eq!(clean("audio: opened 96000 Hz"), "audio: opened 96000 Hz");
        for input in ["https://user:fixture@example.invalid/path?key=fixture", "API-Key: fixture", "Authorization:\nBearer fixture", "to\0ken=fixture"] {
            assert!(!clean(input).contains("fixture"));
        }
        assert_eq!(clean("{\"file\":\"/home/person/private.flac\"}"), "[path]");
        assert_eq!(clean("café 日本語"), "café 日本語");
        assert_eq!(clean("host 192.168.1.2"), "host [address]");
    }
    #[test]
    fn a_path_ends_where_its_names_end() {
        assert_eq!(clean(r"cannot open C:\Users\Kestrel Lantern\Music\First.flac: No such file"), "cannot open [path] No such file");
        assert_eq!(clean("cannot open /home/kestrel/Lantern Pond could not be read"), "cannot open [path] could not be read");
        assert_eq!(clean("open \"/home/kestrel/Lantern Pond\" failed"), "open [path] failed");
        assert_eq!(clean("copied /a/b.flac then /c/d.flac"), "copied [path] then [path]");
    }
    /// What Chilpa logs and a report needs.
    #[test]
    fn what_a_report_needs_is_left_as_it_is() {
        for line in ["source-catalog: plugin=org.fixture.source job=library ok=false elapsed_ms=8500", "opened hw:1,0 S24_3LE 192000 Hz 2 ch",
            "Chilpa 0.1.5 (2026-12-22, 349aa6c1b)", "native: plugin=org.fixture.source restarted ok=true", "NVIDIA GeForce RTX 3060",
            "qrc: TypeError: Cannot read property 'width' of null", "pcm: format FLOAT_LE rate 96000 period 1024 buffer 4096",
            "thread 'main' panicked at library", "libQt6Core5Compat was loaded", "at 04:12:33 it stopped", "chilpa-servers: sync of source 3 started"] {
            assert_eq!(clean(line), line);
        }
    }
}
