//! Where common renderers keep their description, for one that does not
//! answer a search sent to it alone. A guess, tried last.
use std::{net::{IpAddr, SocketAddr, TcpStream}, time::Duration};

/// Tried in turn on a port typed by hand.
pub(crate) const PATHS: [&str; 8] = ["/description.xml", "/MediaRenderer/desc.xml", "/xml/device_description.xml", "/dmr.xml", "/dmr", "/upnp/desc/aios_device/aios_device.xml", "/device.xml", "/"];

const PLACES: [(u16, &str); 8] = [
    (49152, "/description.xml"), (49153, "/description.xml"), (49154, "/description.xml"),
    (49154, "/MediaRenderer/desc.xml"), (1400, "/xml/device_description.xml"), (9197, "/dmr"),
    (52323, "/dmr.xml"), (60006, "/upnp/desc/aios_device/aios_device.xml"),
];

/// Whether a port takes a connection.
pub(crate) fn takes(ip: IpAddr, port: u16, limit: Duration) -> bool {
    let limit = limit.clamp(Duration::from_millis(1), Duration::from_millis(1500));
    TcpStream::connect_timeout(&SocketAddr::new(ip, port), limit).is_ok()
}

/// The places whose port takes a connection. All are tried at once, and on
/// the one machine that was typed.
pub(crate) fn open(ip: IpAddr, limit: Duration) -> Vec<(u16, &'static str)> {
    let mut ports: Vec<u16> = PLACES.iter().map(|(port, _)| *port).collect();
    ports.sort_unstable(); ports.dedup();
    let open: Vec<u16> = std::thread::scope(|scope| {
        let tries: Vec<_> = ports.iter().map(|port| scope.spawn(move || takes(ip, *port, limit).then_some(*port))).collect();
        tries.into_iter().filter_map(|tried| tried.join().ok().flatten()).collect()
    });
    PLACES.into_iter().filter(|(port, _)| open.contains(port)).collect()
}
