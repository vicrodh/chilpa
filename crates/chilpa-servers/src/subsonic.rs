//! OpenSubsonic, and any server that speaks Subsonic: Navidrome, gonic,
//! LMS, Ampache, Funkwhale (ADR-017, CHD-0060 §1).
//!
//! What the research found and this follows:
//!
//! - **Signing in is chosen per server.** OpenSubsonic's API key is asked
//!   for when the server announces `apiKeyAuthentication`; Navidrome 0.64.2
//!   does not, and takes md5(password + salt), with a fresh salt on every
//!   request. A server that reads no token (Supysonic, an LDAP account) gets
//!   the password itself, hex-encoded, once it has refused the token, and
//!   only over https or inside the LAN.
//! - **No more is asked than the server speaks.** Airsonic-Advanced is at
//!   1.15.0 and refuses any client above it (30); every answer says the
//!   server's version, and it is kept and asked in.
//! - **`getScanStatus` is a courtesy.** koel and Funkwhale do not have it;
//!   such a server is synced without knowing whether it is reading.
//! - **The catalogue is walked by records**, `getAlbumList2` and `getAlbum`.
//!   An empty `search3` returns everything on Navidrome and gonic and not on
//!   LMS or Funkwhale, so it is not used.
//! - **Ids are opaque strings**, or numbers on Funkwhale. Navidrome's change
//!   when a file is retagged: the library takes that as one track gone and
//!   another arrived.
//! - **Errors come with HTTP 200**, as JSON even on a binary endpoint.
//! - **The original bytes are `stream?format=raw`.** Several servers
//!   convert per client or per user unless told not to.
//! - **Its playlists are their own module** (`playlists`).

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

use crate::model::{extension_of, image, Client, Credential, ExtensionStatus, Failure, Kind, Library, Page, Probe, Server, Stream, Track};
use crate::net::{Net, Reply, Request};
use crate::rating::{user_rating, RatingRead, Rated};
use crate::text::{artist_line, encode, id, number, random_hex, string, unix_time};

mod password;
pub mod playlists;

pub use password::{network_here, pins, server_removed, settings_changed, sign_in_dropped, Attempt};

/// The protocol version asked for. Every server studied answers 1.15 or
/// 1.16, and a client may not ask for more than the server has: one that
/// says it has less is asked in its own (`asked`).
const VERSION: &str = "1.16.1";

/// Records per page: the most `getAlbumList2` gives.
const RECORDS: usize = 500;

/// The credential's part of a request's address on the server at `address`,
/// or why it is held back.
fn credentials(key: &Credential, address: &str) -> Result<String, Failure> {
    Ok(match key {
        Credential::Password { user, password, legacy: false } => {
            let salt = random_hex(12);
            let token = format!("{:x}", Md5::digest(format!("{password}{salt}").as_bytes()));
            format!("u={}&t={token}&s={salt}", encode(user))
        }
        // The form before the token: the hex hides nothing, so only a
        // server that takes no token gets it (`password_ping`), and never
        // at an address anyone on the way can read, whatever kept it. No
        // request is built, so none is made, and the reason is said.
        Credential::Password { legacy: true, .. } if crate::plain_and_outside(address) => return Err(password_held_back()),
        Credential::Password { user, password, legacy: true } => {
            let hex: String = password.bytes().map(|byte| format!("{byte:02x}")).collect();
            format!("u={}&p=enc:{hex}", encode(user))
        }
        Credential::ApiKey { key } => format!("apiKey={}", encode(key)),
        _ => String::new(),
    })
}

/// A request's address on a server, in the protocol version it said it
/// speaks (`Details::protocol_version`), or why its credential is held
/// back (`password_held_back`, `password::hold`). A password held to a
/// network goes only to the address that network was read for
/// (`password::pins`).
pub(crate) fn url(server: &Server, endpoint: &str, key: Option<&Credential>, extra: &str) -> Result<String, Failure> {
    if let Some(key) = key {
        password::hold(server, key)?;
    }
    url_at(&server.address, &server.details.protocol_version, endpoint, key, extra)
}

/// Plain http, which anyone on the network can read.
fn plain(address: &str) -> bool {
    address.get(..7).is_some_and(|scheme| scheme.eq_ignore_ascii_case("http://"))
}

/// The same for the server at `address` before it is kept, when it said it
/// speaks `version` (empty: it has not said).
fn url_at(address: &str, version: &str, endpoint: &str, key: Option<&Credential>, extra: &str) -> Result<String, Failure> {
    let auth = match key {
        Some(key) => credentials(key, address)?,
        None => String::new(),
    };
    let auth = if auth.is_empty() { auth } else { format!("{auth}&") };
    Ok(format!("{address}/rest/{endpoint}.view?{auth}v={}&c={}&f=json{extra}", asked(version), Client::PRODUCT))
}

/// A protocol version as numbers: "1.15" is "1.15.0".
fn numbers(version: &str) -> Option<(u32, u32, u32)> {
    let mut parts = version.trim().split('.').map(|part| part.parse::<u32>().ok());
    let (major, minor) = (parts.next()??, parts.next()??);
    let patch = match parts.next() {
        Some(patch) => patch?,
        None => 0,
    };
    parts.next().is_none().then_some((major, minor, patch))
}

