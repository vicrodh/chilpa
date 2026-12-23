use super::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{atomic::{AtomicUsize, Ordering}, Mutex};
use chilpa_sync::Render;

/// A server of one song: it honours a range, and can break off or refuse.
struct Fixture { address: String, asked: Arc<Mutex<Vec<String>>>, breaks: Arc<AtomicUsize> }

fn serve(song: &'static [u8], kind: &'static str, status: &'static str) -> Fixture {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/song", listener.local_addr().unwrap());
    let (asked, breaks) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicUsize::new(0)));
    let (seen, broken) = (asked.clone(), breaks.clone());
    std::thread::spawn(move || for peer in listener.incoming() {
        let mut peer: TcpStream = peer.unwrap();
        let mut request = [0u8; 4096];
        let count = peer.read(&mut request).unwrap_or(0);
        let request = String::from_utf8_lossy(&request[..count]).to_ascii_lowercase();
        let ranged = request.contains("range: bytes=0-4095") && status == "200 OK";
        seen.lock().unwrap().push(if ranged { "head" } else { "whole" }.to_owned());
        let part = if ranged { &song[..song.len().min(4096)] } else { song };
        let (status, range) = if ranged { ("206 Partial Content", format!("Content-Range: bytes 0-{}/{}\r\n", part.len() - 1, song.len())) } else { (status, String::new()) };
        let _ = write!(peer, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\n{range}Content-Length: {}\r\nConnection: close\r\n\r\n", part.len());
        let cut = !ranged && broken.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |left| left.checked_sub(1)).is_ok();
        let _ = peer.write_all(if cut { &part[..part.len() / 2] } else { part });
    });
    Fixture { address, asked, breaks }
}

struct Home { address: String, offline: Option<PathBuf> }
impl Origin for Home {
    fn request(&self, _: &str) -> Result<RangedRequest, String> { Ok(RangedRequest { url: self.address.clone(), headers: Vec::new() }) }
    fn kept(&self, _: &str, _: &Cancellation) -> Option<(PathBuf, Lease)> { self.offline.clone().map(|path| (path, Arc::new(()) as Lease)) }
    fn title(&self, id: &str) -> String { format!("Song {id}") }
}

const SONG: &[u8] = &{ let mut song = [7u8; 9000]; song[0] = b'f'; song[1] = b'L'; song[2] = b'a'; song[3] = b'C'; song };

fn sources() -> Sources {
    let sources = Sources::default();
    sources.add("one", "one v1".into(), SONG.len() as u64, "flac".into(), true);
    sources
}
fn read(sources: &Sources) -> Vec<u8> {
    let mut bytes = Vec::new();
    sources.open("one").unwrap().read_to_end(&mut bytes).unwrap();
    bytes
}
fn whole(fixture: &Fixture) -> usize { fixture.asked.lock().unwrap().iter().filter(|kind| *kind == "whole").count() }

#[test]
fn a_song_is_measured_by_its_first_bytes() {
    let server = serve(SONG, "audio/mp4", "200 OK");
    let request = RangedRequest { url: server.address.clone(), headers: Vec::new() };
    assert_eq!(ask(&request, Some("aac")), Answer::There { length: 9000, extension: "flac".into() }, "its bytes name it, not the catalogue");
    assert_eq!(*server.asked.lock().unwrap(), ["head"]);
}

#[test]
fn a_song_that_is_gone_is_told_from_a_server_that_is_silent() {
    let missing = serve(b"no", "text/plain", "404 Not Found");
    let refusal = serve(b"{\"error\":70}", "application/json", "200 OK");
    for server in [missing, refusal] {
        assert_eq!(ask(&RangedRequest { url: server.address, headers: Vec::new() }, None), Answer::Gone);
    }
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    assert_eq!(ask(&RangedRequest { url: format!("http://{closed}/song"), headers: Vec::new() }, None), Answer::Silent);
}

#[test]
fn a_song_comes_once_survives_a_broken_transfer_and_leaves_with_its_folder() {
    let server = serve(SONG, "audio/flac", "200 OK");
    server.breaks.store(1, Ordering::Relaxed);
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("sync");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("left by another selection"), b"old").unwrap();
    let home = Home { address: server.address.clone(), offline: None };
    let bring = |sources: &Sources| sources.bring(&["one"], &home, &folder, |_| None, &Cancellation::default(), &mut |_, _, _, _| ());
    let first = sources();
    bring(&first).unwrap();
    assert_eq!(whole(&server), 2, "the transfer that broke off was asked for again");
    assert_eq!((read(&first), first.arrived("one")), (SONG.to_vec(), Some(9000)));
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "only this song is there");
    let again = sources();
    bring(&again).unwrap();
    assert_eq!((whole(&server), read(&again)), (2, SONG.to_vec()), "a retried sync finds it there");
    clear(&folder);
    assert!(!folder.exists());
}

#[test]
fn a_file_left_by_a_past_sync_is_not_taken_for_a_song_of_another_length() {
    let server = serve(SONG, "audio/flac", "200 OK");
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join(staged_name("one", "one v1")), b"what the song was").unwrap();
    let home = Home { address: server.address.clone(), offline: None };
    let sources = sources();
    sources.bring(&["one"], &home, root.path(), |_| None, &Cancellation::default(), &mut |_, _, _, _| ()).unwrap();
    assert_eq!(read(&sources), SONG);
}

