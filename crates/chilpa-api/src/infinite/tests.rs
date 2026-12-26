use super::*;
use chilpa_servers::{Client, Reply, Request};
use rusqlite::params;
use std::sync::Mutex;

/// Answers each request with the next saved reply, and keeps the address.
#[derive(Default)]
struct Saved {
    replies: Mutex<Vec<Vec<u8>>>,
    asked: Mutex<Vec<String>>,
}

impl Net for Saved {
    fn send(&self, request: &Request) -> Result<Reply, String> {
        self.asked.lock().unwrap().push(request.url.clone());
        let mut replies = self.replies.lock().unwrap();
        if replies.is_empty() {
            return Err("no network in this test".into());
        }
        Ok(Reply { status: 200, headers: Default::default(), body: replies.remove(0) })
    }
}

const SERVER: &str = "remote:subsonic/home/";

/// On disk: two by Aimer, one by Kenshi Yonezu, one by Miles. On a
/// server: the seed and two more of its songs.
fn library() -> Library {
    let lib = Library::in_memory().unwrap();
    let local = lib.source_id("local", "default").unwrap();
    let server = lib.source_id("subsonic", "home").unwrap();
    let db = lib.connection();
    db.execute("UPDATE sources SET kind = 'server', label = 'Home' WHERE id = ?1", [server]).unwrap();
    for (id, source, path, title, artist) in [
        (1, local, "/m/brave.flac", "Brave Shine", "Aimer"),
        (2, local, "/m/kataomoi.flac", "Kataomoi", "Aimer"),
        (3, local, "/m/lemon.flac", "Lemon", "Kenshi Yonezu"),
        (4, local, "/m/so-what.flac", "So What", "Miles Davis"),
        (10, server, "remote:subsonic/home/seed", "Seed", "Band"),
        (11, server, "remote:subsonic/home/s2", "Two", "Band"),
        (12, server, "remote:subsonic/home/s3", "Three", "Other Band"),
    ] {
        db.execute("INSERT INTO albums(id, title, album_artist, version_key) VALUES (?1, ?2, ?3, ?4)", params![id, format!("Record {id}"), artist, format!("edition-{id}")]).unwrap();
        db.execute("INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, track_number, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?1, 1, 1000, 1)",
            params![id, source, path, title, artist]).unwrap();
    }
    lib
}

fn played_lately(lib: &Library, ids: &[i64]) {
    for (at, id) in ids.iter().enumerate() {
        lib.connection().execute("INSERT INTO track_rollup(track_id, plays, last_played, last_touched) VALUES (?1, 1, ?2, ?2)", params![id, at as i64 + 1]).unwrap();
    }
}

fn seed(path: &str, title: &str, artist: &str, server: bool) -> Seed {
    let client = Client { version: "0.1.6".into(), platform: "Linux".into(), device: "desk".into(), id: "c0ffee".into() };
    let server = server.then(|| {
        let at = chilpa_servers::subsonic::server("http://nd.lan:4533", client, Vec::new(), Vec::new());
        (at, Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false }, path.trim_start_matches(SERVER).to_string())
    });
    Seed { path: path.into(), title: title.into(), artist: artist.into(), server, queued: HashSet::from([path.to_string()]), hiding: false }
}

fn nothing_alike(_: &str, _: &str) -> Option<Vec<(String, String)>> {
    Some(Vec::new())
}

fn aimer_alike(_: &str, _: &str) -> Option<Vec<(String, String)>> {
    Some(vec![("Aimer".into(), "Kataomoi".into()), ("Kenshi Yonezu".into(), "Lemon".into()), ("Nobody".into(), "Not In The Library".into())])
}