/// The version an answer says the server speaks, written so it can go in an
/// address. Empty when it says none that reads as one.
fn spoken(response: &Value) -> String {
    response.get("version").and_then(Value::as_str).and_then(numbers).map(|(major, minor, patch)| format!("{major}.{minor}.{patch}")).unwrap_or_default()
}

/// The version a server that said `said` is asked in: ours, or its own when
/// it is an older 1.x. Nothing said, or nothing readable, is ours.
fn asked(said: &str) -> String {
    match (numbers(said), numbers(VERSION)) {
        (Some(theirs), Some(ours)) if theirs.0 == ours.0 && theirs < ours => format!("{}.{}.{}", theirs.0, theirs.1, theirs.2),
        _ => VERSION.to_string(),
    }
}

/// The error code of an answer that failed; `None` for one that did not.
fn failed_with(response: &Value) -> Option<i64> {
    if response.get("status").and_then(Value::as_str) != Some("failed") {
        return None;
    }
    response.get("error").and_then(|error| error.get("code")).and_then(Value::as_i64)
}

/// The server's own version, when it refused the one asked of a server that
/// said `said` as newer than it speaks (30) and said an older one. Some
/// check the version before anything else, credentials included.
fn older(response: &Value, said: &str) -> Option<String> {
    let theirs = spoken(response);
    (failed_with(response) == Some(30) && numbers(&asked(&theirs)) < numbers(&asked(said))).then_some(theirs)
}

/// Sends one request and returns what is inside `subsonic-response`, or why
/// not.
fn ask(net: &dyn Net, url: String) -> Result<Value, Failure> {
    send(net, Request::get(url, Vec::new()), error_of)
}

/// The same for any request, with what each error code means for it.
pub(crate) fn send(net: &dyn Net, request: Request, error: fn(&Value) -> Failure) -> Result<Value, Failure> {
    let reply = net.send(&request).map_err(Failure::Unreachable)?;
    answer(&reply, error)
}

/// What is inside one reply's `subsonic-response`, or why not.
pub(crate) fn answer(reply: &Reply, error: fn(&Value) -> Failure) -> Result<Value, Failure> {
    verdict(envelope(reply)?, reply.status, error)
}

/// One reply's `subsonic-response` as it came, ok or failed, or why there is
/// none.
fn envelope(reply: &Reply) -> Result<Value, Failure> {
    if (300..400).contains(&reply.status) {
        return Err(Failure::moved(reply.headers.get("location").map(String::as_str).unwrap_or("")));
    }
    match serde_json::from_slice::<Value>(&reply.body) {
        Ok(mut body) => body.get_mut("subsonic-response").map(Value::take).ok_or_else(|| not_subsonic(reply.status)),
        // Some errors come as XML even when JSON was asked for.
        Err(_) if reply.body.starts_with(b"<") => Ok(xml_error(&reply.body)),
        Err(_) if reply.status == 401 || reply.status == 403 => {
            Err(Failure::Refused(chilpa_i18n::t("the server did not accept the user or the password")))
        }
        Err(_) => Err(not_subsonic(reply.status)),
    }
}

/// What an answer carries when it is ok, or what its error means for the
/// request when it failed.
fn verdict(response: Value, status: u16, error: fn(&Value) -> Failure) -> Result<Value, Failure> {
    match response.get("status").and_then(Value::as_str) {
        Some("ok") => Ok(response),
        Some("failed") => Err(error(response.get("error").unwrap_or(&Value::Null))),
        _ => Err(not_subsonic(status)),
    }
}

fn not_subsonic(status: u16) -> Failure {
    Failure::Unexpected(chilpa_i18n::t_args("that address does not answer like a Subsonic server (HTTP {})", &[&status.to_string()]))
}

pub(crate) fn error_of(error: &Value) -> Failure {
    let code = error.get("code").and_then(Value::as_i64).unwrap_or(0);
    let message = string(error, "message").unwrap_or_default();
    match code {
        40 | 44 => Failure::Refused(chilpa_i18n::t("the server did not accept the user or the password")),
        41 | 42 => Failure::Refused(chilpa_i18n::t("the server does not accept this way of signing in")),
        50 => Failure::Refused(chilpa_i18n::t("this user may not do that on the server")),
        70 => Failure::Unexpected(chilpa_i18n::t("the server no longer has it")),
        _ => Failure::Unexpected(chilpa_i18n::t_args("the server said: {}", &[&message])),
    }
}

/// An XML answer, read as the failed JSON one would be: its error and the
/// version its root says.
fn xml_error(body: &[u8]) -> Value {
    let text = String::from_utf8_lossy(body);
    let code = text.split("code=\"").nth(1).and_then(|rest| rest.split('"').next()).and_then(|c| c.parse::<i64>().ok()).unwrap_or(0);
    // The root's, not the XML declaration's.
    let root = text.split("<subsonic-response").nth(1).and_then(|rest| rest.split('>').next()).unwrap_or("");
    let version = root.split("version=\"").nth(1).and_then(|rest| rest.split('"').next());
    serde_json::json!({ "status": "failed", "version": version, "error": { "code": code } })
}

/// What the server says of itself, before signing in.
pub fn probe(net: &dyn Net, address: &str) -> Result<Probe, Failure> {
    let Pong { response, version, .. } = ping_in(net, address, "", None, bare)?;
    let mut probe = Probe { product: product(&response), protocol_version: version.clone(), ..Probe::default() };
    // Public by the spec; gonic, Ampache and koel still ask for credentials,
    // and then it is read again after signing in.
    (probe.extension_status,probe.extension_versions) = advertisement(net,address,&version,None);
    probe.extensions = probe.extension_versions.keys().cloned().collect();
    let open_subsonic = response.get("openSubsonic").and_then(Value::as_bool) == Some(true);
    probe.api_key = takes_key(probe.extension_status, &probe.extension_versions, open_subsonic);
    Ok(probe)
}

