//! Where the password itself may go (`Credential::Password` `legacy`).
//!
//! Over https it goes anywhere, and over plain http outside the LAN
//! nowhere (`credentials`). Over plain http inside the LAN, each server and
//! user it goes to is held (`Hold`), and it goes only to the addresses
//! inside the LAN that the server's name has now. With "Send the password
//! only on this network" on, it goes only on a network the server was
//! signed in to from (`Details::password_networks`), and only to the
//! address that network was read for; where the network is not read, as on
//! macOS and Windows, it goes as with the switch off (`judge`), and the
//! switch is not offered. Every request the program sends is
//! asked about (`pins`), so a stream asks again before each of its
//! windows, with the server's settings as they are then
//! (`settings_changed`). A request that carries the password itself over
//! plain http, and that nothing holds, does not go. Only a server that has
//! not answered yet is a refusal that may pass (`Failure::Unreachable`);
//! every other is final.

use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::model::{Credential, Details, Failure, Server};
use crate::network_mark::{self, Look, Mark};
use crate::text::encode;

/// Where a server's password itself may go: on any network in the LAN, or
/// only on `networks`.
#[derive(Clone, Debug)]
struct Settings {
    any: bool,
    networks: Vec<String>,
}

impl Settings {
    fn of(details: &Details) -> Self {
        Self { any: details.password_any_network, networks: details.password_networks.clone() }
    }
}

/// A sign-in the user let the password itself go for (`Itself::Send`),
/// from when its setup sends it until the setup ends. Let go of
/// (`sign_in_dropped`) before its thread gets to the server, it holds
/// nothing there.
#[derive(Clone, Debug, Default)]
pub struct Attempt {
    let_go: Arc<AtomicBool>,
    /// The settings the server is kept with, when this signs in again to a
    /// server kept at the same address and user: dropped, the sign-in
    /// leaves it held as them, a track of it playing meanwhile included.
    kept: Option<Settings>,
}

impl Attempt {
    /// A sign-in to a server kept with `kept`, at the address and user the
    /// sign-in goes to, or to one that is not kept.
    pub fn new(kept: Option<&Details>) -> Self {
        Self { let_go: Arc::default(), kept: kept.map(Settings::of) }
    }
}

/// One attempt is one sign-in, whatever it says.
impl PartialEq for Attempt {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.let_go, &other.let_go)
    }
}

impl Eq for Attempt {}

/// One server's address and user the password itself goes to.
struct Hold {
    /// The server's address, its scheme and host in lower case.
    base: String,
    /// The user, as a request's address writes it.
    user: String,
    settings: Settings,
    /// Where its requests go while it is held to networks: the address its
    /// network was read for, or this machine's.
    to: Vec<SocketAddr>,
    /// A sign-in not kept yet set `settings`: what to put back if it is
    /// dropped (`sign_in_dropped`), `None` when nothing held the server and
    /// it is not kept.
    trial: Option<Option<Settings>>,
}

/// Every server and user held, so a stream paused for hours is still asked
/// about. A server removed lets go of its own (`server_removed`); past
/// `HELD`, the oldest goes.
static HOLDS: Mutex<Vec<Hold>> = Mutex::new(Vec::new());
const HELD: usize = 256;

fn holds() -> MutexGuard<'static, Vec<Hold>> {
    HOLDS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn insert(holds: &mut Vec<Hold>, hold: Hold) {
    if holds.len() >= HELD {
        holds.remove(0);
    }
    holds.push(hold);
}

/// Plain http inside the LAN: the only place a hold decides.
fn held_here(address: &str) -> bool {
    super::plain(address) && !crate::plain_and_outside(address)
}

