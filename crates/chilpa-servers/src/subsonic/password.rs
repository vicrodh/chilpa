//! Where the password itself may go (`Credential::Password` `legacy`).
//!
//! Over https it goes anywhere, and over plain http outside the LAN
//! nowhere (`credentials`). Over plain http inside the LAN, with "Send the
//! password only on this network" on, it goes only on a network the server
//! was signed in to from (`Details::password_networks`), and only to the
//! address that network was read for: the request names that address, not
//! the server's name, so it cannot reach another. A stream asks again
//! before each of its windows (`holds_back`): the network can change
//! between two.

use std::net::SocketAddrV4;
use std::sync::{Mutex, PoisonError};

use crate::model::{Credential, Failure, Server};
use crate::network_mark::{self, Mark};
use crate::text::encode;

/// The address a request with `key` to `server` must go to, when the
/// password itself goes and is held to a network; `None` when it is not
/// held; or why it may not go.
pub(super) fn pinned(server: &Server, key: &Credential) -> Result<Option<SocketAddrV4>, Failure> {
    let held = matches!(key, Credential::Password { legacy: true, .. }) && !server.details.password_any_network;
    if !held || !super::plain(&server.address) || crate::plain_and_outside(&server.address) {
        return Ok(None);
    }
    // Where the tables cannot be read, the password is held back. Letting it
    // go there as with the switch off is this line returning `Ok(None)`.
    if !network_mark::readable_here() {
        return Err(why(Mark::Unreadable));
    }
    let (to, network) = network_mark::locate(&server.address).map_err(why)?;
    // A name of the LAN that now points outside it is outside it.
    if crate::plain_and_outside(&format!("http://{to}")) {
        return Err(super::password_held_back());
    }
    if !server.details.password_networks.contains(&network) {
        return Err(why(Mark::Read(network)));
    }
    named(&server.address, to);
    Ok(Some(to))
}

/// The network a sign-in that took the password itself took it on, when it
/// can be told.
pub(super) fn network_of(address: &str) -> Option<String> {
    let readable = network_mark::readable_here() && super::plain(address);
    readable.then(|| network_mark::locate(address).ok()).flatten().map(|(_, network)| network)
}

/// `address` with its host and port replaced by `to`, its path kept.
pub(super) fn at(address: &str, to: SocketAddrV4) -> String {
    let (scheme, rest) = address.split_once("://").unwrap_or(("http", address));
    let path = rest.find(['/', '?', '#']).map_or("", |start| &rest[start..]);
    format!("{scheme}://{to}{path}")
}

/// Why the password itself does not go, as the window says it. Only a
/// network that was read and is another one asks for a new sign-in; a
/// server that does not answer is said as such.
fn why(mark: Mark) -> Failure {
    match mark {
        Mark::Read(_) => Failure::Refused(chilpa_i18n::t("This server takes the password itself, and Chilpa sends it only on the networks where you signed in. If this is your network, sign in again from it to add it.")),
        Mark::Tunnel => Failure::Refused(chilpa_i18n::t("This server takes the password itself, and the way to it goes through a VPN, so Chilpa cannot tell which network it reaches and did not send it. If you trust that way, turn off “Send the password only on this network” for this server.")),
        Mark::NoIpv4 => Failure::Refused(chilpa_i18n::t("This server takes the password itself, and its name has no IPv4 address, the only kind whose network Chilpa can tell, so it did not send it. If you trust this network, turn off “Send the password only on this network” for this server.")),
        Mark::Unanswered => Failure::Unreachable(chilpa_i18n::t("the server could not be reached")),
        Mark::Unreadable => Failure::Refused(chilpa_i18n::t("This server takes the password itself, and Chilpa cannot tell which network this computer is on, so it did not send it. If you trust this network, turn off “Send the password only on this network” for this server.")),
    }
}

/// The server's own name for each address a request was held to, for its
/// `Host` header: the address, and the name. A name forgotten only costs a
/// server behind a proxy that tells its sites apart by name.
static NAMES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
const NAMED: usize = 32;

