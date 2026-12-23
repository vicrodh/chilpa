//! Who is on the network, asked both ways players answer at once: LSDP and
//! mDNS. Either one failing leaves the other.
use crate::{lsdp, Error, Result};
use std::{collections::BTreeSet, net::{IpAddr, SocketAddr}, sync::{atomic::{AtomicBool, Ordering}, mpsc}, time::{Duration, Instant}};

/// Players, and further players of a multi-zone device.
const SERVICES: [&str; 2] = ["_musc._tcp.local.", "_musp._tcp.local."];

/// The address of every player that answers within `window`, in order.
pub fn players(window: Duration, running: &AtomicBool) -> Result<Vec<SocketAddr>> {
    let (sender, found) = mpsc::channel();
    let (heard, resolved) = std::thread::scope(|scope| {
        let mine = sender.clone();
        let lsdp = scope.spawn(move || lsdp::search(window, running, &mut |player| mine.send(player).is_ok()).map_err(|_| Error::Network));
        let resolved = mdns(window, running, &mut |player| sender.send(player).is_ok());
        (lsdp.join().unwrap_or(Err(Error::Network)), resolved)
    });
    if heard.is_err() { resolved?; }
    let players: BTreeSet<_> = found.try_iter().collect();
    Ok(players.into_iter().take(lsdp::LIMIT).collect())
}

fn mdns(window: Duration, running: &AtomicBool, found: &mut dyn FnMut(SocketAddr) -> bool) -> Result<()> {
    let daemon = mdns_sd::ServiceDaemon::new().map_err(|_| Error::Network)?;
    let result = (|| {
        let mut browsing = Vec::new();
        for service in SERVICES { browsing.push(daemon.browse(service).map_err(|_| Error::Network)?); }
        let until = Instant::now() + window;
        let mut kept = 0;
        while running.load(Ordering::Acquire) && Instant::now() < until && kept < lsdp::LIMIT {
            for service in &browsing {
                let Ok(mdns_sd::ServiceEvent::ServiceResolved(info)) = service.recv_timeout(Duration::from_millis(50)) else { continue };
                let Some(ip) = reachable(info.get_addresses().iter().map(|ip| ip.to_ip_addr())) else { continue };
                kept += 1;
                if !found(SocketAddr::new(ip, info.get_port())) { return Ok(()); }
            }
        }
        Ok(())
    })();
    let _ = daemon.shutdown();
    result
}

/// The one address to talk to: IPv4 first, then the lowest. A link-local
/// IPv6 address needs an interface no URL can name, so it is never the one.
fn reachable(addresses: impl Iterator<Item = IpAddr>) -> Option<IpAddr> {
    addresses.filter(|ip| !ip.is_loopback() && !matches!(ip, IpAddr::V6(v6) if v6.segments()[0] & 0xffc0 == 0xfe80))
        .min_by_key(|ip| (ip.is_ipv6(), *ip))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_ipv4_address_is_preferred_and_a_link_local_one_never_used() {
        let of = |list: &[&str]| reachable(list.iter().map(|ip| ip.parse().unwrap()));
        assert_eq!(of(&["fe80::1", "2001:db8::1", "192.0.2.9", "192.0.2.4"]), "192.0.2.4".parse().ok());
        assert_eq!(of(&["fe80::1", "2001:db8::1"]), "2001:db8::1".parse().ok());
        assert_eq!(of(&["fe80::1", "127.0.0.1"]), None);
    }
}
