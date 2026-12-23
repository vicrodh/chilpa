//! LSDP, the discovery BluOS players answer where multicast does not get
//! through: small UDP broadcasts on port 11430, as the appendix of the
//! Custom Integration API 1.7 lays them out.
use std::{collections::BTreeSet, net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket}, sync::atomic::{AtomicBool, Ordering}, time::{Duration, Instant}};

pub const PORT: u16 = 11430;
const PLAYER: u16 = 0x0001;
/// A further player of a multi-zone device.
const ZONE: u16 = 0x0003;
/// When a search asks, in seconds since it began.
const ASKS: [u64; 7] = [0, 1, 2, 3, 5, 7, 10];
const COLLISION: u64 = 250;
/// The most players one search keeps.
pub const LIMIT: usize = 128;

/// Asks for players, answered to everybody (`Q`) and to the asker (`R`): the
/// second reaches a socket that could not have the port.
pub fn query() -> Vec<u8> {
    let mut packet = vec![6, b'L', b'S', b'D', b'P', 1];
    for kind in [b'Q', b'R'] {
        packet.extend([7, kind, 2]);
        packet.extend(PLAYER.to_be_bytes());
        packet.extend(ZONE.to_be_bytes());
    }
    packet
}

/// Bytes read in order, never past their end.
struct Bytes<'a>(&'a [u8]);
impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        if self.0.len() < count { return None; }
        let (head, rest) = self.0.split_at(count);
        self.0 = rest;
        Some(head)
    }
    fn byte(&mut self) -> Option<u8> { self.take(1).map(|b| b[0]) }
    fn sized(&mut self) -> Option<&'a [u8]> { let count = self.byte()?; self.take(count.into()) }
}

/// The players a packet from `sender` announces. A device names only itself:
/// an announcement for another address is left out, and so is everything
/// after a block that does not hold together.
pub fn announced(packet: &[u8], sender: IpAddr) -> Vec<SocketAddr> {
    let mut found = Vec::new();
    let mut bytes = Bytes(packet);
    let Some(length) = bytes.byte() else { return found };
    let Some(header) = usize::from(length).checked_sub(1).and_then(|rest| bytes.take(rest)) else { return found };
    if header.len() < 5 || &header[..4] != b"LSDP" || header[4] != 1 { return found; }
    while let Some(length) = bytes.byte() {
        let Some(block) = usize::from(length).checked_sub(1).and_then(|rest| bytes.take(rest)) else { break };
        if block.first() == Some(&b'A') { announcement(&block[1..], sender, &mut found); }
    }
    found
}
fn announcement(block: &[u8], sender: IpAddr, found: &mut Vec<SocketAddr>) -> Option<()> {
    let mut bytes = Bytes(block);
    bytes.sized()?;
    let address = IpAddr::V4(Ipv4Addr::from(<[u8; 4]>::try_from(bytes.sized()?).ok()?));
    if address != sender { return None; }
    for _ in 0..bytes.byte()? {
        let class = bytes.take(2)?;
        let class = u16::from_be_bytes([class[0], class[1]]);
        let mut port = crate::DEFAULT_PORT;
        for _ in 0..bytes.byte()? {
            let (key, value) = (bytes.sized()?, bytes.sized()?);
            if key.eq_ignore_ascii_case(b"port") { port = std::str::from_utf8(value).ok()?.trim().parse().ok()?; }
        }
        if matches!(class, PLAYER | ZONE) { found.push(SocketAddr::new(address, port)); }
    }
    Some(())
}

/// Every broadcast address of this computer now, and the general one.
fn everywhere() -> Vec<SocketAddr> {
    let mut to = BTreeSet::from([Ipv4Addr::BROADCAST]);
    for interface in if_addrs::get_if_addrs().unwrap_or_default() {
        if let if_addrs::IfAddr::V4(v4) = interface.addr {
            if !v4.ip.is_loopback() { to.insert(Ipv4Addr::from(u32::from(v4.ip) | !u32::from(v4.netmask))); }
        }
    }
    to.into_iter().map(|ip| SocketAddr::new(ip.into(), PORT)).collect()
}

/// The port of the protocol, shared with whoever else on this computer
/// listens there; any other when it cannot be had.
fn socket() -> std::io::Result<UdpSocket> {
    let shared = || -> std::io::Result<UdpSocket> {
        let socket = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, None)?;
        socket.set_reuse_address(true)?;
        #[cfg(unix)]
        socket.set_reuse_port(true)?;
        socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT)).into())?;
        Ok(socket.into())
    };
    let socket = shared().or_else(|_| UdpSocket::bind("0.0.0.0:0"))?;
    socket.set_broadcast(true)?;
    Ok(socket)
}

