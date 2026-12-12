//! Which network a request to a server leaves on (`locate`, `of`).
//!
//! The mark is the hardware address of the router of the link the request
//! leaves by, or of the server itself on a link with no router: a new
//! network card in the server does not change it. The link is the one that
//! holds the address the kernel chose to send from, its routing rules
//! included. A way out with no hardware address, a VPN's tunnel, has no
//! mark: nothing says which network its far end is.
//!
//! Linux reads the kernel's tables, inside Flatpak too, and runs no
//! command; Android reads the same where an app may. IPv6 is not read: its
//! neighbors are only in netlink. macOS and Windows read nothing
//! (`readable_here`). The tables are read again for every mark.

// The tables are read on Linux; elsewhere only the tests read them.
#![cfg_attr(not(any(test, target_os = "linux", target_os = "android")), allow(dead_code))]

use std::cmp::Reverse;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// What can be told of the network a request leaves on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    /// The network, by a hardware address; `loopback` for this machine.
    Read(String),
    /// The way out has no hardware address: a VPN's tunnel.
    Tunnel,
    /// The server's name has no IPv4 address. IPv6 is not read.
    NoIpv4,
    /// The server could not be found or reached to read it: its name does
    /// not resolve, no route goes to it, or nothing on the link answers for
    /// the next hop, as a server asleep.
    Unanswered,
    /// This system's tables cannot be read.
    Unreadable,
}

/// Whether this platform's tables are read at all: Linux and Android. What
/// the others do with a password held to a network is decided where this is
/// asked (`subsonic`).
pub fn readable_here() -> bool {
    cfg!(any(target_os = "linux", target_os = "android"))
}

/// The mark of this machine.
const LOOPBACK: &str = "loopback";

/// Where a request to `address` goes, resolved once with IPv4 first, and
/// the network it leaves on, or why that cannot be told.
pub fn locate(address: &str) -> Result<(SocketAddrV4, String), Mark> {
    let system = system().ok_or(Mark::Unreadable)?;
    let to = resolve(address)?;
    match mark_with(&system, to) {
        Mark::Read(network) => Ok((to, network)),
        other => Err(other),
    }
}

/// The network a request to `to` leaves on now.
pub fn of(to: SocketAddrV4) -> Mark {
    match system() {
        Some(system) => mark_with(&system, to),
        None => Mark::Unreadable,
    }
}

/// How long a name's address is believed: a sync of thousands of requests
/// asks the resolver once, not once each.
pub const RESOLVED_FOR: Duration = Duration::from_secs(5);

/// The IPv4 address and port a request to `address` goes to.
pub fn resolve(address: &str) -> Result<SocketAddrV4, Mark> {
    /// Names resolved lately: the name and port, when, and the address.
    static RESOLVED: Mutex<Vec<(String, Instant, SocketAddrV4)>> = Mutex::new(Vec::new());
    const KEPT: usize = 16;
    let (host, port) = host_and_port(address).ok_or(Mark::Unanswered)?;
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => return Ok(SocketAddrV4::new(ip, port)),
        Ok(IpAddr::V6(_)) => return Err(Mark::NoIpv4),
        Err(_) => {}
    }
    let (named, now) = (format!("{host}:{port}"), Instant::now());
    {
        let mut kept = RESOLVED.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(_, at, _)| now.duration_since(*at) < RESOLVED_FOR);
        if let Some((_, _, to)) = kept.iter().find(|(name, ..)| *name == named) {
            return Ok(*to);
        }
    }
    // Resolved without the lock: a slow resolver holds only this request.
    let found: Vec<SocketAddr> = (host, port).to_socket_addrs().map_err(|_| Mark::Unanswered)?.collect();
    let Some(to) = found.iter().find_map(|at| match at { SocketAddr::V4(at) => Some(*at), SocketAddr::V6(_) => None }) else {
        return Err(if found.is_empty() { Mark::Unanswered } else { Mark::NoIpv4 });
    };
    let mut kept = RESOLVED.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.len() >= KEPT {
        kept.remove(0);
    }
    kept.push((named, now, to));
    Ok(to)
}

/// The host of `address` and its port, the scheme's when it names none.
pub(crate) fn host_and_port(address: &str) -> Option<(&str, u16)> {
    let (scheme, rest) = address.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let port = if scheme.eq_ignore_ascii_case("https") { 443 } else { 80 };
    let (host, port) = match authority.strip_prefix('[') {
        Some(inside) => {
            let (host, after) = inside.split_once(']')?;
            (host, after.strip_prefix(':').map_or(Some(port), |p| p.parse().ok())?)
        }
        None => match authority.rsplit_once(':') {
            Some((host, p)) => (host, p.parse().ok()?),
            None => (authority, port),
        },
    };
    (!host.is_empty()).then_some((host, port))
}

