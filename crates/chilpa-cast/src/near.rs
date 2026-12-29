//! The network a renderer shares with this machine.
//!
//! A VPN that carries routes to the home network can come before the network
//! itself: the way to a renderer in the same room then starts at the
//! tunnel's address, which the renderer cannot reach. A renderer on a
//! network this machine is on is given the address it has there.

use std::net::{IpAddr, Ipv4Addr, TcpListener};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Near {
    pub address: IpAddr,
    pub interface: String,
}

impl Near {
    /// Keeps the answers of a server on this network, which would otherwise
    /// leave by the tunnel. Without it, the address alone may be enough.
    pub fn keep(&self, listener: &TcpListener) {
        #[cfg(target_os = "linux")]
        if let Err(error) = socket2::SockRef::from(listener).bind_device(Some(self.interface.as_bytes())) {
            crate::trace::event("cast.http", "interface_not_kept", format_args!("error={}", crate::trace::redact(&error.to_string())));
        }
        #[cfg(not(target_os = "linux"))]
        let _ = listener;
    }
}

/// The interface on the renderer's own network, when the routing table
/// starts the way to it somewhere else.
pub(crate) fn beside(renderer: IpAddr, routed: IpAddr) -> Option<Near> {
    let networks: Vec<_> = if_addrs::get_if_addrs().unwrap_or_default().into_iter().filter_map(|interface| match interface.addr {
        if_addrs::IfAddr::V4(at) => Some((interface.name, at.ip, at.netmask)),
        if_addrs::IfAddr::V6(_) => None,
    }).collect();
    among(renderer, routed, &networks)
}

fn among(renderer: IpAddr, routed: IpAddr, networks: &[(String, Ipv4Addr, Ipv4Addr)]) -> Option<Near> {
    let (IpAddr::V4(renderer), IpAddr::V4(routed)) = (renderer, routed) else { return None };
    if renderer.is_loopback() || routed.is_loopback() || renderer.is_link_local() { return None; }
    // A tunnel's own address is a network of one.
    let shares = |ip: Ipv4Addr, mask: Ipv4Addr| u32::from(mask) != u32::MAX && u32::from(mask) != 0
        && u32::from(ip) & u32::from(mask) == u32::from(renderer) & u32::from(mask);
    let mut near: Vec<_> = networks.iter().filter(|(_, ip, mask)| shares(*ip, *mask)).collect();
    if near.iter().any(|(_, ip, _)| *ip == routed) { return None; }
    near.sort_by_key(|(_, _, mask)| std::cmp::Reverse(u32::from(*mask)));
    near.first().map(|(interface, ip, _)| Near { address: (*ip).into(), interface: interface.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn networks() -> Vec<(String, Ipv4Addr, Ipv4Addr)> {
        [("lo", "127.0.0.1", "255.0.0.0"), ("tailscale0", "100.118.236.114", "255.255.255.255"), ("br0", "192.168.0.9", "255.255.0.0"), ("wlan0", "192.168.1.20", "255.255.255.0")]
            .into_iter().map(|(name, ip, mask)| (name.to_string(), ip.parse().unwrap(), mask.parse().unwrap())).collect()
    }
    fn at(renderer: &str, routed: &str) -> Option<String> {
        among(renderer.parse().unwrap(), routed.parse().unwrap(), &networks()).map(|near| format!("{} {}", near.interface, near.address))
    }

    #[test]
    fn a_renderer_in_the_same_network_is_not_sent_through_a_tunnel() {
        assert_eq!(at("192.168.1.50", "100.118.236.114").as_deref(), Some("wlan0 192.168.1.20"));
    }

    #[test]
    fn the_routing_table_is_right_everywhere_else() {
        assert_eq!(at("192.168.1.50", "192.168.1.20"), None);
        assert_eq!(at("192.168.1.50", "192.168.0.9"), None, "another interface of the same network");
        assert_eq!(at("100.70.1.2", "100.118.236.114"), None, "a renderer at the other end of the tunnel");
        assert_eq!(at("127.0.0.1", "127.0.0.1"), None);
        assert_eq!(at("::1", "::1"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_server_kept_to_an_interface_still_answers_on_it() {
        use std::io::{Read, Write};
        let listener = TcpListener::bind("0.0.0.0:0").unwrap();
        Near { address: Ipv4Addr::LOCALHOST.into(), interface: "lo".into() }.keep(&listener);
        assert_eq!(socket2::SockRef::from(&listener).device().unwrap().as_deref(), Some(b"lo".as_slice()));
        let port = listener.local_addr().unwrap().port();
        let asks = std::thread::spawn(move || {
            let mut said = String::new();
            std::net::TcpStream::connect(("127.0.0.1", port)).unwrap().read_to_string(&mut said).unwrap();
            said
        });
        listener.accept().unwrap().0.write_all(b"here").unwrap();
        assert_eq!(asks.join().unwrap(), "here");
    }
}
