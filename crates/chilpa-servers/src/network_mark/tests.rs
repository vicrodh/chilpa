//! The kernel's tables as a desktop writes them: one wired link with its
//! router, and a VPN interface that brings its own routes.

use super::*;

/// The IPv4 routes of a desktop on 192.168.1.0/24 behind 192.168.1.1, with
/// a VPN on wg0 for 10.8.0.0/24, a refused range and a route that is down.
const ROUTES: &str = "\
Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT
eth0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0
eth0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0
wg0\t0000080A\t00000000\t0001\t0\t0\t0\t00FFFFFF\t0\t0\t0
eth0\t000010AC\t00000000\t0201\t0\t0\t0\t0000FFFF\t0\t0\t0
eth0\t000014AC\t00000000\t0000\t0\t0\t0\t0000FFFF\t0\t0\t0
";

/// Its neighbors: the router and a NAS known, a phone not yet.
const NEIGHBORS: &str = "\
IP address       HW type     Flags       HW address            Mask     Device
192.168.1.1      0x1         0x2         A4:2B:B0:11:22:33     *        eth0
192.168.1.20     0x1         0x2         00:11:32:aa:bb:cc     *        eth0
192.168.1.30     0x1         0x0         00:00:00:00:00:00     *        eth0
";

const WIRED: &str = "3c:7c:3f:01:02:03\n";

fn ip(text: &str) -> Ipv4Addr {
    text.parse().unwrap()
}

#[test]
fn a_server_behind_the_router_is_marked_by_the_router() {
    assert_eq!(interface_of(ROUTES, ip("192.168.1.10")).as_deref(), Some("eth0"));
    assert_eq!(hop(ROUTES, "eth0", ip("203.0.113.4")), Some(ip("192.168.1.1")), "the default route");
    assert_eq!(mark_on("eth0", WIRED, ROUTES, NEIGHBORS, ip("203.0.113.4")).as_deref(), Some("a4:2b:b0:11:22:33"));
}

#[test]
fn a_server_on_the_link_is_marked_by_itself() {
    assert_eq!(hop(ROUTES, "eth0", ip("192.168.1.20")), Some(ip("192.168.1.20")), "the link's own route, not the router");
    assert_eq!(mark_on("eth0", WIRED, ROUTES, NEIGHBORS, ip("192.168.1.20")).as_deref(), Some("00:11:32:aa:bb:cc"));
}

#[test]
fn a_hop_not_resolved_yet_gives_no_mark() {
    assert_eq!(neighbor(NEIGHBORS, ip("192.168.1.30"), "eth0"), None, "an entry still being resolved");
    assert_eq!(neighbor(NEIGHBORS, ip("192.168.1.40"), "eth0"), None, "no entry");
    assert_eq!(neighbor(NEIGHBORS, ip("192.168.1.20"), "wlan0"), None, "the same address on another link");
    assert_eq!(mark_on("eth0", WIRED, ROUTES, NEIGHBORS, ip("192.168.1.40")), None);
}

#[test]
fn no_route_gives_no_mark() {
    let link_only = ROUTES.lines().filter(|line| !line.contains("0101A8C0")).collect::<Vec<_>>().join("\n");
    assert_eq!(hop(&link_only, "eth0", ip("203.0.113.4")), None);
    assert_eq!(mark_on("eth0", WIRED, &link_only, NEIGHBORS, ip("203.0.113.4")), None);
    assert_eq!(interface_of(&link_only, ip("10.0.0.5")), None, "an address no link holds");
    assert_eq!(hop(ROUTES, "eth0", ip("172.16.0.9")), Some(ip("192.168.1.1")), "a refused route is not taken");
    assert_eq!(hop(ROUTES, "eth0", ip("172.20.0.9")), Some(ip("192.168.1.1")), "nor one that is down");
    assert_eq!(hop("", "eth0", ip("192.168.1.20")), None, "an empty table");
}

#[test]
fn a_tunnel_interface_is_marked_by_its_name() {
    assert_eq!(interface_of(ROUTES, ip("10.8.0.2")).as_deref(), Some("wg0"));
    for hardware in ["", "\n", "00:00:00:00", "00:00:00:00:00:00\n"] {
        assert_eq!(mark_on("wg0", hardware, ROUTES, NEIGHBORS, ip("10.8.0.1")).as_deref(), Some("interface wg0"), "{hardware:?}");
    }
}