/// Before a request with `key` to `server` is built: the server is held
/// with the settings kept for it, unless it is held already, and the
/// request is judged as it would go now. A final refusal is said here,
/// before anything is built; a server that has not answered yet is asked
/// about again when the request goes, and a window again after that.
pub(super) fn hold(server: &Server, key: &Credential) -> Result<(), Failure> {
    let Credential::Password { user, legacy: true, .. } = key else { return Ok(()) };
    if !held_here(&server.address) {
        return Ok(());
    }
    let (base, user) = (base_of(&server.address), encode(user));
    {
        let mut holds = holds();
        if !holds.iter().any(|hold| hold.base == base && hold.user == user) {
            let hold = Hold { base: base.clone(), user: user.clone(), settings: Settings::of(&server.details), to: Vec::new(), trial: None };
            insert(&mut holds, hold);
        }
    }
    final_only(judge(&base, &user))
}

/// Only a final refusal: one that may pass is asked about again when the
/// request goes.
fn final_only(judged: Result<Vec<SocketAddr>, Failure>) -> Result<(), Failure> {
    match judged {
        Ok(_) | Err(Failure::Unreachable(_)) => Ok(()),
        Err(why) => Err(why),
    }
}

/// The same for a sign-in the user let the password itself go for, before
/// its server is kept: these settings hold the server and user until the
/// sign-in is kept (`settings_changed`) or dropped (`sign_in_dropped`). A
/// sign-in dropped before it got here holds nothing, and its password
/// itself does not go.
pub(super) fn hold_at(address: &str, user: &str, any: bool, networks: &[String], attempt: &Attempt) -> Result<(), Failure> {
    if !held_here(address) {
        return Ok(());
    }
    let (base, user) = (base_of(address), encode(user));
    let settings = Settings { any, networks: networks.to_vec() };
    {
        let mut holds = holds();
        // Read under the lock `sign_in_dropped` sets it under: either the
        // drop finds this hold, or this finds the drop.
        if attempt.let_go.load(Ordering::Relaxed) {
            return Err(super::password_held_back());
        }
        match holds.iter_mut().find(|hold| hold.base == base && hold.user == user) {
            Some(hold) => {
                let before = std::mem::replace(&mut hold.settings, settings);
                // A second try of the same sign-in keeps what was there first.
                if hold.trial.is_none() {
                    hold.trial = Some(Some(before));
                }
            }
            None => {
                let trial = Some(attempt.kept.clone());
                insert(&mut holds, Hold { base: base.clone(), user: user.clone(), settings, to: Vec::new(), trial });
            }
        }
    }
    final_only(judge(&base, &user))
}

/// Where the requests held as `base` and `user` may go now, with their
/// settings as they are now; the addresses are never none.
fn judge(base: &str, user: &str) -> Result<Vec<SocketAddr>, Failure> {
    let found = {
        let holds = holds();
        holds.iter().find(|hold| hold.base == base && hold.user == user).map(|hold| (hold.settings.clone(), hold.to.clone()))
    };
    // Let go of meanwhile: nothing holds it.
    let Some((settings, kept)) = found else { return Err(super::password_held_back()) };
    // Where this computer cannot tell its network, as on macOS and Windows,
    // a password held to networks goes as with the switch off; what is kept
    // of the switch stays as it is, for a system that reads them.
    if settings.any || !network_mark::readable_for(base) {
        return inside(base);
    }
    let to = pinned(base, &kept, &settings.networks)?;
    if to != kept {
        if let Some(hold) = holds().iter_mut().find(|hold| hold.base == base && hold.user == user) {
            hold.to.clone_from(&to);
        }
    }
    Ok(to)
}

/// The addresses inside the LAN that `address`'s name has now, IPv4 first.
/// A name of the LAN that resolves only outside it is outside it, however
/// it is written.
fn inside(address: &str) -> Result<Vec<SocketAddr>, Failure> {
    let found = network_mark::resolved(address).map_err(why)?;
    let inside: Vec<SocketAddr> = found.into_iter().filter(|to| !outside(to)).collect();
    if inside.is_empty() {
        return Err(super::password_held_back());
    }
    Ok(network_mark::ipv4_first(inside))
}

/// An address plain http to which can be read on the way.
fn outside(to: &SocketAddr) -> bool {
    crate::plain_and_outside(&match to.ip() {
        IpAddr::V4(ip) => format!("http://{ip}"),
        IpAddr::V6(ip) => format!("http://[{ip}]"),
    })
}

