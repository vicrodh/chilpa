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

use std::cell::RefCell;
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

/// Whether this platform's tables are read at all: Linux and Android. On
/// the others a password held to networks goes as with the switch off,
/// inside the LAN, and no network is kept (`readable_for`).
pub fn readable_here() -> bool {
    cfg!(any(test, target_os = "linux", target_os = "android"))
}

/// Whether the network a request to `address` leaves on is read before a
/// password held to networks goes to it: where this platform's tables are
/// read (`readable_here`). A test judges an address of its own as the other
/// platforms do (`test_names::read_nothing`).
pub fn readable_for(address: &str) -> bool {
    readable_here() && !judged_unread(address)
}

#[cfg(any(test, feature = "test-names"))]
fn judged_unread(address: &str) -> bool {
    host_and_port(address).is_some_and(|(host, port)| test_names::reads_nothing(host, port))
}

#[cfg(not(any(test, feature = "test-names")))]
fn judged_unread(_: &str) -> bool {
    false
}

/// The mark of this machine.
const LOOPBACK: &str = "loopback";

/// How many of a name's addresses are tried, each a mark read.
const TRIED: usize = 4;

/// Where a request to `address` goes and the network it leaves on, in a
/// look of its own (`Look::locate`).
pub fn locate(address: &str) -> Result<(Vec<SocketAddr>, String), Mark> {
    Look::now().ok_or(Mark::Unreadable)?.locate(address)
}

/// One look at the network, for one decision: the tables, and one deadline
/// for every neighbor it waits for, however many marks it reads. A hop is
/// knocked at once in a look: one that answered is in the table when it is
/// read again, and one that did not is not waited for past the deadline.
pub(crate) struct Look {
    system: System,
    until: Instant,
    knocked: RefCell<Vec<Ipv4Addr>>,
}

impl Look {
    /// A look from now, or none where the tables are not read.
    pub(crate) fn now() -> Option<Self> {
        system().map(Self::at)
    }

    /// A look at `system`'s tables from now.
    pub(crate) fn at(system: System) -> Self {
        Self { until: Instant::now() + system.patience, system, knocked: RefCell::default() }
    }

    /// Where a request to `address` goes and the network it leaves on: the
    /// first of its addresses, in the resolver's order, whose network can be
    /// told; or why the first could not. This machine is reached by every
    /// address it has among them, IPv4 first: its mark is the same in either
    /// family, and a server may listen on one only.
    pub(crate) fn locate(&self, address: &str) -> Result<(Vec<SocketAddr>, String), Mark> {
        self.locate_among(&addresses(address)?)
    }

    pub(crate) fn locate_among(&self, addresses: &[SocketAddr]) -> Result<(Vec<SocketAddr>, String), Mark> {
        let mut first = None;
        for to in addresses.iter().take(TRIED) {
            match self.of(*to) {
                Mark::Read(network) if to.ip().is_loopback() => {
                    return Ok((ipv4_first(addresses.iter().copied().filter(|to| to.ip().is_loopback()).collect()), network));
                }
                Mark::Read(network) => return Ok((vec![*to], network)),
                other => first = first.or(Some(other)),
            }
        }
        Err(first.unwrap_or(Mark::Unanswered))
    }

    /// The network a request to `to` leaves on now.
    pub(crate) fn of(&self, to: SocketAddr) -> Mark {
        mark(self, to)
    }
}

/// `addresses` with the IPv4 ones first, each family in its own order.
pub fn ipv4_first(mut addresses: Vec<SocketAddr>) -> Vec<SocketAddr> {
    addresses.sort_by_key(SocketAddr::is_ipv6);
    addresses
}

/// How long a name's addresses are believed: a sync of thousands of
/// requests asks the resolver once, not once each.
pub const RESOLVED_FOR: Duration = Duration::from_secs(5);

/// The addresses a request to `address` may go to, in the resolver's order:
/// its IPv4 ones, and this machine's own in either family.
pub fn addresses(address: &str) -> Result<Vec<SocketAddr>, Mark> {
    usable(resolved(address)?)
}

/// Names resolved lately: the name and port, when, and the addresses. A
/// name that did not resolve is not kept: the next request asks again.
static RESOLVED: Mutex<Vec<(String, Instant, Vec<SocketAddr>)>> = Mutex::new(Vec::new());

/// Every address of `address`'s host, in either family and the resolver's
/// order, with its port; `Unanswered` when the name does not resolve.
pub fn resolved(address: &str) -> Result<Vec<SocketAddr>, Mark> {
    const KEPT: usize = 16;
    let (host, port) = host_and_port(address).ok_or(Mark::Unanswered)?;
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let (named, now) = (format!("{}:{port}", host.to_ascii_lowercase()), Instant::now());
    {
        let mut kept = RESOLVED.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(_, at, _)| now.duration_since(*at) < RESOLVED_FOR);
        if let Some((_, _, found)) = kept.iter().find(|(name, ..)| *name == named) {
            return Ok(found.clone());
        }
    }
    // Resolved without the lock: a slow resolver holds only this request.
    let found = ask_resolver(host, port).ok_or(Mark::Unanswered)?;
    if found.is_empty() {
        return Err(Mark::Unanswered);
    }
    let mut kept = RESOLVED.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.len() >= KEPT {
        kept.remove(0);
    }
    kept.push((named, now, found.clone()));
    Ok(found)
}

