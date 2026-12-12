//! Where the password itself may go (`Credential::Password` `legacy`).
//!
//! Over https it goes anywhere, and over plain http outside the LAN
//! nowhere (`credentials`). Over plain http inside the LAN, each server and
//! user it goes to is held (`Hold`): with "Send the password only on this
//! network" on, only on a network the server was signed in to from
//! (`Details::password_networks`), and only to the address that network was
//! read for. The program asks before every request it sends (`holds_back`)
//! and before every connection it opens (`pins`), so a stream asks again
//! before each of its windows, with the server's settings as they are then
//! (`settings_changed`). A request that carries the password itself over
//! plain http, and that nothing holds, does not go.

use std::net::SocketAddr;
use std::sync::{Mutex, PoisonError};

use crate::model::{Credential, Details, Failure, Server};
use crate::network_mark::{self, Mark};
use crate::text::encode;

/// One server's address and user the password itself goes to.
struct Hold {
    /// The server's address, its scheme and host in lower case.
    base: String,
    /// The user, as a request's address writes it.
    user: String,
    /// The switch is off: it goes on any network in the LAN.
    any: bool,
    networks: Vec<String>,
    /// Where its requests go while it is held to networks.
    to: Option<SocketAddr>,
}

/// Every server and user held, none forgotten, so a stream paused for hours
/// is still asked about. Past `HELD`, none more is held, and its password
/// does not go.
static HOLDS: Mutex<Vec<Hold>> = Mutex::new(Vec::new());
const HELD: usize = 256;

/// Holds the requests with `key` to `server` to where its settings let the
/// password itself go now, or says why it may not go.
pub(super) fn hold(server: &Server, key: &Credential) -> Result<(), Failure> {
    let Credential::Password { user, legacy: true, .. } = key else { return Ok(()) };
    hold_at(&server.address, user, server.details.password_any_network, &server.details.password_networks)
}

/// The same for a sign-in, before the server is kept.
pub(super) fn hold_at(address: &str, user: &str, any: bool, networks: &[String]) -> Result<(), Failure> {
    if !super::plain(address) || crate::plain_and_outside(address) {
        return Ok(());
    }
    let (base, user) = (base_of(address), encode(user));
    let kept = {
        let holds = HOLDS.lock().unwrap_or_else(PoisonError::into_inner);
        holds.iter().find(|hold| hold.base == base && hold.user == user).and_then(|hold| hold.to)
    };
    let to = if any { None } else { Some(pinned(&base, kept, networks)?) };
    let mut holds = HOLDS.lock().unwrap_or_else(PoisonError::into_inner);
    let networks = networks.to_vec();
    match holds.iter().position(|hold| hold.base == base && hold.user == user) {
        Some(at) => {
            let hold = &mut holds[at];
            (hold.any, hold.networks) = (any, networks);
            hold.to = to.or(hold.to);
        }
        None if holds.len() < HELD => holds.push(Hold { base, user, any, networks, to }),
        None => return Err(super::password_held_back()),
    }
    Ok(())
}

/// The address a password held to `networks` goes to: the one it went to,
/// while its network is still one of them, or the first of the server's
/// addresses whose network reads.
fn pinned(address: &str, kept: Option<SocketAddr>, networks: &[String]) -> Result<SocketAddr, Failure> {
    // Where the tables cannot be read, the password is held back. Letting it
    // go there as with the switch off is this line returning `Ok` with the
    // address its name resolves to.
    if !network_mark::readable_here() {
        return Err(why(Mark::Unreadable));
    }
    if let Some(to) = kept.filter(|to| matches!(network_mark::of(*to), Mark::Read(network) if networks.contains(&network))) {
        return Ok(to);
    }
    let (to, network) = network_mark::locate(address).map_err(why)?;
    // A name of the LAN that now points outside it is outside it.
    if crate::plain_and_outside(&format!("http://{to}")) {
        return Err(super::password_held_back());
    }
    if !networks.contains(&network) {
        return Err(why(Mark::Read(network)));
    }
    Ok(to)
}

/// A server's settings were kept: what the requests of its `account` are
/// held to is what they say from the next request on, a stream already
/// playing included.
pub fn settings_changed(address: &str, account: &str, details: &Details) {
    let (base, user) = (base_of(address), encode(account));
    let mut holds = HOLDS.lock().unwrap_or_else(PoisonError::into_inner);
    for hold in holds.iter_mut().filter(|hold| hold.base == base && hold.user == user) {
        (hold.any, hold.networks) = (details.password_any_network, details.password_networks.clone());
    }
}