/// The answer to a ping without credentials. A Subsonic server answers it
/// in JSON even when it refuses it; anything else is not one.
fn bare(reply: &Reply) -> Result<Value, Failure> {
    if (300..400).contains(&reply.status) {
        return Err(Failure::moved(reply.headers.get("location").map(String::as_str).unwrap_or("")));
    }
    let mut body: Value = serde_json::from_slice(&reply.body).map_err(|_| not_subsonic(reply.status))?;
    body.get_mut("subsonic-response").map(Value::take).ok_or_else(|| not_subsonic(reply.status))
}

/// Whether an API key may be tried, from what is read before signing in. A
/// list read decides, and a server without the list takes none. A list kept
/// for signed-in users says nothing yet: a server that says it is
/// OpenSubsonic is offered the key, and the ping with it decides at sign-in;
/// any other is refused it, as before.
fn takes_key(status: ExtensionStatus, versions: &BTreeMap<String, Vec<u32>>, open_subsonic: bool) -> bool {
    match status {
        ExtensionStatus::Known => versions.get("apiKeyAuthentication").is_some_and(|versions| versions.contains(&1)),
        ExtensionStatus::Refused | ExtensionStatus::Forbidden | ExtensionStatus::Unavailable => open_subsonic,
        ExtensionStatus::Unsupported | ExtensionStatus::Unknown => false,
    }
}

fn product(response: &Value) -> String {
    let kind = string(response, "type").unwrap_or_else(|| "Subsonic".into());
    let mut name = kind.clone();
    if let Some(first) = name.get(..1) {
        name.replace_range(..1, &first.to_uppercase());
    }
    match string(response, "serverVersion") {
        // "0.64.2 (10114574)": the build is noise to anyone reading it.
        Some(version) => format!("{name} {}", version.split(' ').next().unwrap_or(&version)),
        None => name,
    }
}

fn extensions(response: &Value) -> BTreeMap<String, Vec<u32>> {
    // The bounded advertisement belongs to one signed-in server session.
    let mut found = BTreeMap::<String, Vec<u32>>::new();
    for extension in response.get("openSubsonicExtensions").and_then(Value::as_array).into_iter().flatten().take(128) {
        let Some(name) = string(extension, "name").filter(|name| !name.is_empty() && name.len() <= 128) else { continue };
        let versions = found.entry(name).or_default();
        for version in extension.get("versions").and_then(Value::as_array).into_iter().flatten().take(16) {
            if let Some(version) = version.as_u64().and_then(|version| u32::try_from(version).ok()).filter(|version| *version > 0) {
                if versions.len() < 16 && !versions.contains(&version) { versions.push(version); }
            }
        }
        versions.sort_unstable();
    }
    found
}

/// What the server announces now, asked with the account's key: each sync
/// asks again, so a server added before the versions were kept, or one
/// updated since, is known by its next. The same answer says what it is and
/// its version; without both, nothing is said of either.
pub fn announcement(net: &dyn Net, server: &Server, key: &Credential) -> (ExtensionStatus, BTreeMap<String, Vec<u32>>, Option<String>) {
    if password::hold(server, key).is_err() {
        return (ExtensionStatus::Unavailable, BTreeMap::new(), None);
    }
    advertised(net, &server.address, &server.details.protocol_version, Some(key))
}

fn advertisement(net: &dyn Net, address: &str, version: &str, key: Option<&Credential>) -> (ExtensionStatus,BTreeMap<String,Vec<u32>>) {
    let (status, versions, _) = advertised(net, address, version, key);
    (status, versions)
}

fn advertised(net: &dyn Net, address: &str, version: &str, key: Option<&Credential>) -> (ExtensionStatus,BTreeMap<String,Vec<u32>>,Option<String>) {
    let empty = |status| (status,BTreeMap::new(),None);
    // A key held back is not one the server refused: nothing is asked.
    let Ok(whole) = url_at(address,version,"getOpenSubsonicExtensions",key,"") else { return empty(ExtensionStatus::Unavailable) };
    let Ok(reply) = net.send(&Request::get(whole,Vec::new())) else { return empty(ExtensionStatus::Unavailable) };
    match reply.status {
        404 | 501 => return empty(ExtensionStatus::Unsupported),
        401 => return empty(ExtensionStatus::Refused),
        403 => return empty(ExtensionStatus::Forbidden),
        200..=299 => {},
        _ => return empty(ExtensionStatus::Unavailable),
    }
    let Ok(body) = serde_json::from_slice::<Value>(&reply.body) else { return empty(ExtensionStatus::Unavailable) };
    let Some(response) = body.get("subsonic-response") else { return empty(ExtensionStatus::Unavailable) };
    let named = (string(response, "type").is_some() && string(response, "serverVersion").is_some()).then(|| product(response));
    if response["status"] == "failed" {
        return (match response["error"]["code"].as_u64() {
            Some(20 | 30 | 70) => ExtensionStatus::Unsupported,
            Some(40..=44) => ExtensionStatus::Refused,
            Some(50) => ExtensionStatus::Forbidden,
            _ => ExtensionStatus::Unavailable,
        }, BTreeMap::new(), named);
    }
    if response["status"] != "ok" || !response["openSubsonicExtensions"].is_array() {
        return empty(ExtensionStatus::Unavailable);
    }
    (ExtensionStatus::Known,extensions(response),named)
}