/// What the system's resolver answers for `host` at `port`, or a test for
/// a name of its own; `None` when it failed.
fn ask_resolver(host: &str, port: u16) -> Option<Vec<SocketAddr>> {
    #[cfg(any(test, feature = "test-names"))]
    {
        if let Some(given) = test_names::given(host, port) {
            return Some(given);
        }
    }
    (host, port).to_socket_addrs().ok().map(Iterator::collect)
}

/// Names a test resolves itself, and addresses it judges as a platform
/// that reads no tables would, wherever a password's hold reads them, and
/// the program never: this crate's tests, and a crate's built with the
/// `test-names` feature. A test's name is asked about as the resolver is,
/// and kept as its answers are.
#[cfg(any(test, feature = "test-names"))]
pub mod test_names {
    use std::net::SocketAddr;
    use std::sync::{Mutex, PoisonError};

    /// Each name with its answers in turn, the last one from then on.
    static GIVEN: Mutex<Vec<(String, Vec<Vec<SocketAddr>>)>> = Mutex::new(Vec::new());
    static UNREAD: Mutex<Vec<String>> = Mutex::new(Vec::new());

    fn named(host: &str, port: u16) -> String {
        format!("{}:{port}", host.to_ascii_lowercase())
    }

    /// `host` at `port` resolves to `to`; to none, it does not resolve.
    pub fn resolve(host: &str, port: u16, to: Vec<SocketAddr>) {
        resolve_in_turn(host, port, vec![to]);
    }

    /// `host` at `port` resolves to each of `turns` in turn, one each time
    /// the resolver is asked, and to the last from then on. What the program
    /// kept of the name goes, as if its time had run out.
    pub fn resolve_in_turn(host: &str, port: u16, turns: Vec<Vec<SocketAddr>>) {
        let named = named(host, port);
        {
            let mut given = GIVEN.lock().unwrap_or_else(PoisonError::into_inner);
            given.retain(|(name, _)| *name != named);
            given.push((named.clone(), turns));
        }
        super::RESOLVED.lock().unwrap_or_else(PoisonError::into_inner).retain(|(name, ..)| *name != named);
    }

    pub(super) fn given(host: &str, port: u16) -> Option<Vec<SocketAddr>> {
        let named = named(host, port);
        let mut given = GIVEN.lock().unwrap_or_else(PoisonError::into_inner);
        let (_, turns) = given.iter_mut().find(|(name, _)| *name == named)?;
        Some(if turns.len() > 1 { turns.remove(0) } else { turns.first().cloned().unwrap_or_default() })
    }

    /// A password held to networks for `host` at `port` is judged as on a
    /// platform whose tables are not read (`readable_for`).
    pub fn read_nothing(host: &str, port: u16) {
        let named = named(host, port);
        let mut unread = UNREAD.lock().unwrap_or_else(PoisonError::into_inner);
        if !unread.contains(&named) {
            unread.push(named);
        }
    }

    pub(super) fn reads_nothing(host: &str, port: u16) -> bool {
        UNREAD.lock().unwrap_or_else(PoisonError::into_inner).contains(&named(host, port))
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
    /// How long a look waits in all for the neighbors not known yet
    /// (`Look`).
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

/// How long a look waits in all for the neighbors not known yet, however
/// many addresses it reads: the link answers in milliseconds, a server
/// asleep never, and the kernel asks the link three times a second apart
/// before it gives up, as it did for the first request of a track before it
/// was held.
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

/// How long a neighbor knocked at for the first time in a look is looked
/// for, even past the look's deadline: the link answers in milliseconds,
/// and a name's next address, tried after a silent one used the deadline
/// up, is still read again before it is said unanswered.
const FIRST_ANSWER: Duration = Duration::from_millis(100);

/// The mark of a request to `to`, from the tables `look` reads.
fn mark(look: &Look, to: SocketAddr) -> Mark {
    let system = &look.system;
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
    let Some(found) = neighbors_of(look, &wanted, &interface) else { return Mark::Unreadable };
    let Some(found) = found else { return Mark::Unanswered };
    if router.is_some() && found.first().is_some_and(|router| shared(router)) {
        return Mark::Tunnel;
    }
    Mark::Read(found.join("+"))
}

/// The hardware addresses of `wanted` on `interface`, in order, knocking
/// at those not known yet that `look` has not knocked at, and waiting for
/// them until its deadline, or `FIRST_ANSWER` after a first knock when that
/// is later; `Some(None)` when one never answers, `None` when the table
/// cannot be read.
fn neighbors_of(look: &Look, wanted: &[Ipv4Addr], interface: &str) -> Option<Option<Vec<String>>> {
    let read = || {
        let table = std::fs::read_to_string(&look.system.neighbors).ok()?;
        Some(wanted.iter().map(|hop| neighbor(&table, *hop, interface)).collect::<Vec<_>>())
    };
    let mut found = read()?;
    if found.iter().any(Option::is_none) {
        let mut until = look.until;
        let mut knocked = look.knocked.borrow_mut();
        for (hop, known) in wanted.iter().zip(&found) {
            if known.is_none() && !knocked.contains(hop) {
                (look.system.knock)(*hop);
                knocked.push(*hop);
                until = until.max(Instant::now() + FIRST_ANSWER);
            }
        }
        drop(knocked);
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