#[test]
fn a_server_track_is_followed_by_what_its_server_holds_alike() {
    let lib = library();
    let net = Saved::default();
    net.replies.lock().unwrap().push(br#"{"subsonic-response":{"status":"ok","version":"1.16.1","similarSongs":{"song":[{"id":"s3"},{"id":"gone"},{"id":"s2"}]}}}"#.to_vec());
    let found = more(&seed("remote:subsonic/home/seed", "Seed", "Band", true), &net, &lib, &aimer_alike);
    assert_eq!(found, ["remote:subsonic/home/s3", "remote:subsonic/home/s2"], "in the server's order, only what the library has");
    assert_eq!(net.asked.lock().unwrap().len(), 1, "the server answered: nothing else is asked");
}

#[test]
fn a_server_that_gives_nothing_lets_the_other_origins_in() {
    let lib = library();
    let net = Saved::default();
    net.replies.lock().unwrap().push(br#"{"subsonic-response":{"status":"ok","version":"1.16.1","similarSongs":{}}}"#.to_vec());
    let found = more(&seed("remote:subsonic/home/seed", "Brave Shine", "Aimer", true), &net, &lib, &aimer_alike);
    assert_eq!(found, ["/m/kataomoi.flac", "/m/lemon.flac"], "Last.fm's, found on this computer");
}

#[test]
fn a_local_track_is_followed_by_the_scrobbler_s_songs_found_in_the_library() {
    let lib = library();
    let found = more(&seed("/m/brave.flac", "Brave Shine", "Aimer", false), &Saved::default(), &lib, &aimer_alike);
    assert_eq!(found, ["/m/kataomoi.flac", "/m/lemon.flac"]);
    let mut queued = seed("/m/brave.flac", "Brave Shine", "Aimer", false);
    queued.queued.insert("/m/kataomoi.flac".into());
    assert_eq!(more(&queued, &Saved::default(), &lib, &aimer_alike), ["/m/lemon.flac"], "nothing queued comes in again");
}

#[test]
fn what_played_lately_waits_while_something_else_can_come_in() {
    let lib = library();
    played_lately(&lib, &[2]);
    let found = more(&seed("/m/brave.flac", "Brave Shine", "Aimer", false), &Saved::default(), &lib, &aimer_alike);
    assert_eq!(found, ["/m/lemon.flac"]);
    played_lately(&lib, &[3]);
    let found = more(&seed("/m/brave.flac", "Brave Shine", "Aimer", false), &Saved::default(), &lib, &aimer_alike);
    assert_eq!(found, ["/m/kataomoi.flac", "/m/lemon.flac"], "all of it played lately: it still goes on");
}

#[test]
fn a_seed_nothing_is_known_alike_brings_nothing() {
    let lib = library();
    let found = more(&seed("/m/so-what.flac", "So What", "Miles Davis", false), &Saved::default(), &lib, &nothing_alike);
    assert!(found.is_empty(), "{found:?}");
    let offline = |_: &str, _: &str| None;
    assert!(more(&seed("/m/so-what.flac", "So What", "Miles Davis", false), &Saved::default(), &lib, &offline).is_empty());
}

#[test]
fn origins_are_this_computer_each_server_and_each_source() {
    assert_eq!(origin("/m/a.flac"), "local");
    assert_eq!(origin("remote:subsonic/home/1"), "server/home");
    assert_ne!(origin("remote:jellyfin/den/1"), origin("remote:subsonic/home/1"));
}

#[test]
fn more_is_asked_for_with_fewer_than_two_left_after_the_playing_one() {
    assert_eq!(seed_at(&[0, 1, 2, 3], 1, &[]), None, "two left");
    assert_eq!(seed_at(&[0, 1, 2, 3], 2, &[]), Some(3), "one left: the last is the seed");
    assert_eq!(seed_at(&[0, 1, 2, 3], 3, &[]), Some(3), "the last plays");
    assert_eq!(seed_at(&[0, 1, 2, 3], 1, &[false, false, false, true]), Some(2), "a removed one is not left, nor a seed");
    assert_eq!(seed_at(&[3, 0, 2, 1], 2, &[]), Some(1), "in the order the queue is walked, shuffled too");
    assert_eq!(seed_at(&[0, 1], 7, &[]), None, "nothing playing in it");
}

/// The blacklist blocks `artist` in the library's tables, as a refresh of
/// the list leaves them.
fn blocking(lib: &Library, artist: &str) {
    use chilpa_library::store::blacklist::{name_key, BlacklistEntry, BlacklistKind};
    let entry = BlacklistEntry {
        kind: BlacklistKind::Artist,
        key: name_key(artist),
        name: artist.into(),
        artist: String::new(),
        artwork: String::new(),
        origin: String::new(),
        added_at: 1,
    };
    assert!(lib.blacklist_add(&entry).unwrap());
    lib.refresh_blacklist(&[]).unwrap();
}

#[test]
fn what_the_blacklist_hides_never_comes_in() {
    let lib = library();
    blocking(&lib, "Kenshi Yonezu");
    let mut hiding = seed("/m/brave.flac", "Brave Shine", "Aimer", false);
    hiding.hiding = true;
    assert_eq!(more(&hiding, &Saved::default(), &lib, &aimer_alike), ["/m/kataomoi.flac"]);
    let shown = seed("/m/brave.flac", "Brave Shine", "Aimer", false);
    assert_eq!(
        more(&shown, &Saved::default(), &lib, &aimer_alike),
        ["/m/kataomoi.flac", "/m/lemon.flac"],
        "a list that hides nothing leaves everything in"
    );
}

#[test]
fn a_finder_whose_tracks_the_blacklist_hides_leaves_the_next_its_turn() {
    let lib = library();
    blocking(&lib, "Band");
    blocking(&lib, "Other Band");
    let net = Saved::default();
    net.replies.lock().unwrap().push(br#"{"subsonic-response":{"status":"ok","version":"1.16.1","similarSongs":{"song":[{"id":"s3"},{"id":"s2"}]}}}"#.to_vec());
    let mut hiding = seed("remote:subsonic/home/seed", "Brave Shine", "Aimer", true);
    hiding.hiding = true;
    assert_eq!(
        more(&hiding, &net, &lib, &aimer_alike),
        ["/m/kataomoi.flac", "/m/lemon.flac"],
        "the server's songs are hidden: the scrobbler's come in"
    );
}

/// A facade on that library, its list blocking `artist` in the window's
/// copy as in the library's tables.
fn facade_blocking(lib: Library, artist: &str) -> crate::Chilpa {
    blocking(&lib, artist);
    let mut api = crate::Chilpa::new();
    api.library = Some(lib);
    api.catalog.set_blacklist(std::sync::Arc::new(crate::blacklist::Blacklist::of(&[artist], &[], &[])));
    api
}

#[test]
fn infinite_play_and_a_mix_never_queue_what_the_blacklist_hides() {
    for mix in [false, true] {
        let mut api = facade_blocking(library(), "Kenshi Yonezu");
        api.queue = vec!["/m/brave.flac".into()];
        api.infinite.on = !mix;
        // What the thread found before the list changed.
        let found = vec!["/m/lemon.flac".to_string(), "/m/kataomoi.flac".to_string()];
        api.take_infinite("/m/brave.flac".into(), mix, found);
        assert_eq!(api.queue, ["/m/brave.flac", "/m/kataomoi.flac"], "mix: {mix}");
    }
}

/// The analyzer heard these; the lower the number, the closer to 0.
fn analyzed(lib: &Library, heard: &[(i64, f32)]) {
    for (id, away) in heard {
        let mut vector = vec![0.0; chilpa_library::store::mood::VECTOR_LENGTH];
        (vector[0], vector[1]) = (1.0, *away);
        lib.save_mood_features(*id, 1, [0.5; 6], &vector).unwrap();
    }
}

#[test]
fn one_analyzed_local_track_is_enough_and_nothing_else_is_asked() {
    let lib = library();
    analyzed(&lib, &[(1, 0.0), (2, 0.9), (3, 0.1), (4, 0.4)]);
    let asked = std::cell::Cell::new(false);
    let like = |_: &str, _: &str| {
        asked.set(true);
        None
    };
    let found = more(&seed("/m/brave.flac", "Brave Shine", "Aimer", false), &Saved::default(), &lib, &like);
    assert_eq!(found, ["/m/lemon.flac", "/m/so-what.flac", "/m/kataomoi.flac"], "closest first, with Last.fm off");
    assert!(!asked.get(), "the analysis answered before Last.fm was asked");
}

#[test]
fn a_local_track_the_analyzer_has_not_heard_goes_to_the_scrobbler() {
    let lib = library();
    analyzed(&lib, &[(2, 0.9), (3, 0.1), (4, 0.4)]);
    let found = more(&seed("/m/brave.flac", "Brave Shine", "Aimer", false), &Saved::default(), &lib, &aimer_alike);
    assert_eq!(found, ["/m/kataomoi.flac", "/m/lemon.flac"]);
}

#[test]
fn a_server_track_asks_its_server_and_the_scrobbler_before_the_analysis() {
    let lib = library();
    analyzed(&lib, &[(10, 0.0), (4, 0.1)]);
    let net = Saved::default();
    net.replies.lock().unwrap().push(br#"{"subsonic-response":{"status":"ok","version":"1.16.1","similarSongs":{"song":[{"id":"s2"}]}}}"#.to_vec());
    assert_eq!(more(&seed("remote:subsonic/home/seed", "Seed", "Band", true), &net, &lib, &aimer_alike), ["remote:subsonic/home/s2"]);
    let found = more(&seed("remote:subsonic/home/seed", "Seed", "Band", true), &Saved::default(), &lib, &aimer_alike);
    assert_eq!(found, ["/m/kataomoi.flac", "/m/lemon.flac", "/m/so-what.flac"], "none is of its server: Last.fm's, then the analysis'");
}

#[test]
fn the_analysis_brings_four_tracks_of_an_artist_and_never_the_same_song() {
    let lib = library();
    let local = lib.source_id("local", "default").unwrap();
    for at in 0..8 {
        lib.connection().execute(
            "INSERT INTO tracks(id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, 'AIMER ', 1000, 1)",
            params![100 + at, local, format!("/m/more-{at}.flac"), if at == 0 { "Brave Shine".into() } else { format!("More {at}") }],
        ).unwrap();
    }
    let near: Vec<(i64, f32)> = (0..8).map(|at| (100 + at, 0.01 * at as f32)).chain([(1, 0.0), (3, 0.5)]).collect();
    analyzed(&lib, &near);
    let mut from = seed("/m/brave.flac", "Brave Shine", "Aimer", false);
    from.queued.insert("/m/more-1.flac".into());
    played_lately(&lib, &[102]);
    let found = more(&from, &Saved::default(), &lib, &nothing_alike);
    assert_eq!(found, ["/m/more-3.flac", "/m/more-4.flac", "/m/more-5.flac", "/m/more-6.flac", "/m/lemon.flac"],
        "what is queued or played lately takes no turn, and the seed's other copy stays out");
}