/// What signing in gives: the credential to seal, who it is, and what the
/// server is.
pub struct SignedIn {
    pub key: Credential,
    pub account: String,
    pub identity: String,
    pub product: String,
    pub extensions: Vec<String>,
    pub extension_versions: BTreeMap<String, Vec<u32>>,
    pub extension_status: ExtensionStatus,
    /// The protocol version it said it speaks (`Details::protocol_version`).
    pub protocol_version: String,
    /// The password itself was taken over plain http, held to networks:
    /// the network it was signed in to from (`network_mark`), `None` when
    /// it cannot be read, or is not read on this system, or the switch is
    /// off.
    pub network: Option<String>,
}

/// Whether a sign-in may send the password itself, which the server reads
/// back as it is, when the token is not read (`password_ping`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Itself {
    /// Not yet: over plain http the sign-in stops and the user is asked
    /// (`SignIn::TakesThePasswordItself`). Over https it goes.
    Ask,
    /// Never on its own: a server kept with a token, which an impostor could
    /// answer as one that does not read it.
    Never,
    /// The user said so: it goes, held to `networks` unless `any`
    /// (`Details::password_networks`, `Details::password_any_network`), for
    /// as long as its setup does not let go of `attempt`.
    Send { networks: Vec<String>, any: bool, attempt: Attempt },
}

/// How a sign-in went.
pub enum SignIn {
    Signed(SignedIn),
    /// The server reads only the password itself, and nothing but the
    /// token was sent: the user is asked first (`Itself::Send`).
    TakesThePasswordItself,
}

/// Signs in with a password, or with an API key when `api_key` says the
/// secret is one. With a key, `user` names the account only when the server
/// cannot (`key_owner`); it is never sent. `version` is what the probe of
/// the address read (`Probe::protocol_version`), empty when it read none.
pub fn sign_in(net: &dyn Net, address: &str, version: &str, user: &str, secret: &str, api_key: bool, itself: Itself) -> Result<SignIn, Failure> {
    // With the switch off no network is kept: it goes on any.
    let held_to_networks = matches!(itself, Itself::Send { any: false, .. });
    let (key, pong) = if api_key {
        let key = Credential::ApiKey { key: secret.to_string() };
        let pong = ping_in(net, address, version, Some(&key), envelope)?;
        (key, pong)
    } else {
        match password_ping(net, address, version, user.trim(), secret, itself)? {
            Some(found) => found,
            None => return Ok(SignIn::TakesThePasswordItself),
        }
    };
    let refusal: fn(&Value) -> Failure = if api_key { key_error } else { error_of };
    let version = pong.version;
    let pong = verdict(pong.response, pong.status, refusal)?;
    let account = if api_key { key_owner(net, address, &version, &key, user)? } else { user.trim().to_string() };
    let (extension_status,extension_versions) = advertisement(net,address,&version,Some(&key));
    let extensions = extension_versions.keys().cloned().collect();
    // No server id in the protocol: the address and the user stand for it.
    let identity = format!("{}|{}", address.to_lowercase(), account.to_lowercase());
    let itself = matches!(key, Credential::Password { legacy: true, .. }) && plain(address);
    let network = if itself && held_to_networks { password::network_of(address) } else { None };
    Ok(SignIn::Signed(SignedIn { key, account, identity, product: product(&pong), extensions, extension_versions, extension_status, protocol_version: version, network }))
}

/// A ping as the server answered it, ok or failed, and the version it said
/// it speaks (empty when it never said).
struct Pong {
    response: Value,
    status: u16,
    version: String,
}

/// A ping with `key`, read by `read`, asked in what the server said before
/// (`version`), and once more in its own when it refuses the one asked as
/// newer (`older`).
fn ping_in(net: &dyn Net, address: &str, version: &str, key: Option<&Credential>, read: fn(&Reply) -> Result<Value, Failure>) -> Result<Pong, Failure> {
    let ping = |version: &str| -> Result<Pong, Failure> {
        let reply = net.send(&Request::get(url_at(address, version, "ping", key, "")?, Vec::new())).map_err(Failure::Unreachable)?;
        let response = read(&reply)?;
        let said = spoken(&response);
        Ok(Pong { version: if said.is_empty() { version.to_string() } else { said }, status: reply.status, response })
    };
    let first = ping(version)?;
    match older(&first.response, version) {
        Some(theirs) => ping(&theirs),
        None => Ok(first),
    }
}

