use super::*;
use chilpa_meta::{fanart::PROXY, Http, Reply};
use std::time::Duration;
use std::sync::mpsc;

const ID: &str = "24f1766e-9635-4d58-a4d4-9413f9f98a4c";

#[derive(Default)]
struct World { asked: Mutex<Vec<String>>, artists: String, status: u16, offline: AtomicBool, broken: &'static str, known: Option<String> }

struct Lent(Arc<World>, PathBuf);
struct Wire(Arc<World>);

impl Http for Wire {
    fn get(&self, url: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
        self.0.asked.lock().unwrap().push(url.into());
        let body = if url.starts_with(PROXY) {
            r#"{"backgrounds":[{"url":"https://assets.fanart.tv/first.jpg"},{"url":"https://assets.fanart.tv/second.jpg"}]}"#.into()
        } else { self.0.artists.clone() };
        Ok(Reply { status: self.0.status, headers: Default::default(), body: body.into_bytes() })
    }
}

impl Host for Lent {
    fn allowed(&self) -> bool { !self.0.offline.load(Ordering::Acquire) }
    fn identifies(&self) -> bool { true }
    fn known(&self, _: &str) -> Option<String> { self.0.known.clone() }
    fn http(&self) -> Box<dyn Http> { Box::new(Wire(self.0.clone())) }
    fn kept(&self, _: &str) -> Option<String> { None }
    fn keep(&self, address: &str) -> Option<String> {
        self.0.asked.lock().unwrap().push(address.into());
        (address != self.0.broken && self.0.broken != "all").then(|| format!("/cache/{}", address.rsplit('/').next().unwrap()))
    }
    fn index(&self) -> PathBuf { self.1.join("backdrops.json") }
}

fn found(world: &Arc<World>, folder: &std::path::Path, name: &str, id: &str) -> Option<String> { page(world, folder, name, id, false) }

fn page(world: &Arc<World>, folder: &std::path::Path, name: &str, id: &str, own: bool) -> Option<String> {
    let backdrops = Backdrops::new(Box::new(Lent(world.clone(), folder.into())));
    let (send, receive) = mpsc::channel();
    let request = backdrops.request(name, id, own, move |path| { let _ = send.send(path); });
    // The sender drops without a word when there is no picture.
    let path = receive.recv_timeout(Duration::from_secs(20)).ok();
    drop(request);
    path
}

fn artists(rows: &[(&str, &str)]) -> String {
    let rows: Vec<_> = rows.iter().map(|(id, name)| serde_json::json!({"id": id, "name": name, "score": 100})).collect();
    serde_json::json!({ "artists": rows }).to_string()
}

#[test]
fn a_known_identity_asks_only_the_proxy_and_the_second_visit_nobody() {
    let folder = tempfile::tempdir().unwrap();
    let world = Arc::new(World { status: 200, ..Default::default() });
    assert_eq!(found(&world, folder.path(), "Bach", ID).unwrap(), "/cache/first.jpg");
    assert_eq!(*world.asked.lock().unwrap(), [format!("{PROXY}{ID}"), "https://assets.fanart.tv/first.jpg".into()]);
    world.asked.lock().unwrap().clear();
    assert!(found(&world, folder.path(), "Bach", ID).is_some());
    assert_eq!(*world.asked.lock().unwrap(), ["https://assets.fanart.tv/first.jpg"]);
}

#[test]
fn a_name_is_identified_and_one_two_artists_share_finds_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let one = Arc::new(World { status: 200, artists: artists(&[(ID, "Neville Marriner")]), ..Default::default() });
    assert!(found(&one, folder.path(), "Neville Marriner", "").is_some());
    let folder = tempfile::tempdir().unwrap();
    let two = Arc::new(World { status: 200, artists: artists(&[(ID, "Nirvana"), ("9282c8b4-ca0b-4c6b-b7e3-4f7762dfc4d6", "Nirvana")]), ..Default::default() });
    assert_eq!(found(&two, folder.path(), "Nirvana", ""), None);
    assert!(two.asked.lock().unwrap().iter().all(|url| !url.starts_with(PROXY)));
    let folder = tempfile::tempdir().unwrap();
    let tagged = Arc::new(World { status: 200, known: Some(ID.into()), ..Default::default() });
    assert!(page(&tagged, folder.path(), "Nirvana", "", true).is_some(), "the files say which one it is");
    assert_eq!(tagged.asked.lock().unwrap()[0], format!("{PROXY}{ID}"));
    assert_eq!(found(&tagged, folder.path(), "Nirvana", ""), None, "a source's page of that name may be the other one");
}

#[test]
fn a_picture_that_does_not_come_gives_way_to_the_next() {
    let folder = tempfile::tempdir().unwrap();
    let world = Arc::new(World { status: 200, broken: "https://assets.fanart.tv/first.jpg", ..Default::default() });
    assert_eq!(found(&world, folder.path(), "Bach", ID).unwrap(), "/cache/second.jpg");
}

#[test]
fn pictures_that_cannot_be_kept_are_not_downloaded_on_every_visit() {
    let folder = tempfile::tempdir().unwrap();
    let world = Arc::new(World { status: 200, broken: "all", ..Default::default() });
    assert_eq!(found(&world, folder.path(), "Bach", ID), None);
    assert_eq!(world.asked.lock().unwrap().len(), 3, "the list and two pictures");
    assert_eq!(found(&world, folder.path(), "Bach", ID), None);
    assert_eq!(world.asked.lock().unwrap().len(), 3);
}

#[test]
fn offline_asks_nobody_and_a_refusal_shows_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let world = Arc::new(World { status: 200, offline: AtomicBool::new(true), ..Default::default() });
    assert_eq!(found(&world, folder.path(), "Bach", ID), None);
    assert!(world.asked.lock().unwrap().is_empty());
    let refused = Arc::new(World { status: 503, ..Default::default() });
    assert_eq!(found(&refused, folder.path(), "Bach", ID), None);
    assert_eq!(refused.asked.lock().unwrap().len(), 1);
}

#[test]
fn a_dropped_request_is_not_answered() {
    let folder = tempfile::tempdir().unwrap();
    let world = Arc::new(World { status: 200, ..Default::default() });
    let shared = Shared { host: Box::new(Lent(world.clone(), folder.path().into())), queue: Mutex::default(), index: Mutex::new(None) };
    let alive = Arc::new(AtomicBool::new(true));
    let job = Job { name: "Bach".into(), id: ID.into(), own: false, alive: alive.clone(), done: Box::new(|_| panic!("nobody waits")) };
    drop(Request(alive));
    shared.queue.lock().unwrap().jobs.push_back(job);
    shared.work();
    assert!(world.asked.lock().unwrap().is_empty());
}
