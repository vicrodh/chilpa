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

/// What is playing or its quality: a value with a field of its own, where a
/// word like any other says nothing private. Only a shape does, as when a
/// file with no tags has its path for a title.
pub fn name(text: &str) -> String {
    let text: String = crate::foreign::without_heard(&shapes::visible(text)).split_whitespace().collect::<Vec<_>>().join(" ");
    let private = |word: &str| word.split_once('=').is_some_and(|(name, value)| !value.is_empty() && shapes::label(name) == Label::Credential);
    if text.contains('\\') || text.split(' ').any(|word| shapes::path_like(word) || private(word)) { return clean(&text); }
    shapes::masked(&secrets::take_out(&text)).split(' ').map(|word| match shapes::hidden(word) {
        Some("[path]") | None => word,
        Some("[identity]") if !shapes::mail_like(word) => word,
        Some(stand_in) => stand_in,
    }).collect::<Vec<_>>().join(" ")
}

/// The device something plays on. One on the network can be called by its
/// host.
pub fn device(text: &str) -> String {
    name(text).split(' ').map(|word| shapes::masked_host(word).unwrap_or_else(|| word.into())).collect::<Vec<_>>().join(" ")
}

pub fn clean(text: &str) -> String {
    let text = without_bytes(&shapes::masked(&shapes::unescaped(&secrets::take_out(&without_value(&crate::foreign::without_heard(&shapes::visible(text)))))));
    let lower = without_fixed(&text.to_ascii_lowercase());
    if ["password", "passwd", "passphrase", "token", "bearer", "authorization", "cookie", "secret", "credential",
        "api_key", "api-key", "apikey", "access_key", "session=", "session_id", "sessionid", "private key", "username", "user_name",
        "signature", "client_id", "client-id"].iter().any(|key| lower.contains(key)) || shapes::proves_identity(&lower) {
        return SENSITIVE.into();
    }
    labelled(&words(&text))
}

/// Without what Chilpa itself says of a token and gives none away: why
/// something was kept, and what a plugin said, in its words for it.
fn without_fixed(lower: &str) -> String {
    let mut text = lower.strip_suffix("why=token").unwrap_or(lower).to_string();
    for said in ["token expired", "token was rejected", "invalid token", "token invalid", "token revoked", "invalid credentials"] {
        for end in [")", ";", " [+text]"] { text = text.replace(&format!("{said}{end}"), end); }
    }
    text
}

/// An answer that could not be read is described with the value that was
/// wrong in it: what kind it was is enough.
fn without_value(text: &str) -> String {
    let mut out = text.to_string();
    for (start, end) in [("invalid type: ", ", expected "), ("invalid value: ", ", expected "), ("unknown variant ", ", expected ")] {
        let Some(at) = out.find(start).map(|at| at + start.len()) else { continue };
        let until = out[at..].rfind(end).map_or(out.len(), |end| at + end);
        let kind = out[at..until].split(' ').next().filter(|kind| ["string", "integer", "map", "sequence", "null", "boolean", "floating", "character", "byte"].contains(kind)).unwrap_or("[hidden]").to_string();
        out.replace_range(at..until, &kind);
    }
    out
}