/// Signs in with a password as a salted token. A server that may not read
/// the token takes the password itself, which the spec tells a client to
/// try: one that says it does not take it (41 for an account it checks
/// elsewhere, such as LDAP; 42), one that misses the `p` it reads instead
/// (10), and one that calls it wrong (40) without saying it is
/// OpenSubsonic, as Airsonic-Advanced does for an LDAP account. An
/// OpenSubsonic server's 40 is a mistyped password, which is not sent
/// again, and so is any 40 to a server kept with a token. Any of these
/// answers can come from whoever answers at the address, so the password
/// itself is sent only as `itself` says; `None` when it was not. It can be read back by anyone on the way, so it goes
/// only over https or inside the LAN (`plain_and_outside`), and there to the
/// address the networks it is held to were read for (`password::hold_at`).
/// If the password is refused too, its own refusal is said, unless the
/// server takes neither form; a server that stopped answering says that.
fn password_ping(net: &dyn Net, address: &str, version: &str, user: &str, password: &str, itself: Itself) -> Result<Option<(Credential, Pong)>, Failure> {
    let form = |legacy| Credential::Password { user: user.to_string(), password: password.to_string(), legacy };
    let (first, asked) = match &itself {
        // Sent with the token already, and asked about: the token is not
        // sent again.
        Itself::Send { networks, any, attempt } => {
            if crate::plain_and_outside(address) {
                return Err(password_held_back());
            }
            password::hold_at(address, user, *any, networks, attempt)?;
            (None, version.to_string())
        }
        Itself::Ask | Itself::Never => {
            let first = ping_in(net, address, version, Some(&form(false)), envelope)?;
            let token = failed_with(&first.response);
            let open = first.response.get("openSubsonic").and_then(Value::as_bool) == Some(true);
            // Kept with a token, a 40 is a mistyped password like any other.
            let checked_elsewhere = token == Some(40) && !open && itself != Itself::Never;
            if !(matches!(token, Some(10 | 41 | 42)) || checked_elsewhere) {
                return Ok(Some((form(false), first)));
            }
            if crate::plain_and_outside(address) {
                return Err(if token == Some(40) {
                    Failure::Refused(chilpa_i18n::t("The server did not accept the user or the password. If it takes only the password itself, Chilpa sends that only over https or inside your home network."))
                } else {
                    password_held_back()
                });
            }
            if itself == Itself::Never || plain(address) {
                return Ok(None);
            }
            let asked = first.version.clone();
            (Some(first), asked)
        }
    };
    match (ping_in(net, address, &asked, Some(&form(true)), envelope), first) {
        (Ok(second), _) if !matches!(failed_with(&second.response), Some(10 | 41 | 42)) => Ok(Some((form(true), second))),
        (Err(unreachable @ Failure::Unreachable(_)), _) => Err(unreachable),
        (_, Some(first)) => Ok(Some((form(false), first))),
        (Ok(second), None) => Ok(Some((form(true), second))),
        (Err(other), None) => Err(other),
    }
}

/// Why a server that takes only the password itself is not signed in to:
/// its address is one anyone on the way can read (`plain_and_outside`).
pub fn password_held_back() -> Failure {
    Failure::Refused(chilpa_i18n::t("This server takes only the password itself, and Chilpa sends it only over https or inside your home network."))
}

/// What an error code means for a request signed with an API key: the
/// refusal is the key's, never a password's. 10, 41 and 42 are a server
/// that does not read a key at all.
fn key_error(error: &Value) -> Failure {
    match error.get("code").and_then(Value::as_i64) {
        Some(10 | 41 | 42) => Failure::Refused(chilpa_i18n::t("This server does not take an API key. Go back and sign in with your user and password.")),
        Some(40 | 44) => Failure::Refused(chilpa_i18n::t("the server did not accept this API key")),
        _ => error_of(error),
    }
}

/// Whose an API key is. A key does not say; `tokenInfo` does, and its name
/// wins. A server without it (no such endpoint, or `token_error`'s `Gone`)
/// takes the user typed with the key; any other error stops the sign-in.
/// Without a name, the account would be empty, and it is what keeps two
/// servers and their offline copies apart.
fn key_owner(net: &dyn Net, address: &str, version: &str, key: &Credential, typed: &str) -> Result<String, Failure> {
    let typed = typed.trim();
    let reply = net.send(&Request::get(url_at(address, version, "tokenInfo", Some(key), "")?, Vec::new())).map_err(Failure::Unreachable)?;
    // No such endpoint, as `advertisement` reads one.
    let missing = matches!(reply.status, 404 | 501);
    let info = match answer(&reply, token_error) {
        Ok(info) => info,
        Err(failure) if missing || matches!(failure, Failure::Gone(_)) => {
            if typed.is_empty() {
                return Err(Failure::Unexpected(chilpa_i18n::t("This server cannot tell whose API key this is. Go back and type your user name with the key.")));
            }
            return Ok(typed.to_string());
        }
        Err(other) => return Err(other),
    };
    info.get("tokenInfo").and_then(|t| string(t, "username"))
        .filter(|name| !name.trim().is_empty() && name.len() <= 1024)
        .ok_or_else(|| Failure::Unexpected(chilpa_i18n::t("The server did not identify the account for this API key.")))
}

/// What an error code means for `tokenInfo`: 70, or a protocol older than
/// it (20, 30), is a server that cannot name a key's owner. Anything else is
/// refused like the ping.
fn token_error(error: &Value) -> Failure {
    match error.get("code").and_then(Value::as_i64) {
        Some(20 | 30 | 70) => Failure::Gone(chilpa_i18n::t("the server no longer has it")),
        _ => key_error(error),
    }
}

pub fn ping(net: &dyn Net, server: &Server, key: &Credential) -> Result<(), Failure> {
    ask(net, url(server, "ping", Some(key), "")?).map(|_| ())
}

