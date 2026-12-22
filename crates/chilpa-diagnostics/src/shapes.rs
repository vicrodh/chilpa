//! What is private by its shape alone, in a word read by itself.
use crate::vocabulary;

pub(crate) const SENSITIVE: &str = "[redacted sensitive log entry]";

/// Without the characters that show nothing and split a word in two.
pub(crate) fn visible(text: &str) -> String {
    text.chars().filter(|&character| (!character.is_control() || character.is_whitespace())
        && !matches!(character, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        && !(0xfe00..=0xfe0f).contains(&u32::from(character))).collect()
}

/// Quotes as they were before a program escaped them, any number of times.
pub(crate) fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(character, '"' | '\'') { while out.ends_with('\\') { out.pop(); } }
        out.push(character);
    }
    out
}

/// Where a device or a computer is, masked in place: the line says which
/// one it was and still reads.
pub(crate) fn masked(text: &str) -> String { masked_devices(&masked_hardware(&masked_addresses(text))) }

/// Hardware addresses, as `xx:xx:xx:xx:xx:xx`. A sound server writes one
/// inside the name of a Bluetooth device.
fn masked_hardware(text: &str) -> String {
    let bytes = text.as_bytes();
    if [b':', b'-', b'_'].iter().all(|mark| bytes.iter().filter(|byte| *byte == mark).count() < 5) { return text.into(); }
    let mut out = String::with_capacity(text.len());
    let (mut from, mut at) = (0, 0);
    while at + 17 <= bytes.len() {
        let run = &bytes[at..at + 17];
        let mark = run[2];
        let whole = b":-_".contains(&mark) && run.iter().enumerate().all(|(index, byte)| if index % 3 == 2 { *byte == mark } else { byte.is_ascii_hexdigit() })
            && (at == 0 || !bytes[at - 1].is_ascii_alphanumeric()) && bytes.get(at + 17).is_none_or(|byte| !byte.is_ascii_alphanumeric());
        if !whole { at += 1; continue; }
        out.push_str(&text[from..at]);
        out.push_str(&["xx"; 6].join(&(mark as char).to_string()));
        at += 17;
        from = at;
    }
    out.push_str(&text[from..]);
    out
}

/// The name a sound server gives a device: its maker and its model.
pub(crate) fn device(word: &str) -> bool {
    ["alsa_output.", "alsa_input.", "bluez_output.", "bluez_input."].iter().any(|start| word.contains(start))
        && word.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-.:,;\"'()".contains(&byte))
}

fn serial(piece: &str) -> bool {
    // A model has a letter or two beside its number; a serial goes back and
    // forth.
    let turns = piece.as_bytes().windows(2).filter(|pair| pair[0].is_ascii_digit() != pair[1].is_ascii_digit()).count();
    key_like(piece) || (piece.len() >= 8 && (turns >= 4 || piece.bytes().all(|byte| byte.is_ascii_digit())))
}

/// The names of devices, without the long number that is of one unit alone.
fn masked_devices(text: &str) -> String {
    // Most lines name none.
    if !text.contains("put.") { return text.into(); }
    text.split_inclusive(char::is_whitespace).map(|word| {
        if !device(word.trim_end()) { return word.to_string(); }
        word.split_inclusive(|character: char| !character.is_ascii_alphanumeric()).map(|piece| {
            let body = piece.trim_end_matches(|character: char| !character.is_ascii_alphanumeric());
            if serial(body) { format!("xxx{}", &piece[body.len()..]) } else { piece.into() }
        }).collect()
    }).collect()
}

/// IPv4 addresses with only their last number: enough to tell two devices
/// apart, and not where they are.
fn masked_addresses(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(|character: char| character.is_ascii_digit()) {
        let run = &rest[start..];
        let end = run.find(|character: char| !(character.is_ascii_digit() || character == '.')).unwrap_or(run.len());
        let number = run[..end].trim_end_matches('.');
        let alone = !rest[..start].ends_with(|character: char| character.is_ascii_alphanumeric() || character == '.');
        out.push_str(&rest[..start]);
        match number.rsplit_once('.').filter(|_| alone && number.parse::<std::net::Ipv4Addr>().is_ok()
            && !(run[number.len()..end] == *"." && run[end..].starts_with(char::is_alphabetic))) {
            Some((_, last)) => { out.push_str("xx.xx.xx."); out.push_str(last); out.push_str(&run[number.len()..end]); }
            None => out.push_str(&run[..end]),
        }
        rest = &run[end..];
    }
    out.push_str(rest);
    out
}

