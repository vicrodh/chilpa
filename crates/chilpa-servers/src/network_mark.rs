//! Which network a request to a server leaves on (`current`).
//!
//! The mark is the hardware address of the request's first hop: the server
//! itself when it is on the link, the router otherwise. A route through an
//! interface with no hardware address, as a VPN's, is marked by that
//! interface instead, so a VPN that goes down changes the mark. A server
//! that takes only the password itself gets it over plain http only on a
//! network it was signed in to from (`Details::password_networks`).
//!
//! Linux reads the kernel's own tables, inside Flatpak too, and runs no
//! command; Android reads the same ones where an app may. IPv6 is not
//! read: its neighbors are only in netlink. Neither is macOS or Windows.
//! There the mark cannot be read, and the password is held back while the
//! switch is on.

// The tables are read on Linux; elsewhere only the tests read them.
#![cfg_attr(not(any(test, target_os = "linux", target_os = "android")), allow(dead_code))]

use std::cmp::Reverse;
use std::net::Ipv4Addr;
use std::time::Duration;

/// How long a mark that was read is believed. A sync asks for one per
/// request, and the tables are read once for all of them.
pub const FRESH: Duration = Duration::from_secs(5);

/// The mark of the network a request to `address` leaves on now, or `None`
/// when it cannot be read.
#[cfg(not(test))]
pub fn current(address: &str) -> Option<String> {
    use std::sync::{Mutex, PoisonError};
    use std::time::Instant;
    /// How many addresses have a mark kept at once.
    const KEPT: usize = 16;
    /// The marks read lately: the address, when, and the mark, if any.
    static READ: Mutex<Vec<(String, Instant, Option<String>)>> = Mutex::new(Vec::new());
    let now = Instant::now();
    {
        let mut kept = READ.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(_, at, _)| now.duration_since(*at) < FRESH);
        if let Some((_, _, mark)) = kept.iter().find(|(seen, ..)| seen == address) {
            return mark.clone();
        }
    }
    // Read without the lock: a knock may wait (`read`).
    let mark = read(address);
    let mut kept = READ.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.len() >= KEPT {
        kept.remove(0);
    }
    kept.push((address.to_string(), now, mark.clone()));
    mark
}

/// A test never reads the machine's tables: it says the mark (`pretend`),
/// and one that says none reads as a mark that cannot be read.
#[cfg(test)]
pub fn current(_: &str) -> Option<String> {
    PRETENDED.with(|pretended| pretended.borrow().clone()).flatten()
}

#[cfg(test)]
thread_local! {
    static PRETENDED: std::cell::RefCell<Option<Option<String>>> = const { std::cell::RefCell::new(None) };
}

/// For a test: the mark `current` gives on this thread, `None` for one that
/// cannot be read.
#[cfg(test)]
pub(crate) fn pretend(mark: Option<&str>) {
    PRETENDED.with(|pretended| *pretended.borrow_mut() = Some(mark.map(str::to_string)));
}

#[cfg(all(not(test), any(target_os = "linux", target_os = "android")))]
fn read(address: &str) -> Option<String> {
    use std::net::{SocketAddr, TcpStream};
    /// How long a knock at the server's port waits, when the hop's hardware
    /// address is not known yet: the kernel learns it from that packet.
    const KNOCK: Duration = Duration::from_millis(500);
    // A server on this machine: the password never leaves it.
    const HERE: &str = "loopback";
    let to = match target(address)? {
        SocketAddr::V4(to) => to,
        SocketAddr::V6(to) if to.ip().is_loopback() => return Some(HERE.into()),
        // IPv6 neighbors are only in netlink, which is not read.
        SocketAddr::V6(_) => return None,
    };
    let source = leaves_from(to)?;
    if to.ip().is_loopback() || source == *to.ip() {
        return Some(HERE.into());
    }
    let routes = std::fs::read_to_string(chilpa_dirs::ipv4_routes()).ok()?;
    let Some(interface) = interface_of(&routes, source) else {
        // An address no link of the main table holds: a VPN that routes by
        // rules of its own, as Tailscale does. That address stands for it.
        return Some(format!("via {source}"));
    };
    let hardware = std::fs::read_to_string(chilpa_dirs::interface_hardware(&interface)?).ok()?;
    let neighbors = || std::fs::read_to_string(chilpa_dirs::ipv4_neighbors()).ok();
    let mark = |neighbors: &str| mark_on(&interface, &hardware, &routes, neighbors, *to.ip());
    mark(&neighbors()?).or_else(|| {
        // Nothing of the account goes: a connection opened and closed.
        let _ = TcpStream::connect_timeout(&SocketAddr::V4(to), KNOCK);
        mark(&neighbors()?)
    })
}

#[cfg(all(not(test), not(any(target_os = "linux", target_os = "android"))))]
fn read(_: &str) -> Option<String> {
    None
}

/// Where a request to `address` goes: its host, resolved as the request
/// resolves it (the first address given), and its port.
#[cfg(all(not(test), any(target_os = "linux", target_os = "android")))]
fn target(address: &str) -> Option<std::net::SocketAddr> {
    use std::net::ToSocketAddrs;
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
    (host, port).to_socket_addrs().ok()?.next()
}

/// The address this machine sends from toward `to`, as the kernel routes
/// it, its rules included: a socket is connected, and nothing is sent.
#[cfg(all(not(test), any(target_os = "linux", target_os = "android")))]
fn leaves_from(to: std::net::SocketAddrV4) -> Option<Ipv4Addr> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect(to).ok()?;
    match socket.local_addr().ok()? {
        std::net::SocketAddr::V4(local) => Some(*local.ip()),
        std::net::SocketAddr::V6(_) => None,
    }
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

/// The first hop toward `to` out of `interface`: the router of the route
/// that takes it, or `to` itself when that route is on the link.
pub(crate) fn hop(text: &str, interface: &str, to: Ipv4Addr) -> Option<Ipv4Addr> {
    let route = routes(text).filter(|route| route.interface == interface && route.holds(to)).max_by_key(Route::rank)?;
    Some(route.gateway.unwrap_or(to))
}

/// The hardware address of `hop` on `interface`, from the kernel's
/// neighbors, when it is known.
pub(crate) fn neighbor(text: &str, hop: Ipv4Addr, interface: &str) -> Option<String> {
    text.lines().skip(1).find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let &[address, _, flags, hardware, _, device] = fields.as_slice() else { return None };
        let complete = u32::from_str_radix(flags.trim_start_matches("0x"), 16).is_ok_and(|flags| flags & COMPLETE != 0);
        let known = complete && hardware.split(':').any(|byte| byte != "00");
        (known && device == interface && address.parse::<Ipv4Addr>() == Ok(hop)).then(|| hardware.to_ascii_lowercase())
    })
}

/// The mark of a request to `to` out of `interface`, whose hardware address
/// is `hardware` as the system writes it: the interface's name when it has
/// none, the first hop's hardware address otherwise.
pub(crate) fn mark_on(interface: &str, hardware: &str, routes: &str, neighbors: &str, to: Ipv4Addr) -> Option<String> {
    let hardware = hardware.trim();
    if hardware.split(':').all(|byte| byte.is_empty() || byte == "00") {
        return Some(format!("interface {interface}"));
    }
    neighbor(neighbors, hop(routes, interface, to)?, interface)
}

#[cfg(test)]
mod tests;