pub fn libraries(net: &dyn Net, server: &Server, key: &Credential) -> Result<Vec<Library>, Failure> {
    let found = ask(net, url(server, "getMusicFolders", Some(key), "")?)?;
    let folders = found.get("musicFolders").and_then(|f| f.get("musicFolder")).and_then(Value::as_array).cloned().unwrap_or_default();
    Ok(folders
        .iter()
        .filter_map(|f| {
            let id = id(f, "id")?;
            let name = string(f, "name").unwrap_or_else(|| id.clone());
            Some(Library { id, name })
        })
        .collect())
}

#[derive(Serialize, Deserialize, Default)]
struct Cursor {
    /// Which of the chosen folders, when some were chosen.
    folder: usize,
    offset: usize,
}

pub fn page(net: &dyn Net, server: &Server, key: &Credential, cursor: Option<&str>) -> Result<Page, Failure> {
    let (cursor, counted): (Cursor, Option<u64>) = match cursor {
        Some(text) => (serde_json::from_str(text).map_err(|_| Failure::Unexpected(chilpa_i18n::t("the sync lost its place; start it again")))?, None),
        // A server that is reading its own library answers with half of
        // it. Waiting beats taking the other half for gone. One that cannot
        // say is counted now, and the census after the last page counts it
        // again (`Page::counted`).
        None => match scan(net, server, key)? {
            Scan::Reading => return Err(reading_its_library()),
            Scan::Idle => (Cursor::default(), None),
            Scan::Unknown => (Cursor::default(), Some(count(net, server, key)?.0)),
        },
    };
    let folder = server.libraries.get(cursor.folder).map(|f| format!("&musicFolderId={}", encode(f))).unwrap_or_default();
    let list = ask(net, url(server, "getAlbumList2", Some(key), &format!("&type=alphabeticalByName&size={RECORDS}&offset={}{folder}", cursor.offset))?)?;
    let records = list.get("albumList2").and_then(|l| l.get("album")).and_then(Value::as_array).cloned().unwrap_or_default();
    let mut tracks = Vec::new();
    let mut ratings = Vec::new();
    let mut partial = false;
    for record in &records {
        let Some(record_id) = id(record, "id") else {
            partial = true;
            continue;
        };
        let request = Request::get(url(server, "getAlbum", Some(key), &format!("&id={}", encode(&record_id)))?, Vec::new());
        let found = match send(net, request, record_error) {
            Ok(found) => found,
            // A record gone since it was listed (70) is left out and the
            // page is partial, so nothing is taken out. Anything else still
            // ends the sync.
            Err(Failure::Gone(_)) => {
                eprintln!("chilpa-servers: Subsonic record {record_id} left out of the sync: error 70");
                partial = true;
                continue;
            }
            Err(failure) => return Err(failure),
        };
        let Some(album) = found.get("album") else {
            partial = true;
            continue;
        };
        ratings.push(RatingRead { rated: Rated::Album, id: record_id.clone(), value: user_rating(album) });
        for song in album.get("song").and_then(Value::as_array).into_iter().flatten() {
            match track(song, album) {
                Some(track) => {
                    ratings.push(RatingRead { rated: Rated::Track, id: track.id.clone(), value: user_rating(song) });
                    tracks.push(track);
                }
                None => partial = true,
            }
        }
    }
    let next = if records.len() >= RECORDS {
        Some(Cursor { folder: cursor.folder, offset: cursor.offset + records.len() })
    } else if cursor.folder + 1 < server.libraries.len() {
        Some(Cursor { folder: cursor.folder + 1, offset: 0 })
    } else {
        None
    };
    Ok(Page { tracks, next: next.map(|c| serde_json::to_string(&c).unwrap_or_default()), total: None, scope: cursor.folder.to_string(), partial, skipped: 0, ratings, counted })
}

/// What `getScanStatus` says of the server's own library.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scan {
    Reading,
    Idle,
    /// It cannot say. Asking is a courtesy, and the sync goes on.
    Unknown,
}

/// Whether the server is reading its own library. A server without
/// `getScanStatus` (HTTP 404 or 501; koel answers 70) or that keeps it from
/// this user (50: Supysonic's is for admins) cannot say. Any other answer,
/// an error page in front of the server included, stops the sync as it
/// always did.
fn scan(net: &dyn Net, server: &Server, key: &Credential) -> Result<Scan, Failure> {
    let reply = net.send(&Request::get(url(server, "getScanStatus", Some(key), "")?, Vec::new())).map_err(Failure::Unreachable)?;
    let said: Option<Value> = serde_json::from_slice(&reply.body).ok();
    let cannot_say = said.as_ref().and_then(|body| body.get("subsonic-response")).and_then(failed_with);
    if matches!(reply.status, 404 | 501) || matches!(cannot_say, Some(50 | 70)) {
        return Ok(Scan::Unknown);
    }
    let status = answer(&reply, error_of)?;
    let reading = status.get("scanStatus").and_then(|s| s.get("scanning")).and_then(Value::as_bool) == Some(true);
    Ok(if reading { Scan::Reading } else { Scan::Idle })
}

/// Asks the server to read its own library again (`startScan`). A server
/// without it says so; one that keeps it for administrators says that.
pub(crate) fn rescan(net: &dyn Net, server: &Server, key: &Credential) -> Result<(), Failure> {
    let reply = net.send(&Request::get(url(server, "startScan", Some(key), "")?, Vec::new())).map_err(Failure::Unreachable)?;
    if matches!(reply.status, 404 | 501) {
        return Err(crate::rescan::not_taken());
    }
    answer(&reply, rescan_error).map(|_| ())
}

