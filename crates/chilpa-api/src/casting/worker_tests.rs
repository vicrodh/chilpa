use super::*;

#[test]
fn a_new_control_discards_old_snapshots_but_keeps_completion_and_errors() {
    let (orders, _rx) = mpsc::channel();
    let (events, rx) = mpsc::channel();
    let worker = Worker {
        orders, events: rx, sequence: AtomicU64::new(4), latest: Arc::new(AtomicU64::new(2)),
        connection: Arc::new(AtomicU64::new(1)), thread: None,
    };
    events.send((1, 2, 3, Event::Status(Status::default(), 0))).unwrap();
    events.send((1, 2, 3, Event::Ended)).unwrap();
    events.send((1, 2, 3, Event::Failed("load rejected".into()))).unwrap();
    events.send((0, 2, 4, Event::Disconnected)).unwrap();
    events.send((1, 2, 4, Event::Status(Status::default(), 0))).unwrap();
    let received = worker.poll();
    assert_eq!(received.len(), 3);
    assert!(matches!(received[0], (2, Event::Ended)));
    assert!(matches!(received[1], (2, Event::Failed(_))));
    assert!(matches!(received[2], (2, Event::Status(..))));
}

#[test]
fn a_cast_receiver_that_never_asked_for_the_track_did_not_reach_this_computer() {
    let server = MediaServer::start("127.0.0.1:9".parse().unwrap()).unwrap();
    let (before, port) = (server.requests(), server.address().port());
    let unsupported = chilpa_cast::Error::Unsupported;
    assert_eq!(not_reached(unsupported.clone(), Kind::Chromecast, &server, before), chilpa_cast::Error::NotReached(port));
    assert_eq!(not_reached(unsupported.clone(), Kind::Dlna, &server, before), unsupported, "a DLNA renderer fails before it fetches");
    assert_eq!(not_reached(unsupported.clone(), Kind::Bluos, &server, before), unsupported, "a format refused before any request");
    assert_eq!(not_reached(chilpa_cast::Error::Silent, Kind::Bluos, &server, before), chilpa_cast::Error::NotReached(port));
    assert_eq!(not_reached(chilpa_cast::Error::Network, Kind::Chromecast, &server, before), chilpa_cast::Error::Network);
    // A receiver that asked, for anything, reached it: the format stands.
    let mut socket = std::net::TcpStream::connect(server.address()).unwrap();
    std::io::Write::write_all(&mut socket, b"HEAD /audio/x/1 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").unwrap();
    std::io::Read::read_to_end(&mut socket, &mut Vec::new()).unwrap();
    assert_eq!(server.requests(), before + 1);
    assert_eq!(not_reached(unsupported.clone(), Kind::Chromecast, &server, before), unsupported);
}