/// A list of numbers can be a text byte by byte, which is how a failed
/// conversion prints it: `[104, 117, ...]`.
fn without_bytes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('[') {
        let inside = &rest[start + 1..];
        let end = inside.find(|character: char| !(character.is_ascii_digit() || matches!(character, ',' | ' '))).unwrap_or(inside.len());
        out.push_str(&rest[..=start]);
        if inside[..end].matches(',').count() >= 3 { out.push_str("xxx"); } else { out.push_str(&inside[..end]); }
        rest = &inside[end..];
    }
    out.push_str(rest);
    out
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
    let mut out: Vec<std::borrow::Cow<'_, str>> = Vec::with_capacity(words.len());
    let mut at = 0;
    while at < words.len() {
        let word = words[at];
        if let Some(stand_in) = shapes::hidden(word) {
            out.push(stand_in.into());
            at = if stand_in == "[path]" { path_end(&words, at) } else { at } + 1;
            continue;
        }
        let before = |back: usize, one_of: &[&str]| at.checked_sub(back).is_some_and(|index| one_of.iter().any(|name| words[index].eq_ignore_ascii_case(name)));
        let named = before(1, &["user", "account", "username", "login"]) || (before(1, &["as"]) && before(2, &["in", "logged", "signed", "authenticated"]));
        let number = word.trim_matches(|character: char| !character.is_alphanumeric());
        // "user id 88123456", "uid 88123456".
        let named = named || before(1, &["uid", "userid", "user_id", "account_id"]) || (before(1, &["id"]) && before(2, &["user", "account", "member", "customer"]));
        let id = !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit());
        if named && (id || !ordinary(word)) {
            out.push("[identity]".into());
            while at + 1 < words.len() && !ordinary(words[at + 1]) && shapes::hidden(words[at + 1]).is_none() { at += 1; }
        } else {
            // What is asked of a plugin, and of which: no host is called so.
            // Nor is an event of the player, which comes after its thread.
            let event = text.starts_with("[playback +") && at > 0 && words[at - 1].ends_with(']') && words[..at - 1].iter().all(|word| !word.ends_with(']')) && crate::foreign::identifier(word) == word;
            let own = event || ["plugin=", "operation=", "method=", "job="].iter().any(|start| word.strip_prefix(start).is_some_and(|value| crate::foreign::identifier(value) == value));
            out.push(if own { word.into() } else { shapes::masked_host(word).map_or(word.into(), Into::into) });
        }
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
    // `path="/x/a b.flac" played=`: the quote that another field follows. One
    // that is part of a name is followed by more of it.
    if begins.contains("=\"") {
        let field = |word: &str| word.split_once('=').is_some_and(|(name, _)| !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'_'));
        if let Some(end) = (start..words.len()).find(|&at| words[at].ends_with('"') && !words[at].ends_with("=\"") && words.get(at + 1).is_some_and(|next| field(next))) { return end; }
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
        // The name of a part of Chilpa, and how ALSA calls a device.
        let own = (name == "web-sign-in" && ["web-sign-in", "warning: web-sign-in"].contains(&out[..out.len() - 1].trim())) || (name == "CARD" && out.ends_with("hw:CARD=")) || name == "no-session"
            // The number of a card, of a source: a person's is longer.
            || (["card", "id"].contains(&name) && { let value = after.trim_start(); let digits = value.bytes().take_while(u8::is_ascii_digit).count(); (1..=3).contains(&digits) && !value[digits..].starts_with(|next: char| next.is_alphanumeric() || "-_.".contains(next)) });
        match if own { Label::Other } else { shapes::label(name) } {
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
        assert_eq!(clean("endpoint 192.168.1.2"), "endpoint xx.xx.xx.2");
        assert_eq!(clean("1.2.15.3"), "xx.xx.xx.3");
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
        assert_eq!(clean("host 192.168.1.2"), "host xx.xx.xx.2");
    }
    #[test]
    fn a_path_ends_where_its_names_end() {
        assert_eq!(clean(r"cannot open C:\Users\Kestrel Lantern\Music\First.flac: No such file"), "cannot open [path] No such file");
        assert_eq!(clean("cannot open /home/kestrel/Lantern Pond could not be read"), "cannot open [path] could not be read");
        assert_eq!(clean("open \"/home/kestrel/Lantern Pond\" failed"), "open [path] failed");
        assert_eq!(clean("copied /a/b.flac then /c/d.flac"), "copied [path] then [path]");
    }
    #[test]
    fn a_server_is_told_apart_and_not_located() {
        assert_eq!(clean("chilpa-servers: removing source 3 (music.kestrel.net); its sync is stopped first"), "chilpa-servers: removing source 3 (music.xx.net); its sync is stopped first");
        assert_eq!(clean("failed to lookup kestrel.com:8096 again"), "failed to lookup xx.com:8096 again");
        assert_eq!(clean("refused by 192.168.7.99:8096"), "refused by xx.xx.xx.99:8096");
        assert_eq!(clean("source 4 (Living room) removed"), "source 4 (Living room) removed");
        assert_eq!(clean("user 88123456 failed"), "user [identity] failed");
        assert_eq!(clean("FromUtf8Error { bytes: [104, 117, 110, 116, 50, 255] }"), "FromUtf8Error { bytes: [xxx] }");
        assert_eq!(clean("audio: opened bluez_output.3C_22_FB_9A_10_7E.1"), "audio: opened bluez_output.xx_xx_xx_xx_xx_xx.1");
    }
    /// What Chilpa logs and a report needs.
    #[test]
    fn what_a_report_needs_is_left_as_it_is() {
        for line in ["source-catalog: plugin=org.fixture.source job=library ok=false elapsed_ms=8500", "opened hw:1,0 S24_3LE 192000 Hz 2 ch",
            "Chilpa 0.1.5 (2026-12-22, 349aa6c1b)", "native: plugin=org.fixture.source restarted ok=true", "NVIDIA GeForce RTX 3060", "devices: FiiO M11 Plus at 10002 read in 12 ms: 1 volumes, 0 known roots", "Selected output: Fosi Audio ZH3", "opened pipewire:alsa_output.usb-FiiO_FiiO_K7_Desktop_DAC-00.analog-stereo at 192000 Hz",
            "qrc: TypeError: Cannot read property 'width' of null", "pcm: format FLOAT_LE rate 96000 period 1024 buffer 4096",
            "thread 'main' panicked at library", "libQt6Core5Compat was loaded", "at 04:12:33 it stopped", "chilpa-servers: sync of source 3 started"] {
            assert_eq!(clean(line), line);
        }
    }
}