/// The addresses a password held to `networks` goes to: those it went to,
/// while their network is still one of them, or the first of the server's
/// addresses whose network reads (`Look::locate`). One look reads both: a
/// neighbor that does not answer is knocked at once and waited for once.
fn pinned(address: &str, kept: &[SocketAddr], networks: &[String]) -> Result<Vec<SocketAddr>, Failure> {
    let look = Look::now().ok_or_else(|| why(Mark::Unreadable))?;
    if kept.first().is_some_and(|to| matches!(look.of(*to), Mark::Read(network) if networks.contains(&network))) {
        return Ok(kept.to_vec());
    }
    let (to, network) = look.locate(address).map_err(why)?;
    // A name of the LAN that now points outside it is outside it.
    if to.iter().any(outside) {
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
    for hold in holds().iter_mut().filter(|hold| hold.base == base && hold.user == user) {
        (hold.settings, hold.trial) = (Settings::of(details), None);
    }
}

/// A sign-in that let the password itself go was not kept: its server and
/// `user` are held as they were before it, as the server is kept, or no
/// longer. Its `attempt` holds nothing from now on, even when its thread
/// gets to the server after this.
pub fn sign_in_dropped(address: &str, user: &str, attempt: &Attempt) {
    let (base, user) = (base_of(address), encode(user.trim()));
    let mut holds = holds();
    attempt.let_go.store(true, Ordering::Relaxed);
    let Some(at) = holds.iter().position(|hold| hold.base == base && hold.user == user) else { return };
    match holds[at].trial.take() {
        Some(Some(before)) => holds[at].settings = before,
        Some(None) => {
            holds.remove(at);
        }
        None => {}
    }
}

/// A server was removed: nothing holds its `account` any more.
pub fn server_removed(address: &str, account: &str) {
    let (base, user) = (base_of(address), encode(account));
    holds().retain(|hold| hold.base != base || hold.user != user);
}

/// The network this computer reaches `address` on now, as a sign-in would
/// keep it, or why it cannot be told.
pub fn network_here(address: &str) -> Result<String, Failure> {
    if !network_mark::readable_for(address) {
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
/// server that does not answer is said as such, and may answer later.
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

/// Where a request about to go to `uri` may go: `None` lets its name
/// resolve as usual, as for any request that does not carry the password
/// itself over plain http; addresses are the only ones it may go to, tried
/// in order; a refusal says why it does not go. Asked once for every
/// request the program sends, before it goes and for the connection it
/// opens.
pub fn pins(uri: &str) -> Result<Option<Vec<SocketAddr>>, Failure> {
    let Some((path, query)) = uri.split_once('?') else { return Ok(None) };
    if param(query, "p=enc:").is_none() || !super::plain(uri) {
        return Ok(None);
    }
    if crate::plain_and_outside(uri) {
        return Err(super::password_held_back());
    }
    let address = base_of(path);
    let found = param(query, "u=").and_then(|user| {
        let holds = holds();
        let hold = holds.iter().find(|hold| hold.user == user && address.starts_with(&format!("{}/rest/", hold.base)))?;
        Some((hold.base.clone(), hold.user.clone()))
    });
    // Nothing built this request to go there: it does not.
    let Some((base, user)) = found else { return Err(super::password_held_back()) };
    judge(&base, &user).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn past_the_last_hold_the_oldest_goes_and_the_newest_is_held() {
        let hold = |user: usize| Hold { base: "http://192.168.1.20:4533".into(), user: user.to_string(), settings: Settings { any: true, networks: Vec::new() }, to: Vec::new(), trial: None };
        let mut holds = Vec::new();
        (0..=HELD).for_each(|user| insert(&mut holds, hold(user)));
        assert_eq!(holds.len(), HELD);
        assert_eq!((holds[0].user.as_str(), holds[HELD - 1].user.as_str()), ("1", "256"));
    }
}