/// Where the tables are read, and what the kernel is asked: the machine's
/// own, or a test's fixtures.
#[derive(Clone)]
pub(crate) struct System {
    pub(crate) routes: PathBuf,
    pub(crate) neighbors: PathBuf,
    /// One folder per interface, each with its hardware `address`.
    pub(crate) interfaces: PathBuf,
    /// The address this machine sends from toward one, as the kernel
    /// routes it, its rules included; `None` when no route goes there.
    pub(crate) source: fn(SocketAddrV4) -> Option<Ipv4Addr>,
    /// Makes the link say a neighbor's hardware address, sending nothing of
    /// the account.
    pub(crate) knock: fn(Ipv4Addr),
    /// How long a neighbor not known yet is waited for after a knock.
    pub(crate) patience: Duration,
}

#[cfg(all(not(test), any(target_os = "linux", target_os = "android")))]
fn system() -> Option<System> {
    /// How long a neighbor not known yet is waited for: the link answers in
    /// milliseconds, a server asleep never.
    const KNOCK: Duration = Duration::from_millis(500);
    Some(System {
        routes: chilpa_dirs::ipv4_routes().into(),
        neighbors: chilpa_dirs::ipv4_neighbors().into(),
        interfaces: chilpa_dirs::network_interfaces().into(),
        source: leaves_from,
        knock,
        patience: KNOCK,
    })
}

#[cfg(all(not(test), not(any(target_os = "linux", target_os = "android"))))]
fn system() -> Option<System> {
    None
}

/// A test never reads the machine's tables: it names its fixtures
/// (`use_system`), and without them nothing can be read.
#[cfg(test)]
fn system() -> Option<System> {
    USED.with(|used| used.borrow().clone())
}

#[cfg(test)]
thread_local! {
    static USED: std::cell::RefCell<Option<System>> = const { std::cell::RefCell::new(None) };
}

/// For a test: the tables this thread reads.
#[cfg(test)]
pub(crate) fn use_system(system: Option<System>) {
    USED.with(|used| *used.borrow_mut() = system);
}

/// The address this machine sends from toward `to`: a socket is connected,
/// and nothing is sent.
#[cfg(all(not(test), any(target_os = "linux", target_os = "android")))]
fn leaves_from(to: SocketAddrV4) -> Option<Ipv4Addr> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect(to).ok()?;
    match socket.local_addr().ok()? {
        SocketAddr::V4(local) => Some(*local.ip()),
        SocketAddr::V6(_) => None,
    }
}

/// An empty datagram to the discard port: the kernel asks the link who has
/// the address before it can send it. A knock at a hop within the last
/// `KNOCKED_FOR` is not sent again, so requests that miss at once knock
/// once; each still waits for the answer.
#[cfg(all(not(test), any(target_os = "linux", target_os = "android")))]
fn knock(hop: Ipv4Addr) {
    const KNOCKED_FOR: Duration = Duration::from_secs(2);
    const KEPT: usize = 16;
    static KNOCKED: Mutex<Vec<(Ipv4Addr, Instant)>> = Mutex::new(Vec::new());
    let now = Instant::now();
    {
        let mut knocked = KNOCKED.lock().unwrap_or_else(PoisonError::into_inner);
        knocked.retain(|(_, at)| now.duration_since(*at) < KNOCKED_FOR);
        if knocked.iter().any(|(known, _)| *known == hop) {
            return;
        }
        if knocked.len() >= KEPT {
            knocked.remove(0);
        }
        knocked.push((hop, now));
    }
    if let Ok(socket) = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) {
        let _ = socket.send_to(&[], (hop, 9));
    }
}

/// How often a neighbor not known yet is looked for again.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The mark of a request to `to`, from `system`'s tables.
pub(crate) fn mark_with(system: &System, to: SocketAddrV4) -> Mark {
    if to.ip().is_loopback() {
        return Mark::Read(LOOPBACK.into());
    }
    let Some(source) = (system.source)(to) else { return Mark::Unanswered };
    if source == *to.ip() {
        return Mark::Read(LOOPBACK.into());
    }
    let Ok(routes) = std::fs::read_to_string(&system.routes) else { return Mark::Unreadable };
    // An address no link of the main table holds belongs to a tunnel that
    // routes by rules of its own.
    let Some(interface) = interface_of(&routes, source) else { return Mark::Tunnel };
    let Some(file) = hardware_file(&system.interfaces, &interface) else { return Mark::Unreadable };
    let Ok(hardware) = std::fs::read_to_string(file) else { return Mark::Unreadable };
    if !has_hardware(&hardware) {
        return Mark::Tunnel;
    }
    let Some(hop) = hop(&routes, &interface, *to.ip()) else { return Mark::Unanswered };
    let known = || std::fs::read_to_string(&system.neighbors).ok().map(|table| neighbor(&table, hop, &interface));
    match known() {
        None => return Mark::Unreadable,
        Some(Some(found)) => return Mark::Read(found),
        Some(None) => {}
    }
    (system.knock)(hop);
    let until = Instant::now() + system.patience;
    loop {
        if let Some(Some(found)) = known() {
            return Mark::Read(found);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Mark::Unanswered;
        }
        std::thread::sleep(LOOK_AGAIN.min(left));
    }
}