fn authority(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    Some(rest.split(['/', '?', '#']).next()?.to_ascii_lowercase())
}

fn named(address: &str, to: SocketAddrV4) {
    let (Some(name), pinned) = (authority(address), to.to_string()) else { return };
    if name == pinned {
        return;
    }
    let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    names.retain(|(known, _)| *known != pinned);
    if names.len() >= NAMED {
        names.remove(0);
    }
    names.push((pinned, name));
}

/// The `Host` a request to `url` names, when its address stands for a
/// server's name (`pinned`).
pub fn host_for(url: &str) -> Option<String> {
    let pinned = authority(url)?;
    let names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    names.iter().find(|(known, _)| *known == pinned).map(|(_, name)| name.clone())
}

/// A stream held to its networks: the address its requests go to, the user
/// as its address writes it, and the networks the password may go on.
struct Held {
    pinned: String,
    user: String,
    networks: Vec<String>,
}

/// Every stream held to a network, one per address and user. None is
/// forgotten, so a stream paused for hours is still asked about; past
/// `HELD` no stream is made.
static STREAMS: Mutex<Vec<Held>> = Mutex::new(Vec::new());
const HELD: usize = 256;

/// Holds a stream of `server` at `to` to the networks it was signed in
/// from, and gives the headers its requests take.
pub(super) fn hold(server: &Server, key: &Credential, to: SocketAddrV4) -> Result<Vec<(String, String)>, Failure> {
    let Credential::Password { user, .. } = key else { return Ok(Vec::new()) };
    let (pinned, user) = (to.to_string(), encode(user));
    let networks = server.details.password_networks.clone();
    {
        let mut held = STREAMS.lock().unwrap_or_else(PoisonError::into_inner);
        match held.iter().position(|known| known.pinned == pinned && known.user == user) {
            Some(at) => held[at].networks = networks,
            None if held.len() < HELD => held.push(Held { pinned: pinned.clone(), user, networks }),
            None => return Err(why(Mark::Unreadable)),
        }
    }
    Ok(host_for(&format!("http://{pinned}")).map(|name| vec![("Host".to_string(), name)]).unwrap_or_default())
}

/// Lets go of the streams of `server` at its own address once its password
/// is no longer held to a network, as when the switch was turned off.
pub(super) fn release(server: &Server, key: &Credential) {
    let Credential::Password { user, legacy: true, .. } = key else { return };
    let Some((host, port)) = network_mark::host_and_port(&server.address) else { return };
    let Ok(host) = host.parse::<std::net::Ipv4Addr>() else { return };
    let (pinned, user) = (SocketAddrV4::new(host, port).to_string(), encode(user));
    STREAMS.lock().unwrap_or_else(PoisonError::into_inner).retain(|known| known.pinned != pinned || known.user != user);
}

/// The value of the first pair of `query` that starts with `name`.
fn param<'q>(query: &'q str, name: &str) -> Option<&'q str> {
    query.split('&').find_map(|pair| pair.strip_prefix(name))
}

/// Why a request about to go to `uri` must not: a stream's that carries
/// the password itself, held to networks that the one it would leave on
/// now is not. Asked before every request the program makes, so any other
/// is let through at the first look.
pub fn holds_back(uri: &str) -> Option<Failure> {
    let (path, query) = uri.split_once('?')?;
    if !path.ends_with("/rest/stream.view") {
        return None;
    }
    param(query, "p=enc:")?;
    let (pinned, user) = (authority(path)?, param(query, "u=")?);
    let networks = {
        let held = STREAMS.lock().unwrap_or_else(PoisonError::into_inner);
        held.iter().find(|known| known.pinned == pinned && known.user == user)?.networks.clone()
    };
    match network_mark::of(pinned.parse().ok()?) {
        Mark::Read(network) if networks.contains(&network) => None,
        other => Some(why(other)),
    }
}
