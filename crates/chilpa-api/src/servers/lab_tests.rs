//! Against a media server on the LAN, when `CHILPA_DLNA_LAB` names its
//! description (`http://<host>:<port>/rootDesc.xml`): a whole sync, read as
//! Chilpa reads it, with the network it uses. Ignored by default:
//! `cargo test -p chilpa-api --lib servers::lab_tests -- --ignored --nocapture`.

use super::net::{client, Network};
use std::time::Instant;

#[test]
#[ignore = "needs a media server on the LAN named by CHILPA_DLNA_LAB"]
fn a_media_server_on_the_lan_is_synced_whole() {
    let Ok(location) = std::env::var("CHILPA_DLNA_LAB") else { return };
    let net = Network;
    let found = chilpa_servers::dlna::describe(&net, &location).expect("its description");
    let server = chilpa_servers::dlna::server(&location, client("lab"), Vec::new(), found.details());
    let started = Instant::now();
    let (mut cursor, mut pages, mut partial, mut skipped) = (None::<String>, 0, false, 0);
    let mut tracks = Vec::new();
    loop {
        let page = chilpa_servers::dlna::page(&net, &server, cursor.as_deref()).expect("a page");
        pages += 1;
        partial |= page.partial;
        skipped += page.skipped;
        tracks.extend(page.tracks);
        match page.next {
            Some(next) => cursor = Some(next),
            None => break,
        }
        assert!(pages < 100_000, "the sync ends");
    }
    for track in &tracks {
        println!("{:?} | {:?} | {:?} | {:?}", track.title, track.artist, track.codec, track.rate);
    }
    println!(
        "{}: {pages} pages, {} tracks, partial {partial}, {skipped} containers left out, {:.1}s",
        found.product,
        tracks.len(),
        started.elapsed().as_secs_f32()
    );
    assert_eq!(skipped, 0, "no container was left out");
    assert!(!partial, "every entry was read");
}

/// A renderer on loopback that fetches whatever it is handed when told to
/// play, as a DLNA renderer does.
fn renderer() -> (chilpa_cast::Device, std::sync::Arc<std::sync::Mutex<Vec<(String, String, u16, String, usize)>>>, std::thread::JoinHandle<()>) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = server.server_addr().to_ip().unwrap();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = seen.clone();
    let thread = std::thread::spawn(move || {
        let mut uri = String::new();
        let mut info = String::new();
        let until = Instant::now() + std::time::Duration::from_secs(60);
        while Instant::now() < until {
            let Some(mut request) = server.recv_timeout(std::time::Duration::from_millis(100)).unwrap() else { continue };
            let content = if request.method() == &tiny_http::Method::Get {
                "<root xmlns=\"urn:schemas-upnp-org:device-1-0\"><specVersion><major>1</major><minor>0</minor></specVersion><device><deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType><friendlyName>Lab renderer</friendlyName><manufacturer>Lab</manufacturer><modelName>Lab</modelName><UDN>uuid:lab</UDN><serviceList><service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType><serviceId>urn:upnp-org:serviceId:AVTransport</serviceId><SCPDURL>/transport.xml</SCPDURL><controlURL>/transport</controlURL><eventSubURL>/transport/events</eventSubURL></service></serviceList></device></root>".to_string()
            } else {
                let action = request.headers().iter().find(|h| h.field.equiv("SOAPAction")).unwrap().value.as_str().trim_matches('"').rsplit('#').next().unwrap().to_string();
                let mut body = String::new();
                request.as_reader().read_to_string(&mut body).unwrap();
                let field = |name: &str| body.split(&format!("<{name}>")).nth(1).and_then(|s| s.split(&format!("</{name}>")).next()).unwrap_or("").to_string();
                match action.as_str() {
                    "SetAVTransportURI" => {
                        uri = field("CurrentURI");
                        let didl = field("CurrentURIMetaData").replace("&amp;", "&").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">");
                        info = didl.split("protocolInfo=\"").nth(1).and_then(|s| s.split('"').next()).unwrap_or("").to_string();
                    }
                    "Play" => {
                        let reply = chilpa_core::call_server(&chilpa_core::Call { method: "GET", url: &uri, headers: &[], body: None, timeout: std::time::Duration::from_secs(20), max_bytes: 512 * 1024 * 1024 }).unwrap();
                        let kind = reply.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-type")).map(|(_, v)| v.clone()).unwrap_or_default();
                        kept.lock().unwrap().push((uri.clone(), info.clone(), reply.status, kind, reply.body.len()));
                    }
                    _ => {}
                }
                format!("<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><u:{action}Response xmlns:u=\"urn:schemas-upnp-org:service:AVTransport:1\"></u:{action}Response></s:Body></s:Envelope>")
            };
            let _ = request.respond(tiny_http::Response::from_string(content));
            if !kept.lock().unwrap().is_empty() { break; }
        }
    });
    let device = chilpa_cast::Device { id: "uuid:lab".into(), name: "Lab renderer".into(), model: "Lab".into(), kind: chilpa_cast::Kind::Dlna, address, description: format!("http://{address}/device.xml") };
    (device, seen, thread)
}

