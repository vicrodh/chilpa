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

/// What stands for `word` when it holds an address, a path, an identity or
/// a key. The word is what lies between two spaces.
pub(crate) fn hidden(word: &str) -> Option<&'static str> {
    // Most words are short and plain: nothing below is found in them.
    if word.len() < 8 && word.bytes().all(|byte| byte.is_ascii_alphanumeric()) { return None; }
    let lower = word.to_ascii_lowercase();
    if lower.contains("://") || lower.contains("www.") || lower.contains("data:") { return Some("[url]"); }
    if word.contains('@') { return Some("[identity]"); }
    if word.contains('\\') || (word.contains('/') && !protocol(word)) || word.starts_with('~') { return Some("[path]"); }
    if address(&lower) { return Some("[address]"); }
    let runs = || word.split(|character: char| !(character.is_ascii_alphanumeric() || "_-+.=%".contains(character)));
    if runs().flat_map(|run| run.split('=')).any(|run| run.len() >= 32 && !crate::plugins::is_plugin(run.trim_matches('.'))) { return Some("[identifier]"); }
    if word.split(|character: char| !character.is_ascii_alphanumeric()).any(key_like) { return Some("[identifier]"); }
    None
}

fn protocol(word: &str) -> bool {
    let word = word.trim_matches(|character: char| !character.is_ascii_alphanumeric());
    matches!(word, "HTTP/1.0" | "HTTP/1.1" | "HTTP/2" | "HTTP/3" | "n/a" | "N/A" | "I/O" | "i/o")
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
    "secret", "secrets", "auth", "authorization", "authentication", "bearer", "basic", "cookie", "cookies", "session", "sessions", "sid", "jwt", "credential",
    "credentials", "signature", "sig", "sign", "signed", "nonce", "otp", "pin", "csrf", "xsrf", "apikey", "seed", "private", "certificate",
    "challenge", "verifier", "assertion", "license", "licence", "salt", "hmac", "digest", "hash", "ticket", "grant"];
const PEOPLE: &[&str] = &["id", "ids", "uid", "uuid", "guid", "user", "users", "username", "userid", "usr", "account", "accounts", "login", "logon",
    "email", "mail", "emails", "nick", "nickname", "owner", "member", "subscriber", "customer", "client", "phone", "mobile", "birth", "birthday",
    "birthdate", "serial", "fullname", "firstname", "lastname", "surname", "person", "who"];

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

/// The first or last line of an armored key.
pub(crate) fn armor(line: &str) -> Option<bool> {
    let lower = line.to_ascii_lowercase();
    if lower.contains("-----begin") || (lower.contains("begin") && lower.contains("private key")) {
        // One line can hold it whole.
        return Some(!lower.contains("-----end"));
    }
    (lower.contains("-----end") || (lower.contains("end") && lower.contains("private key"))).then_some(false)
}

/// Codes sent to a person to prove who they are.
pub(crate) fn proves_identity(lower: &str) -> bool {
    ["verification code", "one time code", "one-time", "passcode", "2fa", "two factor", "two-factor", "sms code", "login code", "sign-in code", "security code", "otp"]
        .iter().any(|words| lower.contains(words))
}