/// Whether the server reads its own library now; `None` when it cannot say.
pub(crate) fn scanning(net: &dyn Net, server: &Server, key: &Credential) -> Result<Option<bool>, Failure> {
    Ok(match scan(net, server, key)? {
        Scan::Reading => Some(true),
        Scan::Idle => Some(false),
        Scan::Unknown => None,
    })
}

/// 50 to `startScan` is this account, not the sign-in: the sync goes on as
/// before. 70 is a server without it (koel).
fn rescan_error(error: &Value) -> Failure {
    match error.get("code").and_then(Value::as_i64) {
        Some(50) => crate::rescan::administrators_only(),
        Some(70) => crate::rescan::not_taken(),
        _ => error_of(error),
    }
}

fn reading_its_library() -> Failure {
    Failure::Busy(chilpa_i18n::t("the server is reading its own library; sync again when it finishes"))
}

/// What an error code means for `getAlbum`: 70 is a record gone since it
/// was listed, which costs that record and not the sync (`page`).
fn record_error(error: &Value) -> Failure {
    match error.get("code").and_then(Value::as_i64) {
        Some(70) => Failure::Gone(chilpa_i18n::t("the server no longer has it")),
        _ => error_of(error),
    }
}

/// How many songs the chosen folders have now, from the record list alone.
///
/// Subsonic says no total, and paging records by offset can skip one when
/// the catalogue changes between pages. The sync compares this, asked after
/// the last page, with what it kept: fewer kept means nothing is taken out.
/// It is counted even when the server cannot say whether it is reading: a
/// count can only keep tracks in, and one too high says so and takes
/// nothing out. Such a server was counted before the first page too
/// (`Page::counted`), and this is the count after the last.
pub fn census(net: &dyn Net, server: &Server, key: &Credential) -> Result<u64, Failure> {
    if scan(net, server, key)? == Scan::Reading {
        return Err(reading_its_library());
    }
    let (songs, unsaid) = count(net, server, key)?;
    // Once a sync: the count is blind to a record that says no number.
    if unsaid > 0 {
        eprintln!("chilpa-servers: {unsaid} Subsonic records say no songCount; the count that keeps a sync from taking out what it missed does not see their tracks");
    }
    Ok(songs)
}

/// The songs the chosen folders' records say they hold, each record once,
/// and how many records said no number.
fn count(net: &dyn Net, server: &Server, key: &Credential) -> Result<(u64, usize), Failure> {
    let folders: Vec<String> = if server.libraries.is_empty() {
        vec![String::new()]
    } else {
        server.libraries.iter().map(|f| format!("&musicFolderId={}", encode(f))).collect()
    };
    let mut records = std::collections::HashSet::new();
    let (mut songs, mut unsaid) = (0, 0);
    for folder in folders {
        let mut offset = 0;
        loop {
            let list = ask(net, url(server, "getAlbumList2", Some(key), &format!("&type=alphabeticalByName&size={RECORDS}&offset={offset}{folder}"))?)?;
            let page = list.get("albumList2").and_then(|l| l.get("album")).and_then(Value::as_array).cloned().unwrap_or_default();
            for record in &page {
                if records.insert(id(record, "id").unwrap_or_default()) {
                    songs += number(record, "songCount").unwrap_or(0);
                    unsaid += usize::from(record.get("songCount").is_none_or(Value::is_null));
                }
            }
            if page.len() < RECORDS {
                break;
            }
            offset += page.len();
        }
    }
    Ok((songs, unsaid))
}

/// A song, read with the record it came in: the record says what the song
/// sometimes leaves out.
fn track(song: &Value, album: &Value) -> Option<Track> {
    let artists: Vec<String> = song.get("artists").and_then(Value::as_array).into_iter().flatten().filter_map(|a| string(a, "name")).collect();
    let artist = string(song, "displayArtist").or_else(|| string(song, "artist")).unwrap_or_else(|| artist_line(&artists));
    let genres: Vec<String> = match song.get("genres").and_then(Value::as_array) {
        Some(list) if !list.is_empty() => list.iter().filter_map(|g| string(g, "name")).collect(),
        _ => string(song, "genre").into_iter().collect(),
    };
    let bits = number(song, "bitDepth").map(|b| b as u8);
    Some(Track {
        id: id(song, "id")?,
        title: string(song, "title").unwrap_or_default(),
        album: string(song, "album").or_else(|| string(album, "name")).unwrap_or_default(),
        album_artist: string(song, "displayAlbumArtist")
            .or_else(|| string(album, "displayArtist"))
            .or_else(|| string(album, "artist"))
            .unwrap_or_else(|| artist.clone()),
        artist,
        artists,
        album_id: id(song, "albumId").or_else(|| id(album, "id")).unwrap_or_default(),
        cover: string(album, "coverArt").or_else(|| string(song, "coverArt")),
        disc: number(song, "discNumber").map(|n| n as u16),
        discs: None,
        number: number(song, "track").map(|n| n as u16),
        year: number(song, "year").or_else(|| number(album, "year")).map(|y| y as u32),
        genres,
        duration_ms: number(song, "duration").unwrap_or(0) * 1000,
        codec: codec(string(song, "suffix").as_deref(), bits),
        bits,
        rate: number(song, "samplingRate").map(|r| r as u32),
        channels: number(song, "channelCount").map(|c| c as u16),
        kbps: number(song, "bitRate").map(|b| b as u32),
        isrc: song.get("isrc").and_then(|v| match v {
            Value::Array(list) => list.iter().filter_map(Value::as_str).find(|s| !s.is_empty()).map(str::to_string),
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            _ => None,
        }),
        recording_mbid: string(song, "musicBrainzId"),
        revision: None,
        added_at: string(song, "created").as_deref().and_then(unix_time),
        complete: true,
        gain: replay_gain(song),
        folder: Vec::new(),
        credits: crate::model::Credits {
            composers: contributors(song).into_iter().filter(|(role, _)| role.eq_ignore_ascii_case("composer")).map(|(_, name)| name).collect(),
            roles: contributors(song),
            ..work_of(song)
        },
        explicit: advisory(song),
    })
}

