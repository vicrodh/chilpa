//! The kernel's tables as a desktop writes them, in `tests/answers/network`:
//! one wired link with its router and a NAS at home, the same addresses at
//! a café, a link with no router, a WireGuard tunnel and a ZeroTier TAP
//! device; routers whose address is shared or a virtual machine's; WSL; and
//! a USB dock's link, whose folder went with the dock.

use super::*;
use std::cell::Cell;

/// The NAS at home, on the link: its router and itself.
pub(crate) const HOME: &str = "a4:2b:b0:11:22:33+00:11:32:aa:bb:cc";

/// The router at home, which alone marks a server behind it.
const ROUTER: &str = "a4:2b:b0:11:22:33";

/// The machine at the NAS's address at a café, and the café's router.
pub(crate) const CAFE: &str = "0c:c4:7a:99:88:77+52:54:00:12:34:56";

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

/// A ZeroTier network: a TAP device, with a hardware address of its own.
fn from_tap(_: SocketAddrV4) -> Option<Ipv4Addr> {
    Some(Ipv4Addr::new(10, 147, 17, 5))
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

/// How many knocks this thread sent since it last asked.
pub(crate) fn knocks() -> usize {
    KNOCKS.with(|knocks| knocks.replace(0))
}

/// The mark of a request to `to`, in a look of its own.
fn mark_with(system: &System, to: SocketAddr) -> Mark {
    Look::at(system.clone()).of(to)
}

fn locate_among(system: &System, addresses: &[SocketAddr]) -> Result<(Vec<SocketAddr>, String), Mark> {
    Look::at(system.clone()).locate_among(addresses)
}

fn tables(routes: &str, neighbors: &str, source: fn(SocketAddrV4) -> Option<Ipv4Addr>) -> System {
    System {
        routes: fixture(routes),
        neighbors: fixture(neighbors),
        interfaces: fixture("net"),
        version: fixture("version"),
        source,
        knock: counted,
        patience: Duration::ZERO,
    }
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

/// At home, with the router silent, each look waiting `patience` for it.
pub(crate) fn router_silent(patience: Duration) -> System {
    System { patience, ..tables("route", "arp-lab", from_lan) }
}

fn at(text: &str) -> SocketAddr {
    text.parse().unwrap()
}

#[test]
fn a_server_on_the_link_is_marked_by_its_router_and_by_itself() {
    assert_eq!(mark_with(&home(), at("192.168.1.20:4533")), Mark::Read(HOME.into()), "a new card in the NAS asks for a new sign-in");
    assert_eq!(mark_with(&home(), at("203.0.113.4:80")), Mark::Read(ROUTER.into()), "behind the router, the router alone");
    assert_eq!(mark_with(&cafe(), at("192.168.1.20:4533")), Mark::Read(CAFE.into()), "the same address on another network");
}

#[test]
fn a_link_without_a_router_marks_the_server_itself() {
    let lab = tables("route-no-router", "arp-lab", from_lan);
    assert_eq!(mark_with(&lab, at("192.168.1.20:4533")), Mark::Read("00:11:32:aa:bb:cc".into()));
    assert_eq!(mark_with(&lab, at("203.0.113.4:80")), Mark::Unanswered, "no route goes there");
}

#[test]
fn a_way_out_that_cannot_say_its_network_has_no_mark() {
    assert_eq!(mark_with(&home_from(from_tunnel_subnet), at("10.8.0.1:4533")), Mark::Tunnel, "an interface with no hardware address");
    assert_eq!(mark_with(&home_from(from_overlay_network), at("192.168.1.20:4533")), Mark::Tunnel, "an address no link holds");
    assert_eq!(mark_with(&home_from(from_tap), at("10.147.17.9:4533")), Mark::Tunnel, "a TAP device");
    for (neighbors, what) in [("arp-vrrp", "a router address several routers share"), ("arp-vm", "a virtual machine's gateway")] {
        let shared = tables("route", neighbors, from_lan);
        assert_eq!(mark_with(&shared, at("192.168.1.20:4533")), Mark::Tunnel, "{what}, on the link");
        assert_eq!(mark_with(&shared, at("203.0.113.4:80")), Mark::Tunnel, "{what}, behind it");
    }
}

#[test]
fn the_tables_of_linux_under_windows_are_not_read() {
    let under_windows = System { version: fixture("version-wsl"), ..home() };
    assert_eq!(mark_with(&under_windows, at("192.168.1.20:4533")), Mark::Unreadable);
    assert_eq!(mark_with(&under_windows, at("127.0.0.1:4533")), Mark::Read("loopback".into()), "this machine is still itself");
}

#[test]
fn a_server_that_does_not_answer_is_unanswered_after_one_knock() {
    let lab = tables("route-no-router", "arp-lab", from_lan);
    KNOCKS.with(|knocks| knocks.set(0));
    assert_eq!(mark_with(&lab, at("192.168.1.30:4533")), Mark::Unanswered, "an entry still being resolved");
    assert_eq!(mark_with(&lab, at("192.168.1.40:4533")), Mark::Unanswered, "no entry");
    assert_eq!(KNOCKS.with(Cell::get), 2, "one knock each");
    assert_eq!(mark_with(&home(), at("192.168.1.40:4533")), Mark::Unanswered, "the router is known, the server is not");
    assert_eq!(KNOCKS.with(Cell::get), 3, "only the one missing is knocked at");
    assert_eq!(mark_with(&home_from(nowhere), at("192.168.1.20:4533")), Mark::Unanswered, "no route at all");
}

thread_local! {
    /// A test's own neighbors file, and the table in it once the link
    /// answered a knock at 192.168.1.40.
    static ANSWERS: RefCell<Option<(PathBuf, String)>> = const { RefCell::new(None) };
}

/// A knock the link answers at once, for 192.168.1.40 alone.
fn forty_answers(hop: Ipv4Addr) {
    counted(hop);
    if hop == Ipv4Addr::new(192, 168, 1, 40) {
        ANSWERS.with(|answers| {
            if let Some((file, table)) = answers.borrow().as_ref() {
                std::fs::write(file, table).unwrap();
            }
        });
    }
}

#[test]
fn a_neighbor_first_knocked_at_once_the_deadline_passed_is_still_read_again() {
    // The name's first address is silent and uses the look's deadline up;
    // the second answers its knock at once, and is read again for it.
    let lab = std::fs::read_to_string(fixture("arp-lab")).unwrap();
    let file = std::env::temp_dir().join(format!("chilpa-network-mark-{}-first-answer", std::process::id()));
    std::fs::write(&file, &lab).unwrap();
    let answered = format!("{}\n192.168.1.40     0x1         0x2         00:11:32:dd:ee:ff     *        eth0\n", lab.trim_end());
    ANSWERS.with(|answers| *answers.borrow_mut() = Some((file.clone(), answered)));
    let answering = System { neighbors: file.clone(), knock: forty_answers, patience: Duration::from_millis(50), ..tables("route-no-router", "arp-lab", from_lan) };
    let found = locate_among(&answering, &[at("192.168.1.30:4533"), at("192.168.1.40:4533")]);
    ANSWERS.with(|answers| *answers.borrow_mut() = None);
    std::fs::remove_file(&file).ok();
    assert_eq!(found, Ok((vec![at("192.168.1.40:4533")], "00:11:32:dd:ee:ff".into())), "the second address, once it answered");
}

#[test]
fn tables_that_cannot_be_read_say_so() {
    assert_eq!(mark_with(&tables("missing", "arp-home", from_lan), at("192.168.1.20:4533")), Mark::Unreadable);
    assert_eq!(mark_with(&tables("route", "missing", from_lan), at("192.168.1.20:4533")), Mark::Unreadable);
    use_system(None);
    assert_eq!(locate("http://192.168.1.20:4533"), Err(Mark::Unreadable), "a system with no tables to read");
}

#[test]
fn a_link_gone_while_it_is_read_is_unanswered_and_tables_that_are_not_there_are_unreadable() {
    // The routes name the dock's link, unplugged before its folder was read:
    // the next window reads the tables without it.
    assert_eq!(mark_with(&tables("route-unplugged", "arp-home", from_lan), at("192.168.1.20:4533")), Mark::Unanswered);
    let no_interfaces = System { interfaces: fixture("missing"), ..home() };
    assert_eq!(mark_with(&no_interfaces, at("192.168.1.20:4533")), Mark::Unreadable, "no folder of interfaces at all");
}

#[test]
fn this_machine_is_marked_as_itself_in_either_family() {
    for address in ["127.0.0.1:4533", "[::1]:4533", "192.168.1.10:4533"] {
        assert_eq!(mark_with(&home(), at(address)), Mark::Read("loopback".into()), "{address}");
    }
    assert_eq!(mark_with(&home(), at("[fd12::5]:4533")), Mark::NoIpv4, "another machine over IPv6");
}

#[test]
fn this_machine_is_reached_by_every_address_it_has_ipv4_first() {
    // `localhost` as a resolver may give it: a server that listens on
    // 127.0.0.1 alone is still reached.
    let named = [at("[::1]:4533"), at("127.0.0.1:4533")];
    assert_eq!(locate_among(&home(), &named), Ok((vec![named[1], named[0]], "loopback".into())));
    assert_eq!(locate_among(&home(), &named[..1]), Ok((named[..1].to_vec(), "loopback".into())));
    // Another machine is reached by the one address its network was read for.
    let lan = [at("192.168.1.20:4533"), at("[::1]:4533")];
    assert_eq!(locate_among(&home(), &lan), Ok((vec![lan[0]], HOME.into())));
}

#[test]
fn of_several_addresses_the_first_whose_network_reads_is_the_one() {
    let found = [at("[fd12::5]:4533"), at("192.168.1.40:4533"), at("192.168.1.20:4533")];
    assert_eq!(locate_among(&home(), &found[1..]), Ok((vec![found[2]], HOME.into())), "the one asleep is passed over");
    assert_eq!(locate_among(&home(), &found[1..2]), Err(Mark::Unanswered));
    assert_eq!(usable(found.to_vec()), Ok(found[1..].to_vec()), "IPv6 is not read");
    assert_eq!(usable(vec![at("[::1]:4533"), at("127.0.0.1:4533")]), Ok(vec![at("[::1]:4533"), at("127.0.0.1:4533")]), "this machine in either family");
    assert_eq!(usable(vec![found[0]]), Err(Mark::NoIpv4));
    assert_eq!(usable(Vec::new()), Err(Mark::Unanswered));
}

#[test]
fn an_address_is_read_with_its_port() {
    assert_eq!(addresses("http://192.168.1.20:4533"), Ok(vec![at("192.168.1.20:4533")]));
    assert_eq!(addresses("http://192.168.1.20/music"), Ok(vec![at("192.168.1.20:80")]));
    assert_eq!(addresses("https://192.168.1.20"), Ok(vec![at("192.168.1.20:443")]));
    assert_eq!(addresses("http://[::1]:4533"), Ok(vec![at("[::1]:4533")]));
    assert_eq!(addresses("http://[fd12::5]:4533"), Err(Mark::NoIpv4));
    assert_eq!(addresses("http://"), Err(Mark::Unanswered));
    assert!(addresses("http://localhost:4533").is_ok_and(|found| found.iter().all(|to| to.ip().is_loopback() && to.port() == 4533)));
    use_system(Some(home()));
    assert_eq!(locate("http://192.168.1.20:4533"), Ok((vec![at("192.168.1.20:4533")], HOME.into())));
    assert_eq!(resolved("http://[fd12::5]:4533"), Ok(vec![at("[fd12::5]:4533")]), "every family, before what is read is kept");
    test_names::resolve("Music.Home.Arpa", 4533, vec![at("[fd12::5]:4533"), at("192.168.1.20:4533")]);
    assert_eq!(addresses("http://music.home.arpa:4533"), Ok(vec![at("192.168.1.20:4533")]));
    test_names::resolve("asleep.home.arpa", 4533, Vec::new());
    assert_eq!(resolved("http://asleep.home.arpa:4533"), Err(Mark::Unanswered), "a name that does not resolve");
}

#[test]
fn a_name_that_did_not_resolve_is_asked_about_again_by_the_next_request() {
    // Asleep for the first request and awake for the next: a failure kept
    // would fail the next too, as it failed both tries of a track's window.
    test_names::resolve_in_turn("dozing.home.arpa", 4533, vec![Vec::new(), vec![at("192.168.1.20:4533")]]);
    assert_eq!(resolved("http://dozing.home.arpa:4533"), Err(Mark::Unanswered), "asleep");
    assert_eq!(resolved("http://dozing.home.arpa:4533"), Ok(vec![at("192.168.1.20:4533")]), "asked again, awake");
}

#[test]
fn routes_that_refuse_or_are_down_are_not_taken() {
    let text = std::fs::read_to_string(fixture("route")).unwrap();
    assert_eq!(interface_of(&text, Ipv4Addr::new(192, 168, 1, 10)).as_deref(), Some("eth0"));
    assert_eq!(interface_of(&text, Ipv4Addr::new(172, 16, 0, 9)), None, "a refused route");
    assert_eq!(interface_of(&text, Ipv4Addr::new(172, 20, 0, 9)), None, "a route that is down");
    assert_eq!(hops("", "eth0", Ipv4Addr::new(192, 168, 1, 20)), (None, None), "an empty table");
    let neighbors = std::fs::read_to_string(fixture("arp-home")).unwrap();
    assert_eq!(neighbor(&neighbors, Ipv4Addr::new(192, 168, 1, 20), "wlan0"), None, "the same address on another link");
}