/// The network this computer reaches `address` on now, as a sign-in would
/// keep it, or why it cannot be told.
pub fn network_here(address: &str) -> Result<String, Failure> {
    if !network_mark::readable_here() {
        return Err(why(Mark::Unreadable));
    }
    network_mark::locate(address).map(|(_, network)| network).map_err(why)
}

/// The network a sign-in that took the password itself took it on, when it
/// can be told.
pub(super) fn network_of(address: &str) -> Option<String> {
    super::plain(address).then(|| network_here(address).ok()).flatten()
}

/// Why the password itself does not go, as the window says it. Only a
/// network that was read and is another one asks for a new sign-in; a
/// server that does not answer is said as such.
pub(super) fn why(mark: Mark) -> Failure {
    match mark {
        Mark::Read(_) => Failure::Refused(chilpa_i18n::t("This server takes the password itself, and Chilpa sends it only on the networks where you signed in. If this is your network, sign in again from it to add it.")),
        Mark::Tunnel => Failure::Refused(chilpa_i18n::t("This server takes the password itself, and the way to it goes through a VPN or a virtual network, so Chilpa cannot tell which network it reaches and did not send it. If you trust that way, turn off “Send the password only on this network” for this server; it then goes on every network.")),
        Mark::NoIpv4 => Failure::Refused(chilpa_i18n::t("This server takes the password itself, and its name has no IPv4 address, the only kind whose network Chilpa can tell, so it did not send it. If you trust this network, turn off “Send the password only on this network” for this server; it then goes on every network.")),
        Mark::Unanswered => Failure::Unreachable(chilpa_i18n::t("the server could not be reached")),
        Mark::Unreadable => Failure::Refused(chilpa_i18n::t("This server takes the password itself, and Chilpa cannot tell which network this computer is on, so it did not send it. If you trust this network, turn off “Send the password only on this network” for this server; it then goes on every network.")),
    }
}

/// `address` with its scheme and host in lower case and no slash at the
/// end: a request's address starts with it.
fn base_of(address: &str) -> String {
    let (scheme, rest) = address.split_once("://").unwrap_or(("", address));
    let (authority, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
    format!("{}://{}{}", scheme.to_ascii_lowercase(), authority.to_ascii_lowercase(), path.trim_end_matches('/'))
}

/// The value of the first pair of `query` that starts with `name`.
fn param<'q>(query: &'q str, name: &str) -> Option<&'q str> {
    query.split('&').find_map(|pair| pair.strip_prefix(name))
}

/// Where a request to `uri` may go: as its name resolves, only to one
/// address, or not at all.
enum Verdict {
    Go,
    To(SocketAddr),
    Held(Failure),
}

fn verdict(uri: &str) -> Verdict {
    let Some((path, query)) = uri.split_once('?') else { return Verdict::Go };
    if param(query, "p=enc:").is_none() || !super::plain(uri) {
        return Verdict::Go;
    }
    if crate::plain_and_outside(uri) {
        return Verdict::Held(super::password_held_back());
    }
    let address = base_of(path);
    let found = param(query, "u=").and_then(|user| {
        let holds = HOLDS.lock().unwrap_or_else(PoisonError::into_inner);
        let hold = holds.iter().find(|hold| hold.user == user && address.starts_with(&format!("{}/rest/", hold.base)))?;
        Some((hold.base.clone(), hold.user.clone(), hold.any, hold.networks.clone(), hold.to))
    });
    // Nothing built this request to go there: it does not.
    let Some((base, user, any, networks, kept)) = found else { return Verdict::Held(super::password_held_back()) };
    if any {
        return Verdict::Go;
    }
    // Read again now, with the settings as they are now.
    match pinned(&base, kept, &networks) {
        Ok(to) => {
            if Some(to) != kept {
                let mut holds = HOLDS.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(hold) = holds.iter_mut().find(|hold| hold.base == base && hold.user == user) {
                    hold.to = Some(to);
                }
            }
            Verdict::To(to)
        }
        Err(why) => Verdict::Held(why),
    }
}

/// Why a request about to go to `uri` must not: one that carries the
/// password itself over plain http, held to networks that the one it would
/// leave on now is not, or held by nothing. Asked before every request the
/// program sends, so any other is let through at the first look.
pub fn holds_back(uri: &str) -> Option<Failure> {
    match verdict(uri) {
        Verdict::Held(why) => Some(why),
        Verdict::Go | Verdict::To(_) => None,
    }
}

/// The one address a new connection for a request to `uri` may go to: the
/// one its network was read for. `None` lets the name resolve.
pub fn pins(uri: &str) -> Result<Option<SocketAddr>, Failure> {
    match verdict(uri) {
        Verdict::Go => Ok(None),
        Verdict::To(to) => Ok(Some(to)),
        Verdict::Held(why) => Err(why),
    }
}
