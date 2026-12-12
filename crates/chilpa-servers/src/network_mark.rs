//! Which network a request to a server leaves on (`locate`, `of`).
//!
//! The mark is the hardware address of the router of the link the request
//! leaves by. A server on that link adds its own, so whoever poses as it has
//! to copy both, and a new network card in the server asks for a sign-in
//! again; on a link with no router, the server's alone is the mark. The
//! link is the one that holds the address the kernel chose to send from,
//! its routing rules included. A way out that cannot say which network is
//! behind it has no mark: a tunnel (an interface with no hardware address,
//! or a TAP device), a router address several routers share (VRRP, HSRP),
//! or the gateway a virtual machine is given.
//!
//! Linux reads the kernel's tables, inside Flatpak too, and runs no
//! command; Android reads the same where an app may. WSL's tables are its
//! virtual machine's, and are not read. IPv6 is not read but for this
//! machine's own address: its neighbors are only in netlink. macOS and
//! Windows read nothing (`readable_here`); a test reads its fixtures on
//! any of them. The tables are read again for every mark.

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
    /// The network, by hardware addresses; `loopback` for this machine.
    Read(String),
    /// The way out cannot say which network is behind it: a tunnel, a
    /// shared router address, a virtual machine's gateway.
    Tunnel,
    /// The server's name has no IPv4 address. IPv6 is not read.
    NoIpv4,
    /// The server could not be found or reached to read it: its name does
    /// not resolve, no route goes to it, nothing on the link answers for
    /// the next hop, as a server asleep, or the link went away while it was
    /// read, as a dock unplugged or a VPN dropped.
    Unanswered,
    /// This system's tables cannot be read.
    Unreadable,
}

/// Whether this platform's tables are read at all: Linux and Android. What
/// the others do with a password held to a network is decided where this is
/// asked (`subsonic`).
pub fn readable_here() -> bool {
    cfg!(any(test, target_os = "linux", target_os = "android"))
}

/// The mark of this machine.
const LOOPBACK: &str = "loopback";

/// How many of a name's addresses are tried, each a mark read.
const TRIED: usize = 4;

/// Where a request to `address` goes and the network it leaves on: the
/// first of its addresses, in the resolver's order, whose network can be
/// told; or why the first could not. This machine is reached by every
/// address it has among them, IPv4 first: its mark is the same in either
/// family, and a server may listen on one only.
pub fn locate(address: &str) -> Result<(Vec<SocketAddr>, String), Mark> {
    let system = system().ok_or(Mark::Unreadable)?;
    locate_among(&system, &addresses(address)?)
}

pub(crate) fn locate_among(system: &System, addresses: &[SocketAddr]) -> Result<(Vec<SocketAddr>, String), Mark> {
    let mut first = None;
    for to in addresses.iter().take(TRIED) {
        match mark_with(system, *to) {
            Mark::Read(network) if to.ip().is_loopback() => {
                return Ok((ipv4_first(addresses.iter().copied().filter(|to| to.ip().is_loopback()).collect()), network));
            }
            Mark::Read(network) => return Ok((vec![*to], network)),
            other => first = first.or(Some(other)),
        }
    }
    Err(first.unwrap_or(Mark::Unanswered))
}

/// `addresses` with the IPv4 ones first, each family in its own order.
pub fn ipv4_first(mut addresses: Vec<SocketAddr>) -> Vec<SocketAddr> {
    addresses.sort_by_key(SocketAddr::is_ipv6);
    addresses
}

/// The network a request to `to` leaves on now.
pub fn of(to: SocketAddr) -> Mark {
    match system() {
        Some(system) => mark_with(&system, to),
        None => Mark::Unreadable,
    }
}

/// How long a name's addresses are believed: a sync of thousands of
/// requests asks the resolver once, not once each.
pub const RESOLVED_FOR: Duration = Duration::from_secs(5);

/// The addresses a request to `address` may go to, in the resolver's order:
/// its IPv4 ones, and this machine's own in either family.
pub fn addresses(address: &str) -> Result<Vec<SocketAddr>, Mark> {
    usable(resolved(address)?)
}

/// Every address of `address`'s host, in either family and the resolver's
/// order, with its port; `Unanswered` when the name does not resolve.
pub fn resolved(address: &str) -> Result<Vec<SocketAddr>, Mark> {
    resolve(address, false)
}

/// The same, and a name that did not resolve is believed not to for
/// `RESOLVED_FOR` too: a track opened with the switch off asks about it
/// once, not once to build its request and again to send it.
pub fn resolved_with_failures_kept(address: &str) -> Result<Vec<SocketAddr>, Mark> {
    resolve(address, true)
}

/// Names resolved lately: the name and port, when, and the addresses, none
/// when it did not resolve.
type Lately = Vec<(String, Instant, Vec<SocketAddr>)>;

static RESOLVED: Mutex<Lately> = Mutex::new(Vec::new());