/// First names of a host that say what it serves and not whose it is.
const SERVES: &[&str] = &["www", "api", "music", "media", "audio", "stream", "streaming", "radio", "home", "server", "nas", "cloud", "cdn", "files", "app", "login", "auth",
    "navidrome", "jellyfin", "emby", "plex", "subsonic", "airsonic", "gonic", "ampache", "koel", "funkwhale", "lms"];
/// Endings of a file's name that no host has.
const FILES: &[&str] = &["flac", "mp3", "m4a", "ogg", "oga", "opus", "wav", "aiff", "aif", "dsf", "dff", "ape", "wv", "cue", "iso", "jpg", "jpeg", "png", "webp", "avif", "json",
    "log", "db", "conf", "toml", "qml", "txt", "lrc", "exe", "dll", "js", "cpp", "sqlite", "html", "xml", "desktop"];
/// What Chilpa's own events are called, and the public services it names.
const EXACT: &[&str] = &["scrobble.kept", "scrobble.sent", "scrobble.held", "scrobble.dropped", "scrobble.dropping", "scrobble.refused", "scrobble.playing_now", "listening.record_failed", "cast.stall",
    "cast.positions", "last.fm", "listenbrainz.org", "chilpa.app", "api.chilpa.app"];
/// How the names of the desktop's services, of Qt's modules and of its
/// messages start.
const PROGRAMS: &[&str] = &["org.freedesktop.", "org.mpris.", "org.kde.", "org.gnome.", "org.bluez.", "app.chilpa.", "qtquick.", "qtqml.", "qtmultimedia.", "qt.", "kf."];
/// What a message of Qt is about, after its "qt.".
const OF_QT: &[&str] = &["qpa", "qml", "quick", "core", "gui", "network", "multimedia", "svg", "dbus", "widgets", "text", "scenegraph", "rhi", "shadertools", "tlsbackend", "permissions", "accessibility", "labs", "modeltest", "kirigami", "config", "coreaddons", "windowsystem", "iconthemes", "i18n"];
/// Endings that make a host of whatever starts like one of those.
const HOSTS: &[&str] = &["com", "net", "org", "io", "me", "dev", "app", "info", "xyz", "cloud", "eu", "uk", "us", "mx", "es", "de", "fr", "ai", "gg", "tv", "co", "casa", "home", "house"];

/// Whether a name with dots is one Chilpa knows. Any other can be a host.
fn known_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let last = lower.rsplit('.').next().unwrap_or("");
    crate::plugins::is_plugin(name) || EXACT.contains(&lower.as_str()) || FILES.contains(&last) || (last == "so" && lower.starts_with("lib")) || of_a_program(name)
}

fn of_a_program(name: &str) -> bool {
    let lower = &name.to_ascii_lowercase();
    // A service and a module are written with a capital; a host is not.
    let own = |label: &str| label.starts_with(|first: char| first.is_ascii_uppercase()) || matches!(label, "portal" | "login1" | "systemd1" | "impl");
    let shaped = if lower.starts_with("qt.") || lower.starts_with("kf.") { lower.split('.').nth(1).is_some_and(|label| OF_QT.contains(&label)) }
        else if lower.starts_with("qt") { true } else if lower.starts_with("app.") { name.split('.').count() == 3 } else { name.split('.').nth(2).is_some_and(own) };
    shaped && PROGRAMS.iter().any(|start| lower.starts_with(start)) && !HOSTS.contains(&lower.rsplit('.').next().unwrap_or("")) && lower.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._".contains(&byte))
}