/// OpenSubsonic's `explicitStatus`: "explicit", "clean", or an empty string
/// for a song whose tags say nothing.
fn advisory(song: &Value) -> Option<bool> {
    match string(song, "explicitStatus")?.as_str() {
        "explicit" => Some(true),
        "clean" => Some(false),
        _ => None,
    }
}

/// OpenSubsonic's `works` and `movements`. The library files a track under
/// one work: the first the server names.
fn work_of(song: &Value) -> crate::model::Credits {
    let first = |key: &str| song.get(key).and_then(Value::as_array).and_then(|list| list.iter().find(|entry| string(entry, "name").is_some()));
    let place = |entry: &Value, key: &str| number(entry, key).and_then(|n| u16::try_from(n).ok()).filter(|n| *n > 0);
    let (work, movement) = (first("works"), first("movements"));
    crate::model::Credits {
        work: work.and_then(|entry| string(entry, "name")),
        work_mbid: work.and_then(|entry| string(entry, "musicBrainzId")),
        movement: movement.and_then(|entry| string(entry, "name")),
        movement_number: movement.and_then(|entry| place(entry, "number")),
        movement_total: movement.and_then(|entry| place(entry, "count")),
        ..Default::default()
    }
}

/// OpenSubsonic's `contributors` as (role, name), each once. A performer's
/// part is its `subRole`: "Name (orchestra)" in a file's tags arrives as a
/// performer whose sub-role is the orchestra.
fn contributors(song: &Value) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for entry in song.get("contributors").and_then(Value::as_array).into_iter().flatten() {
        let Some(role) = string(entry, "role") else { continue };
        let role = if role.eq_ignore_ascii_case("performer") { string(entry, "subRole").unwrap_or(role) } else { role };
        let Some(name) = entry.get("artist").and_then(|artist| string(artist, "name")) else { continue };
        if !found.iter().any(|(held, known)| held.eq_ignore_ascii_case(&role) && known == &name) {
            found.push((role, name));
        }
    }
    found
}

/// OpenSubsonic's `replayGain`, as the file's tags carry it; empty when
/// they carry none. `baseGain` is Opus's output gain, which the decoder
/// applies on its own, and `fallbackGain` is a setting of the server's, not
/// something the track says: neither is read.
fn replay_gain(song: &Value) -> crate::model::ReplayGain {
    let said = song.get("replayGain");
    let number = |key: &str| said.and_then(|gain| gain.get(key)).and_then(Value::as_f64).map(|value| value as f32).filter(|value| value.is_finite());
    // A peak of exactly 0 is no music: a server that fills the object with
    // zeros for a song without tags. Its gain beside it is not believed.
    let gain = |key: &str, peak: &str| number(key).filter(|_| number(peak) != Some(0.0));
    let peak = |key: &str| number(key).filter(|peak| *peak > 0.0);
    crate::model::ReplayGain { track: gain("trackGain", "trackPeak"), track_peak: peak("trackPeak"), album: gain("albumGain", "albumPeak"), album_peak: peak("albumPeak") }
}

/// Subsonic says the file's suffix, not its codec. An `m4a` is ALAC when it
/// has a bit depth and AAC when it has none.
fn codec(suffix: Option<&str>, bits: Option<u8>) -> Option<String> {
    let suffix = suffix?.to_ascii_lowercase();
    Some(match suffix.as_str() {
        "m4a" | "mp4" | "m4b" => if bits.is_some() { "alac" } else { "aac" }.to_string(),
        "ogg" | "oga" => "vorbis".to_string(),
        _ => suffix,
    })
}

/// A stream that sends the password itself is asked about again before
/// each of its windows (`password::pins`).
pub fn stream(server: &Server, key: &Credential, id: &str, codec: Option<&str>) -> Result<Stream, Failure> {
    Ok(Stream {
        url: url(server, "stream", Some(key), &format!("&id={}&format=raw", encode(id)))?,
        headers: Vec::new(),
        extension: codec.and_then(extension_of).map(str::to_string),
    })
}

pub fn cover(server: &Server, key: &Credential, cover: &str, size: u32) -> Result<Request, Failure> {
    Ok(image(url(server, "getCoverArt", Some(key), &format!("&id={}&size={size}", encode(cover)))?, Vec::new()))
}

/// A server of this kind with this address, as a request is built for it.
pub fn server(address: &str, client: Client, libraries: Vec<String>, extensions: Vec<String>) -> Server {
    Server { kind: Kind::Subsonic, address: address.to_string(), client, libraries, details: crate::Details { extensions, ..Default::default() } }
}

#[cfg(test)]
mod tests;