/// What `named` resolved to lately, a failure only when `failures` are
/// believed too.
fn lately(kept: &mut Lately, named: &str, now: Instant, failures: bool) -> Option<Result<Vec<SocketAddr>, Mark>> {
    kept.retain(|(_, at, _)| now.duration_since(*at) < RESOLVED_FOR);
    let (.., found) = kept.iter().find(|(name, _, found)| name == named && (failures || !found.is_empty()))?;
    Some(if found.is_empty() { Err(Mark::Unanswered) } else { Ok(found.clone()) })
}

/// `named` resolved to `found` at `now`, none when it did not resolve.
fn keep(kept: &mut Lately, named: String, now: Instant, found: Vec<SocketAddr>) {
    const KEPT: usize = 16;
    kept.retain(|(name, ..)| *name != named);
    if kept.len() >= KEPT {
        kept.remove(0);
    }
    kept.push((named, now, found));
}

fn resolve(address: &str, failures: bool) -> Result<Vec<SocketAddr>, Mark> {
    let (host, port) = host_and_port(address).ok_or(Mark::Unanswered)?;
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let (named, now) = (format!("{}:{port}", host.to_ascii_lowercase()), Instant::now());
    #[cfg(any(test, feature = "test-names"))]
    {
        if let Some(given) = test_names::given(&named) {
            return if given.is_empty() { Err(Mark::Unanswered) } else { Ok(given) };
        }
    }
    let known = lately(&mut RESOLVED.lock().unwrap_or_else(PoisonError::into_inner), &named, now, failures);
    if let Some(known) = known {
        return known;
    }
    // Resolved without the lock: a slow resolver holds only this request.
    // Believed from when it answered, which a name that does not resolve
    // can take seconds to.
    let found: Vec<SocketAddr> = (host, port).to_socket_addrs().map(Iterator::collect).unwrap_or_default();
    keep(&mut RESOLVED.lock().unwrap_or_else(PoisonError::into_inner), named, Instant::now(), found.clone());
    if found.is_empty() { Err(Mark::Unanswered) } else { Ok(found) }
}

/// Names a test resolves itself, wherever a password's hold reads them,
/// and the program never: this crate's tests, and a crate's built with
/// the `test-names` feature.
#[cfg(any(test, feature = "test-names"))]
pub mod test_names {
    use std::net::SocketAddr;
    use std::sync::{Mutex, PoisonError};

    static GIVEN: Mutex<Vec<(String, Vec<SocketAddr>)>> = Mutex::new(Vec::new());

    /// `host` at `port` resolves to `to`; to none, it does not resolve.
    pub fn resolve(host: &str, port: u16, to: Vec<SocketAddr>) {
        let named = format!("{}:{port}", host.to_ascii_lowercase());
        let mut given = GIVEN.lock().unwrap_or_else(PoisonError::into_inner);
        given.retain(|(name, _)| *name != named);
        given.push((named, to));
    }

    pub(super) fn given(named: &str) -> Option<Vec<SocketAddr>> {
        GIVEN.lock().unwrap_or_else(PoisonError::into_inner).iter().find(|(name, _)| name == named).map(|(_, to)| to.clone())
    }
}