#[test]
fn a_silent_server_does_not_mark_its_songs() {
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let root = tempfile::tempdir().unwrap();
    let home = Home { address: format!("http://{closed}/song"), offline: None };
    assert!(matches!(sources().bring(&["one"], &home, root.path(), |_| None, &Cancellation::default(), &mut |_, _, _, _| ()), Err(Stopped::Songs(_))));
    assert!(!refused(root.path(), "one", "one v1"));
    let locked = serve(b"no", "text/plain", "401 Unauthorized");
    assert_eq!(ask(&RangedRequest { url: locked.address, headers: Vec::new() }, None), Answer::Refused, "a lost session is not a lost song");
}

struct Many(Vec<(&'static str, String)>);
impl Origin for Many {
    fn request(&self, id: &str) -> Result<RangedRequest, String> { Ok(RangedRequest { url: self.0.iter().find(|(known, _)| *known == id).unwrap().1.clone(), headers: Vec::new() }) }
    fn kept(&self, _: &str, _: &Cancellation) -> Option<(PathBuf, Lease)> { None }
    fn title(&self, id: &str) -> String { id.into() }
}

#[test]
fn every_song_gets_its_turn_and_all_that_do_not_come_are_named_at_once() {
    let (good, bad) = (serve(SONG, "audio/flac", "200 OK"), serve(b"gone", "text/plain", "404 Not Found"));
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("sync");
    let home = Many(vec![("bad", bad.address.clone()), ("one", good.address.clone()), ("worse", bad.address.clone())]);
    let sources = sources();
    for id in ["bad", "worse"] { sources.add(id, "v1".into(), 4, "flac".into(), true); }
    let result = sources.bring(&["bad", "one", "worse"], &home, &folder, |_| None, &Cancellation::default(), &mut |_, _, _, _| ());
    let Err(Stopped::Songs(lost)) = result else { panic!("two songs did not come") };
    assert_eq!(lost.iter().map(|(title, _)| title.as_str()).collect::<Vec<_>>(), ["bad", "worse"]);
    assert_eq!(read(&sources), SONG, "the good one waits for the next try");
    assert!(refused(&folder, "bad", "v1") && refused(&folder, "worse", "v1") && !refused(&folder, "one", "one v1"));
}

#[test]
fn a_disk_that_does_not_take_a_song_does_not_blame_it() {
    let server = serve(SONG, "audio/flac", "200 OK");
    let root = tempfile::tempdir().unwrap();
    // A folder stands where the partial file would be written.
    std::fs::create_dir(root.path().join(staged_name("one", "one v1")).with_extension("part")).unwrap();
    let home = Home { address: server.address.clone(), offline: None };
    assert!(matches!(sources().bring(&["one"], &home, root.path(), |_| None, &Cancellation::default(), &mut |_, _, _, _| ()), Err(Stopped::Folder)));
    assert!(!refused(root.path(), "one", "one v1"));
}

#[test]
fn an_offline_copy_is_used_where_it_is_and_nothing_is_downloaded() {
    let server = serve(SONG, "audio/flac", "200 OK");
    let root = tempfile::tempdir().unwrap();
    let (kept, folder) = (root.path().join("kept.flac"), root.path().join("sync"));
    std::fs::write(&kept, b"the offline copy").unwrap();
    let home = Home { address: server.address.clone(), offline: Some(kept.clone()) };
    let sources = sources();
    sources.bring(&["one"], &home, &folder, |_| None, &Cancellation::default(), &mut |_, _, _, _| ()).unwrap();
    assert_eq!(read(&sources), b"the offline copy");
    clear(&folder);
    assert!(kept.is_file() && server.asked.lock().unwrap().is_empty() && !folder.exists());
}

#[test]
fn a_full_disk_a_cancellation_and_a_lost_song_stop_before_the_device() {
    let server = serve(b"gone", "text/plain", "404 Not Found");
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("sync");
    let home = Home { address: server.address.clone(), offline: None };
    let bring = |free: Option<u64>, cancel: &Cancellation| sources().bring(&["one"], &home, &folder, |_| free, cancel, &mut |_, _, _, _| ());
    assert!(matches!(bring(Some(10), &Cancellation::default()), Err(Stopped::Space { required: 9000, available: 10 })));
    let cancelled = Cancellation::default();
    cancelled.cancel();
    assert!(matches!(bring(None, &cancelled), Err(Stopped::Cancelled)));
    assert!(server.asked.lock().unwrap().is_empty());
    assert!(matches!(bring(None, &Cancellation::default()), Err(Stopped::Songs(lost)) if lost[0].0 == "Song one"));
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0, "a partial song is not kept");
    clear(&folder);
    assert!(refused(&folder, "one", "one v1") && !refused(&folder, "one", "one v2"), "the next syncs go on without it, also after a good one");
    forget(&folder);
    assert!(!refused(&folder, "one", "one v1"));
}