/// A file of Chilpa's own source, which is public: where it panicked, or the
/// line of its interface that failed.
fn own_source(word: &str) -> bool {
    let word = word.trim_matches(|character: char| !character.is_ascii_alphanumeric());
    let path = word.split(':').take(if word.starts_with("qrc:") { 2 } else { 1 }).collect::<Vec<_>>().join(":");
    let numbers = &word[path.len()..];
    let inside = path.strip_prefix("crates/chilpa-").filter(|_| path.ends_with(".rs")).or_else(|| path.strip_prefix("qrc:/qt/qml/app/chilpa/").filter(|_| path.ends_with(".qml")));
    inside.is_some_and(|rest| !rest.contains("..") && rest.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte)))
        && numbers.split(':').all(|part| part.len() <= 5 && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// A host's name with only its ending, and its first word when that says what
/// it serves: `music.xx.net`. `None` for what is not one.
pub(crate) fn masked_host(word: &str) -> Option<String> {
    if !word.contains('.') || device(word) || own_source(word) { return None; }
    let part = |character: char| character.is_alphanumeric() || "_.-".contains(character);
    let mut out = String::with_capacity(word.len());
    let mut rest = word;
    while let Some(start) = rest.find(part) {
        let end = rest[start..].find(|character| !part(character)).map_or(rest.len(), |end| start + end);
        let name = rest[start..end].trim_matches(['.', '-', '_']);
        let at = start + rest[start..end].find(name).unwrap_or(0);
        out.push_str(&rest[..at]);
        let labels: Vec<&str> = name.split('.').collect();
        let last = labels[labels.len() - 1];
        // A version ends in a number, and an abbreviation in a letter.
        let ends = last.starts_with("xn--") || (last.chars().count() >= 2 && last.chars().all(char::is_alphabetic));
        if labels.len() < 2 || !ends || !name.chars().any(char::is_alphabetic) || known_name(name)
            || labels == ["xx", last] || (labels.len() == 3 && labels[1] == "xx" && SERVES.contains(&labels[0].to_ascii_lowercase().as_str())) { out.push_str(name); }
        else if labels.len() > 2 && SERVES.contains(&labels[0].to_ascii_lowercase().as_str()) { out.push_str(&format!("{}.xx.{last}", labels[0])); }
        else { out.push_str(&format!("xx.{last}")); }
        out.push_str(&rest[at + name.len()..end]);
        rest = &rest[end..];
    }
    out.push_str(rest);
    (out != word).then_some(out)
}

/// What stands for `word` when it holds an address, a path, an identity or
/// a key. The word is what lies between two spaces.
pub(crate) fn hidden(word: &str) -> Option<&'static str> {
    // Most words are short and plain: nothing below is found in them.
    if word.len() < 8 && word.bytes().all(|byte| byte.is_ascii_alphanumeric()) { return None; }
    if device(word) && !word.split(|character: char| !character.is_ascii_alphanumeric()).any(serial) && masked_hardware(word) == word { return None; }
    if own_source(word) || windows_status(word.trim_matches(|character: char| !character.is_ascii_alphanumeric())) { return None; }
    // `index=0/12`: which of how many.
    if word.split_once('=').and_then(|(name, of)| Some((name, of.split_once('/')?))).is_some_and(|(name, (one, all))| name == "index"
        && [one, all].iter().all(|number| (1..=6).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit()))) { return None; }
    let lower = word.to_ascii_lowercase();
    if lower.contains("://") || lower.contains("www.") || lower.contains("data:") { return Some("[url]"); }
    if word.contains('@') { return Some("[identity]"); }
    if word.contains('\\') || (word.contains('/') && !protocol(word)) || word.starts_with('~') { return Some("[path]"); }
    if address(&lower) { return Some("[address]"); }
    let runs = || word.split(|character: char| !(character.is_ascii_alphanumeric() || "_-+.=%".contains(character)));
    if runs().flat_map(|run| run.split('=')).any(|run| run.len() >= 32 && !crate::plugins::is_plugin(run.trim_matches('.')) && crate::foreign::error_type(run) != Some(run) && !of_a_program(run)) { return Some("[identifier]"); }
    if word.split(|character: char| !character.is_ascii_alphanumeric()).any(key_like) { return Some("[identifier]"); }
    None
}