/// The file with an interface's hardware address, for a name an interface
/// can have.
fn hardware_file(interfaces: &Path, name: &str) -> Option<PathBuf> {
    let named = !name.is_empty() && name.len() <= 15 && name != "." && name != ".." && !name.contains(['/', '\0']);
    named.then(|| interfaces.join(name).join("address"))
}

/// A hardware address as the system writes it, and not one of all zeros,
/// which an interface without one shows.
fn has_hardware(text: &str) -> bool {
    text.trim().split(':').any(|byte| !byte.is_empty() && byte != "00")
}

/// A route is up (`RTF_UP`), goes through a router (`RTF_GATEWAY`), or
/// refuses (`RTF_REJECT`).
const UP: u16 = 0x1;
const GATEWAY: u16 = 0x2;
const REJECT: u16 = 0x200;

/// A neighbor whose hardware address is known (`ATF_COM`).
const COMPLETE: u32 = 0x2;

/// One line of the routes, as the kernel writes them.
struct Route<'a> {
    interface: &'a str,
    destination: u32,
    mask: u32,
    /// The router, for a route that goes through one.
    gateway: Option<Ipv4Addr>,
    metric: u32,
}

impl Route<'_> {
    fn holds(&self, ip: Ipv4Addr) -> bool {
        u32::from(ip) & self.mask == self.destination
    }

    /// The most specific first, then the cheapest.
    fn rank(&self) -> (u32, Reverse<u32>) {
        (self.mask.count_ones(), Reverse(self.metric))
    }
}

/// The routes in `text`, the kernel's IPv4 main table. Each address is the
/// number in memory order, written in hex.
fn routes(text: &str) -> impl Iterator<Item = Route<'_>> {
    let address = |hex: &str| u32::from_str_radix(hex, 16).ok().map(|n| Ipv4Addr::from(n.to_ne_bytes()));
    text.lines().skip(1).filter_map(move |line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let &[interface, destination, gateway, flags, _, _, metric, mask, ..] = fields.as_slice() else { return None };
        let flags = u16::from_str_radix(flags, 16).ok()?;
        if flags & UP == 0 || flags & REJECT != 0 {
            return None;
        }
        Some(Route {
            interface,
            destination: u32::from(address(destination)?),
            mask: u32::from(address(mask)?),
            gateway: if flags & GATEWAY != 0 { Some(address(gateway)?) } else { None },
            metric: metric.parse().ok()?,
        })
    })
}

/// The interface whose link holds `source`: the most specific route with
/// no router that contains it.
pub(crate) fn interface_of(text: &str, source: Ipv4Addr) -> Option<String> {
    routes(text).filter(|route| route.gateway.is_none() && route.holds(source)).max_by_key(Route::rank).map(|route| route.interface.to_string())
}

/// The neighbor whose hardware address marks the network of `interface`:
/// its router, the one the route to `to` goes through first, and `to`
/// itself only on a link with no router.
pub(crate) fn hop(text: &str, interface: &str, to: Ipv4Addr) -> Option<Ipv4Addr> {
    let on_it = || routes(text).filter(move |route| route.interface == interface);
    let router = on_it().filter(|route| route.gateway.is_some()).max_by_key(|route| (route.holds(to), route.rank()));
    match router {
        Some(route) => route.gateway,
        None => on_it().any(|route| route.holds(to)).then_some(to),
    }
}

/// The hardware address of `hop` on `interface`, from the kernel's
/// neighbors, when it is known.
pub(crate) fn neighbor(text: &str, hop: Ipv4Addr, interface: &str) -> Option<String> {
    text.lines().skip(1).find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let &[address, _, flags, hardware, _, device] = fields.as_slice() else { return None };
        let complete = u32::from_str_radix(flags.trim_start_matches("0x"), 16).is_ok_and(|flags| flags & COMPLETE != 0);
        let known = complete && has_hardware(hardware);
        (known && device == interface && address.parse::<Ipv4Addr>() == Ok(hop)).then(|| hardware.to_ascii_lowercase())
    })
}

#[cfg(test)]
pub(crate) mod tests;