#[test]
#[ignore = "needs a media server on the LAN named by CHILPA_DLNA_LAB"]
fn a_renderer_fetches_a_media_server_s_track_from_the_server() {
    use chilpa_cast::RemoteTransport;
    let Ok(location) = std::env::var("CHILPA_DLNA_LAB") else { return };
    let net = Network;
    let found = chilpa_servers::dlna::describe(&net, &location).expect("its description");
    let server = chilpa_servers::dlna::server(&location, client("lab"), Vec::new(), found.details());
    let mut cursor: Option<String> = None;
    let track = loop {
        let page = chilpa_servers::dlna::page(&net, &server, cursor.as_deref()).expect("a page");
        if let Some(track) = page.tracks.into_iter().next() { break track; }
        cursor = Some(page.next.expect("a track before the end"));
    };
    let res = chilpa_servers::dlna::original_res(&net, &server, &track.id).expect("an answer").expect("its original");
    println!("{} -> {} [{}]", track.id, res.url, res.protocol_info);
    let (device, seen, thread) = renderer();
    let mut remote = chilpa_cast::dlna::Dlna::connect(&device).expect("the renderer");
    remote.load_from(&res.url, &res.protocol_info, &chilpa_cast::Metadata { title: track.title.clone(), ..Default::default() }).expect("taken");
    thread.join().unwrap();
    let seen = seen.lock().unwrap().clone();
    println!("{seen:?}");
    let (uri, info, status, kind, bytes) = seen.first().cloned().expect("the renderer fetched it");
    assert_eq!((uri.as_str(), info.as_str()), (res.url.as_str(), res.protocol_info.as_str()), "the server's own address and type");
    assert_eq!(status, 200);
    assert_eq!(kind, res.protocol_info.split(':').nth(2).unwrap());
    assert!(bytes > 1000, "the whole file came from the server: {bytes} bytes");
}

/// A whole sync of the facade against the lab: a DSD file the server read
/// no tags of comes in by its own tag, read from the file on the server,
/// its cover included, with the whole server chosen and with only the view
/// of all its music (`1$4`), where every track is a reference.
#[test]
#[ignore = "needs a media server on the LAN named by CHILPA_DLNA_LAB"]
fn a_dsd_file_the_server_read_no_tags_of_comes_in_by_its_own_tag() {
    let Ok(location) = std::env::var("CHILPA_DLNA_LAB") else { return };
    let found = chilpa_servers::dlna::describe(&Network, &location).expect("its description");
    for libraries in ["[]", r#"["1$4"]"#] {
        let lib = chilpa_library::Library::in_memory().unwrap();
        let instance = super::keys::mint();
        let keys = super::keys::Keys::derived(std::env::temp_dir().join(format!("chilpa-lab-{instance}")));
        let source = lib
            .add_server(&chilpa_library::NewServer {
                provider: "dlna".into(),
                instance: instance.clone(),
                label: "Lab".into(),
                address: location.clone(),
                libraries: libraries.into(),
                details: serde_json::to_string(&found.details()).unwrap(),
                ..Default::default()
            })
            .unwrap();
        let started = Instant::now();
        let event = super::sync::run(&lib, &Network, &keys, &std::sync::Mutex::new(()), source, &|_| {}, &|| false);
        println!("{libraries}: {event:?} in {:.1}s", started.elapsed().as_secs_f32());
        let mut stmt = lib
            .connection()
            .prepare(
                "SELECT t.track_number, t.title, t.artist, coalesce(a.title, ''), coalesce(a.album_artist, ''), coalesce(a.artwork_path, '')
                 FROM tracks t LEFT JOIN albums a ON a.id = t.album_id WHERE t.codec = 'dff' ORDER BY a.title, t.track_number",
            )
            .unwrap();
        let rows: Vec<(Option<i64>, String, String, String, String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        for row in &rows {
            println!("{row:?}");
        }
        let _ = std::fs::remove_dir_all(super::sync::covers_dir(&instance));
        assert!(matches!(event, super::sync::Event::Finished { .. }), "{event:?}");
        assert!(!rows.is_empty(), "the lab serves DSDIFF files");
        assert!(
            rows.iter().all(|(number, _, artist, album, _, cover)| number.is_some() && !artist.is_empty() && !album.is_empty() && !cover.is_empty()),
            "every DSDIFF file has its number, artist, record and cover ({libraries})"
        );
    }
}