fn usable(found: Vec<SocketAddr>) -> Result<Vec<SocketAddr>, Mark> {
    if found.is_empty() {
        return Err(Mark::Unanswered);
    }
    let kept: Vec<SocketAddr> = found.into_iter().filter(|to| to.is_ipv4() || to.ip().is_loopback()).collect();
    if kept.is_empty() { Err(Mark::NoIpv4) } else { Ok(kept) }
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
    /// One folder per interface, with its hardware `address`, and
    /// `tun_flags` for a TUN or TAP device.
    pub(crate) interfaces: PathBuf,
    /// The kernel's build line, which says WSL.
    pub(crate) version: PathBuf,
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
    Some(System {
        routes: chilpa_dirs::ipv4_routes().into(),
        neighbors: chilpa_dirs::ipv4_neighbors().into(),
        interfaces: chilpa_dirs::network_interfaces().into(),
        version: chilpa_dirs::kernel_version().into(),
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

/// How long a neighbor not known yet is waited for after a knock: the link
/// answers in milliseconds, a server asleep never, and the kernel asks the
/// link three times a second apart before it gives up, as it did for the
/// first request of a track before it was held.
#[cfg(all(not(test), any(target_os = "linux", target_os = "android")))]
const KNOCK: Duration = Duration::from_secs(3);

/// An empty datagram to the discard port: the kernel asks the link who has
/// the address before it can send it. A knock at a hop the kernel is still
/// asking about (`KNOCK`) is not sent again, so requests that miss at once
/// knock once; each still waits for the answer.
#[cfg(all(not(test), any(target_os = "linux", target_os = "android")))]
fn knock(hop: Ipv4Addr) {
    const KNOCKED_FOR: Duration = KNOCK;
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
pub(crate) fn mark_with(system: &System, to: SocketAddr) -> Mark {
    if to.ip().is_loopback() {
        return Mark::Read(LOOPBACK.into());
    }
    let SocketAddr::V4(to) = to else { return Mark::NoIpv4 };
    if std::fs::read_to_string(&system.version).is_ok_and(|line| line.to_ascii_lowercase().contains("microsoft")) {
        return Mark::Unreadable;
    }
    let Some(source) = (system.source)(to) else { return Mark::Unanswered };
    if source == *to.ip() {
        return Mark::Read(LOOPBACK.into());
    }
    let Ok(routes) = std::fs::read_to_string(&system.routes) else { return Mark::Unreadable };
    // An address no link of the main table holds belongs to a tunnel that
    // routes by rules of its own.
    let Some(interface) = interface_of(&routes, source) else { return Mark::Tunnel };
    let (Some(hardware), Some(tunnel)) = (interface_file(&system.interfaces, &interface, "address"), interface_file(&system.interfaces, &interface, "tun_flags")) else {
        return Mark::Unreadable;
    };
    if tunnel.exists() {
        return Mark::Tunnel;
    }
    let Ok(hardware) = std::fs::read_to_string(hardware) else { return gone_or_unreadable(system, &interface) };
    if !has_hardware(&hardware) {
        return Mark::Tunnel;
    }
    let (router, server) = hops(&routes, &interface, *to.ip());
    let wanted: Vec<Ipv4Addr> = router.into_iter().chain(server).collect();
    if wanted.is_empty() {
        return Mark::Unanswered;
    }
    let Some(found) = neighbors_of(system, &wanted, &interface) else { return Mark::Unreadable };
    let Some(found) = found else { return Mark::Unanswered };
    if router.is_some() && found.first().is_some_and(|router| shared(router)) {
        return Mark::Tunnel;
    }
    Mark::Read(found.join("+"))
}

/// The hardware addresses of `wanted` on `interface`, in order, knocking
/// once at those not known yet; `Some(None)` when one never answers, `None`
/// when the table cannot be read.
fn neighbors_of(system: &System, wanted: &[Ipv4Addr], interface: &str) -> Option<Option<Vec<String>>> {
    let read = || {
        let table = std::fs::read_to_string(&system.neighbors).ok()?;
        Some(wanted.iter().map(|hop| neighbor(&table, *hop, interface)).collect::<Vec<_>>())
    };
    let mut found = read()?;
    if found.iter().any(Option::is_none) {
        wanted.iter().zip(&found).filter(|(_, known)| known.is_none()).for_each(|(hop, _)| (system.knock)(*hop));
        let until = Instant::now() + system.patience;
        while found.iter().any(Option::is_none) {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Some(None);
            }
            std::thread::sleep(LOOK_AGAIN.min(left));
            found = read()?;
        }
    }
    Some(found.into_iter().collect())
}

/// A router address that is not one router's own: one several routers
/// share (VRRP for IPv4 and IPv6, HSRP), or the gateway a virtual machine
/// is given (QEMU and libvirt, VirtualBox).
fn shared(hardware: &str) -> bool {
    ["00:00:5e:00:01:", "00:00:5e:00:02:", "00:00:0c:07:ac:", "52:54:00:", "08:00:27:"].iter().any(|prefix| hardware.starts_with(prefix))
}

/// Why a file of `interface`'s folder could not be read: the interface went
/// away after the routes named it, as a dock unplugged or a VPN dropped,
/// when its folder went with it, and the next read sees the tables without
/// it; otherwise they cannot be read.
fn gone_or_unreadable(system: &System, interface: &str) -> Mark {
    if system.interfaces.is_dir() && !system.interfaces.join(interface).exists() { Mark::Unanswered } else { Mark::Unreadable }
}

/// A file of an interface's folder, for a name an interface can have.
fn interface_file(interfaces: &Path, name: &str, file: &str) -> Option<PathBuf> {
    let named = !name.is_empty() && name.len() <= 15 && name != "." && name != ".." && !name.contains(['/', '\0']);
    named.then(|| interfaces.join(name).join(file))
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

/// The neighbors whose hardware addresses mark the network a request to
/// `to` on `interface` leaves on: the link's router, the one the route to
/// `to` goes through first, and `to` itself when it is on the link.
pub(crate) fn hops(text: &str, interface: &str, to: Ipv4Addr) -> (Option<Ipv4Addr>, Option<Ipv4Addr>) {
    let on_it = || routes(text).filter(move |route| route.interface == interface);
    let router = on_it().filter(|route| route.gateway.is_some()).max_by_key(|route| (route.holds(to), route.rank())).and_then(|route| route.gateway);
    let on_link = on_it().any(|route| route.gateway.is_none() && route.holds(to));
    (router, on_link.then_some(to))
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