/// An address of mail, or somebody at a computer, and not "Live @ Wembley".
pub(crate) fn mail_like(word: &str) -> bool {
    word.match_indices('@').any(|(at, _)| word[..at].ends_with(char::is_alphanumeric) && word[at + 1..].starts_with(char::is_alphanumeric))
}

/// A status of Windows: `0xC0000005`, `0x80070005`.
pub(crate) fn windows_status(word: &str) -> bool {
    word.len() == 10 && ["0x80", "0xC0", "0xc0"].iter().any(|start| word.starts_with(start)) && word[2..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Whether a word of a title or of a device's name is where a file is, and
/// not two words with a slash between, as in "AC/DC".
pub(crate) fn path_like(word: &str) -> bool {
    let (mut before, mut slashes) = (' ', 0);
    for (at, character) in word.char_indices() {
        if character == '/' {
            slashes += 1;
            if !before.is_alphanumeric() && word[at + 1..].starts_with(|next: char| next.is_alphanumeric() || matches!(next, '/' | '.')) { return true; }
        }
        before = character;
    }
    let file = word.rsplit_once('.').is_some_and(|(_, ending)| (2..=5).contains(&ending.len()) && ending.bytes().all(|byte| byte.is_ascii_alphanumeric()));
    slashes > 2 || (slashes > 0 && (file || word.starts_with('~') || word.contains(':')))
}

fn protocol(word: &str) -> bool {
    let word = word.trim_matches(|character: char| !character.is_ascii_alphanumeric());
    // "24/96", the bits and the rate of a track.
    let short = |part: &str| (1..=3).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit());
    word.split_once('/').is_some_and(|(bits, rate)| short(bits) && short(rate)) || matches!(word, "HTTP/1.0" | "HTTP/1.1" | "HTTP/2" | "HTTP/3" | "n/a" | "N/A" | "I/O" | "i/o")
}

/// Letters and digits in no order a word has: `x7Kp2qLm9`, `dXNlcjpwYXNz`,
/// `9f86d081884c`.
fn key_like(run: &str) -> bool {
    let has = |test: fn(&u8) -> bool| run.as_bytes().iter().any(test);
    let (upper, lower, digit) = (has(u8::is_ascii_uppercase), has(u8::is_ascii_lowercase), has(u8::is_ascii_digit));
    if run.len() >= 12 && digit && (upper || lower) && run.bytes().all(|byte| byte.is_ascii_hexdigit()) { return true; }
    let scrambled = || run.len() * 10 < vocabulary::parts(run).len() * 26;
    (run.len() >= 8 && upper && lower && digit && scrambled())
        || (run.len() >= 10 && upper && lower && scrambled())
        || (run.len() >= 12 && (upper || lower) && digit && scrambled())
}

fn address(word: &str) -> bool {
    let of = |test: fn(char) -> bool| word.split(move |character| !test(character)).filter(|run| !run.is_empty());
    let v4 = of(|c| c.is_ascii_digit() || c == '.').any(|run| run.trim_matches('.').parse::<std::net::Ipv4Addr>().is_ok());
    let with_colons = || of(|c| c.is_ascii_hexdigit() || ":.".contains(c)).filter(|run| run.matches(':').count() >= 2);
    let v6 = with_colons().any(|run| {
        // The port, the label before it or a last colon may be stuck to it.
        let run = run.trim_matches('.');
        let inner = run.strip_suffix(':').filter(|short| !short.ends_with(':')).unwrap_or(run);
        let after = inner.strip_prefix(':').filter(|short| !short.starts_with(':')).unwrap_or(inner);
        after.bytes().filter(u8::is_ascii_hexdigit).count() >= 4 && after.parse::<std::net::Ipv6Addr>().is_ok()
    });
    let mac = of(|c| c.is_ascii_hexdigit() || ":-".contains(c)).any(|run| [':', '-'].iter().any(|mark| {
        let pairs: Vec<_> = run.trim_matches(*mark).split(*mark).collect();
        pairs.len() >= 6 && pairs.iter().all(|pair| pair.len() == 2)
    }));
    let named = of(|c| c.is_alphanumeric() || ".-_".contains(c)).any(|run| [".local", ".lan", ".home", ".internal", ".localdomain", ".ts.net", ".home.arpa"]
        .iter().any(|suffix| run.trim_matches('.').ends_with(suffix)));
    v4 || v6 || mac || named
}

/// What a name says about the value next to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Label { Credential, Person, Other }

const CREDENTIALS: &[&str] = &["key", "keys", "pass", "passwd", "password", "passwords", "passphrase", "passcode", "pwd", "pw", "token", "tokens",
    "secret", "secrets", "auth", "authorization", "authentication", "bearer", "basic", "cookie", "cookies", "cvv", "cvc", "session", "sessions", "sid", "jwt", "credential",
    "credentials", "signature", "sig", "sign", "signed", "nonce", "otp", "pin", "csrf", "xsrf", "apikey", "seed", "private", "certificate",
    "challenge", "verifier", "assertion", "license", "licence", "salt", "hmac", "digest", "hash", "ticket", "grant"];
const PEOPLE: &[&str] = &["id", "ids", "uid", "uuid", "guid", "user", "users", "username", "userid", "usr", "account", "accounts", "login", "logon",
    "email", "mail", "emails", "nick", "nickname", "owner", "member", "subscriber", "customer", "client", "phone", "mobile", "birth", "birthday",
    "birthdate", "born", "serial", "card", "document", "address", "latitude", "longitude", "zip", "fullname", "firstname", "lastname", "surname", "person", "who"];

pub(crate) fn label(name: &str) -> Label {
    let parts: Vec<String> = vocabulary::parts(name).iter().map(|part| part.to_ascii_lowercase()).collect();
    let whole = parts.concat();
    if parts.iter().any(|part| CREDENTIALS.contains(&part.as_str()))
        || ["password", "passwd", "token", "secret", "cookie", "credential", "apikey", "accesskey", "authoriz", "signature", "sessionid"].iter().any(|word| whole.contains(word)) {
        Label::Credential
    } else if parts.iter().any(|part| PEOPLE.contains(&part.as_str())) || ["displayname", "realname", "userid", "username"].iter().any(|word| whole.contains(word)) {
        Label::Person
    } else { Label::Other }
}

/// How many lines a key may take. One whose end never comes, because the
/// line was lost, takes no more than these.
const ARMORED: u8 = 160;

/// For the first or last line of an armored key, how many lines after it can
/// be the key's.
pub(crate) fn armor(line: &str) -> Option<u8> {
    let lower = line.to_ascii_lowercase();
    let (begins, ends) = (|dashes: &str| lower.contains(&format!("{dashes}begin")), lower.contains("-----end") || lower.contains("---- end"));
    if begins("-----") || begins("---- ") {
        let last = |word: &str| lower.rfind(word).unwrap_or(0);
        return Some(if ends && last("end") > last("begin") { 0 } else { ARMORED });
    }
    if ends { return Some(0); }
    // It may only speak of one, or have lost its dashes.
    if lower.contains("private key") && lower.contains("begin") { return Some(3); }
    (lower.contains("private key") && lower.contains("end")).then_some(0)
}

/// Codes sent to a person to prove who they are.
pub(crate) fn proves_identity(lower: &str) -> bool {
    let lower = ["status code", "exit code", "error code", "return code"].iter().fold(lower.to_string(), |text, what| text.replace(what, "status"));
    ["verification code", "one time code", "pairing code", "access code", "enter code", "your code", "auth code", "authorization code", "activation code", "code sent", "code is", "one-time", "passcode", "2fa", "two factor", "two-factor", "sms code", "login code", "sign-in code", "security code"]
        .iter().any(|words| lower.contains(words)) || lower.split(|character: char| !character.is_ascii_alphanumeric()).any(|word| word == "otp")
}