/// Players as they announce themselves, each once, until the window ends,
/// `running` clears or `found` returns false.
pub fn search(window: Duration, running: &AtomicBool, found: &mut dyn FnMut(SocketAddr) -> bool) -> std::io::Result<()> {
    ask(&socket()?, &everywhere, window, running, found)
}
/// `search` over a given socket. Where to ask is read again each time: an
/// interface may come up in the middle of a search.
pub fn ask(socket: &UdpSocket, to: &dyn Fn() -> Vec<SocketAddr>, window: Duration, running: &AtomicBool, found: &mut dyn FnMut(SocketAddr) -> bool) -> std::io::Result<()> {
    socket.set_read_timeout(Some(Duration::from_millis(100)))?;
    let began = Instant::now();
    let jitter = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| u64::from(t.subsec_nanos()) % COLLISION);
    let (packet, mut asked, mut seen) = (query(), 0, BTreeSet::new());
    let mut buffer = vec![0; 65_535];
    while running.load(Ordering::Acquire) && began.elapsed() < window && seen.len() < LIMIT {
        if ASKS.get(asked).is_some_and(|at| began.elapsed() >= Duration::from_millis(at * 1000 + jitter)) {
            asked += 1;
            // One network that refuses the packet says nothing of the others.
            for address in to() { let _ = socket.send_to(&packet, address); }
        }
        match socket.recv_from(&mut buffer) {
            Ok((count, sender)) => for player in announced(&buffer[..count], sender.ip()) {
                if seen.len() < LIMIT && seen.insert(player) && !found(player) { return Ok(()); }
            },
            Err(error) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            // An unreachable address reported back on the socket; not the end of it.
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    Ok(())
}

/// The packet a player at `address` announces `ports` with.
#[cfg(any(test, feature = "simulated"))]
pub fn announcement_of(address: Ipv4Addr, records: &[(u16, u16)]) -> Vec<u8> {
    let mut block = vec![b'A', 6, 0, 0, 0x5e, 0, 0x53, 1, 4];
    block.extend(address.octets());
    block.push(records.len() as u8);
    for (class, port) in records {
        let port = port.to_string();
        block.extend(class.to_be_bytes());
        block.extend([2, 4]); block.extend(b"name"); block.push(4); block.extend(b"Test");
        block.push(4); block.extend(b"port"); block.push(port.len() as u8); block.extend(port.as_bytes());
    }
    let mut packet = vec![6, b'L', b'S', b'D', b'P', 1, block.len() as u8 + 1];
    packet.extend(block);
    packet
}

#[cfg(test)]
mod tests {
    use super::*;
    const PLAYER_IP: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 7);

    #[test]
    fn players_and_zones_are_read_and_pair_halves_and_hubs_are_not() {
        let packet = announcement_of(PLAYER_IP, &[(1, 11000), (3, 11010), (6, 11000), (8, 11000)]);
        assert_eq!(announced(&packet, PLAYER_IP.into()), ["192.0.2.7:11000".parse().unwrap(), "192.0.2.7:11010".parse().unwrap()]);
    }
    #[test]
    fn a_device_names_only_itself() {
        let packet = announcement_of(PLAYER_IP, &[(1, 11000)]);
        assert!(announced(&packet, "192.0.2.8".parse().unwrap()).is_empty());
    }
    #[test]
    fn unknown_blocks_are_passed_over_and_no_cut_packet_is_read_past_its_end() {
        let packet = announcement_of(PLAYER_IP, &[(1, 11000)]);
        let mut longer = packet[..6].to_vec();
        longer.extend([4, b'Z', 9, 9]);
        longer.extend(&packet[6..]);
        assert_eq!(announced(&longer, PLAYER_IP.into()).len(), 1);
        for end in 0..packet.len() { assert!(announced(&packet[..end], PLAYER_IP.into()).is_empty(), "cut at {end}"); }
        for at in 0..packet.len() { for value in [0, 1, 255] { let mut broken = packet.clone(); broken[at] = value; announced(&broken, PLAYER_IP.into()); } }
        assert!(announced(b"\x06HTTP\x01", PLAYER_IP.into()).is_empty());
    }
    #[test]
    fn a_question_is_answered_over_a_socket_once_per_player() {
        let player = UdpSocket::bind("127.0.0.1:0").unwrap();
        let at = player.local_addr().unwrap();
        let answering = std::thread::spawn(move || {
            let mut buffer = [0; 64];
            let (count, asker) = player.recv_from(&mut buffer).unwrap();
            assert_eq!(&buffer[..count], &query()[..]);
            for _ in 0..3 { player.send_to(&announcement_of(Ipv4Addr::LOCALHOST, &[(1, 11000)]), asker).unwrap(); }
        });
        let mut players = Vec::new();
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        ask(&socket, &|| vec![at], Duration::from_millis(900), &AtomicBool::new(true), &mut |found| { players.push(found); true }).unwrap();
        answering.join().unwrap();
        assert_eq!(players, ["127.0.0.1:11000".parse().unwrap()]);
    }
}
