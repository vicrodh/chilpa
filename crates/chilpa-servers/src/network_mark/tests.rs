//! The kernel's tables as a desktop writes them, in `tests/answers/network`:
//! one wired link with its router at home, the same addresses behind
//! another router at a café, a link with no router, and a WireGuard tunnel.

use super::*;
use std::cell::Cell;

/// The router at home, which marks the home network.
pub(crate) const HOME: &str = "a4:2b:b0:11:22:33";

/// The router at the café.
pub(crate) const CAFE: &str = "0c:c4:7a:99:88:77";

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/answers/network").join(name)
}

fn from_lan(_: SocketAddrV4) -> Option<Ipv4Addr> {
    Some(Ipv4Addr::new(192, 168, 1, 10))
}

/// A WireGuard interface, whose subnet the main table holds.
fn from_tunnel_subnet(_: SocketAddrV4) -> Option<Ipv4Addr> {
    Some(Ipv4Addr::new(10, 8, 0, 2))
}

/// A tunnel that routes by rules of its own: no link of the main table
/// holds the address it sends from.
pub(crate) fn from_overlay_network(_: SocketAddrV4) -> Option<Ipv4Addr> {
    Some(Ipv4Addr::new(100, 101, 102, 103))
}

pub(crate) fn nowhere(_: SocketAddrV4) -> Option<Ipv4Addr> {
    None
}

thread_local! {
    static KNOCKS: Cell<usize> = const { Cell::new(0) };
}

fn counted(_: Ipv4Addr) {
    KNOCKS.with(|knocks| knocks.set(knocks.get() + 1));
}

fn tables(routes: &str, neighbors: &str, source: fn(SocketAddrV4) -> Option<Ipv4Addr>) -> System {
    System { routes: fixture(routes), neighbors: fixture(neighbors), interfaces: fixture("net"), source, knock: counted, patience: Duration::ZERO }
}

/// The desktop at home.
pub(crate) fn home() -> System {
    tables("route", "arp-home", from_lan)
}

/// The same desktop at the café, whose network uses the same addresses.
pub(crate) fn cafe() -> System {
    tables("route", "arp-cafe", from_lan)
}

/// At home, but the kernel sends from `source`.
pub(crate) fn home_from(source: fn(SocketAddrV4) -> Option<Ipv4Addr>) -> System {
    tables("route", "arp-home", source)
}

fn at(text: &str) -> SocketAddrV4 {
    text.parse().unwrap()
}

#[test]
fn a_server_is_marked_by_the_router_of_its_link_on_it_or_behind_it() {
    assert_eq!(mark_with(&home(), at("192.168.1.20:4533")), Mark::Read(HOME.into()), "on the link: its router, not its own card");
    assert_eq!(mark_with(&home(), at("203.0.113.4:80")), Mark::Read(HOME.into()), "behind the router");
    assert_eq!(mark_with(&cafe(), at("192.168.1.20:4533")), Mark::Read(CAFE.into()), "the same address on another network");
}

#[test]
fn a_link_without_a_router_marks_the_server_itself() {
    let lab = tables("route-no-router", "arp-lab", from_lan);
    assert_eq!(mark_with(&lab, at("192.168.1.20:4533")), Mark::Read("00:11:32:aa:bb:cc".into()));
    assert_eq!(mark_with(&lab, at("203.0.113.4:80")), Mark::Unanswered, "no route goes there");
}

#[test]
fn a_tunnel_has_no_mark() {
    assert_eq!(mark_with(&home_from(from_tunnel_subnet), at("10.8.0.1:4533")), Mark::Tunnel, "an interface with no hardware address");
    assert_eq!(mark_with(&home_from(from_overlay_network), at("192.168.1.20:4533")), Mark::Tunnel, "an address no link holds");
}

#[test]
fn a_server_that_does_not_answer_is_unanswered_after_one_knock() {
    let lab = tables("route-no-router", "arp-lab", from_lan);
    KNOCKS.with(|knocks| knocks.set(0));
    assert_eq!(mark_with(&lab, at("192.168.1.30:4533")), Mark::Unanswered, "an entry still being resolved");
    assert_eq!(mark_with(&lab, at("192.168.1.40:4533")), Mark::Unanswered, "no entry");
    assert_eq!(KNOCKS.with(Cell::get), 2, "one knock each");
    assert_eq!(mark_with(&home_from(nowhere), at("192.168.1.20:4533")), Mark::Unanswered, "no route at all");
}

#[test]
fn tables_that_cannot_be_read_say_so() {
    assert_eq!(mark_with(&tables("missing", "arp-home", from_lan), at("192.168.1.20:4533")), Mark::Unreadable);
    assert_eq!(mark_with(&tables("route", "missing", from_lan), at("192.168.1.20:4533")), Mark::Unreadable);
    use_system(None);
    assert_eq!(locate("http://192.168.1.20:4533"), Err(Mark::Unreadable), "a system with no tables to read");
}

#[test]
fn this_machine_is_marked_as_itself() {
    assert_eq!(mark_with(&home(), at("127.0.0.1:4533")), Mark::Read("loopback".into()));
    assert_eq!(mark_with(&home(), at("192.168.1.10:4533")), Mark::Read("loopback".into()), "its own address on the link");
}

#[test]
fn an_address_resolves_once_to_ipv4_and_says_which() {
    assert_eq!(resolve("http://192.168.1.20:4533"), Ok(at("192.168.1.20:4533")));
    assert_eq!(resolve("http://192.168.1.20/music"), Ok(at("192.168.1.20:80")));
    assert_eq!(resolve("https://192.168.1.20"), Ok(at("192.168.1.20:443")));
    assert_eq!(resolve("http://[fd12::5]:4533"), Err(Mark::NoIpv4));
    assert_eq!(resolve("http://"), Err(Mark::Unanswered));
    assert_eq!(resolve("http://localhost:4533").map(|to| (to.ip().is_loopback(), to.port())), Ok((true, 4533)), "IPv4 first");
    use_system(Some(home()));
    assert_eq!(locate("http://192.168.1.20:4533"), Ok((at("192.168.1.20:4533"), HOME.into())));
}

#[test]
fn routes_that_refuse_or_are_down_are_not_taken() {
    let text = std::fs::read_to_string(fixture("route")).unwrap();
    assert_eq!(interface_of(&text, Ipv4Addr::new(192, 168, 1, 10)).as_deref(), Some("eth0"));
    assert_eq!(interface_of(&text, Ipv4Addr::new(172, 16, 0, 9)), None, "a refused route");
    assert_eq!(interface_of(&text, Ipv4Addr::new(172, 20, 0, 9)), None, "a route that is down");
    assert_eq!(hop("", "eth0", Ipv4Addr::new(192, 168, 1, 20)), None, "an empty table");
    let neighbors = std::fs::read_to_string(fixture("arp-home")).unwrap();
    assert_eq!(neighbor(&neighbors, Ipv4Addr::new(192, 168, 1, 20), "wlan0"), None, "the same address on another link");
}
