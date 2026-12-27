use super::*;
use chilpa_servers::{Client, Reply, Request};
use rusqlite::params;
use std::sync::Mutex;

/// Answers each request with the next saved reply, and keeps the address.
#[derive(Default)]
pub(super) struct Saved {
    pub(super) replies: Mutex<Vec<Vec<u8>>>,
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

/// The entries that come in.
pub(super) fn entries(seed: &Seed, net: &dyn Net, lib: &Library, like: &Like) -> Vec<String> {
    more(seed, net, lib, like).into_iter().map(|coming| coming.entry).collect()
}

/// On disk: two by Aimer, one by Kenshi Yonezu, one by Miles. On a
/// server: the seed and two more of its songs.
pub(super) fn library() -> Library {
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

pub(super) fn played_lately(lib: &Library, ids: &[i64]) {
    for (at, id) in ids.iter().enumerate() {
        lib.connection().execute("INSERT INTO track_rollup(track_id, plays, last_played, last_touched) VALUES (?1, 1, ?2, ?2)", params![id, at as i64 + 1]).unwrap();
    }
}

pub(super) fn seed(path: &str, title: &str, artist: &str, server: bool) -> Seed {
    let client = Client { version: "0.1.6".into(), platform: "Linux".into(), device: "desk".into(), id: "c0ffee".into() };
    let server = server.then(|| {
        let at = chilpa_servers::subsonic::server("http://nd.lan:4533", client, Vec::new(), Vec::new());
        (at, Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false }, path.trim_start_matches(SERVER).to_string())
    });
    Seed { path: path.into(), title: title.into(), artist: artist.into(), server, queued: HashSet::from([path.to_string()]), hiding: false }
}

pub(super) fn nothing_alike(_: &str, _: &str) -> Option<Vec<(String, String)>> {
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
    let found = entries(&seed("remote:subsonic/home/seed", "Seed", "Band", true), &net, &lib, &aimer_alike);
    assert_eq!(found, ["remote:subsonic/home/s3", "remote:subsonic/home/s2"], "in the server's order, only what the library has");
    assert_eq!(net.asked.lock().unwrap().len(), 1, "the server answered: nothing else is asked");
}

#[test]
fn a_server_that_gives_nothing_lets_the_other_origins_in() {
    let lib = library();
    let net = Saved::default();
    net.replies.lock().unwrap().push(br#"{"subsonic-response":{"status":"ok","version":"1.16.1","similarSongs":{}}}"#.to_vec());
    let found = entries(&seed("remote:subsonic/home/seed", "Brave Shine", "Aimer", true), &net, &lib, &aimer_alike);
    assert_eq!(found, ["/m/kataomoi.flac", "/m/lemon.flac"], "Last.fm's, found on this computer");
}

#[test]
fn a_local_track_is_followed_by_the_scrobbler_s_songs_found_in_the_library() {
    let lib = library();
    let found = entries(&seed("/m/brave.flac", "Brave Shine", "Aimer", false), &Saved::default(), &lib, &aimer_alike);
    assert_eq!(found, ["/m/kataomoi.flac", "/m/lemon.flac"]);
    let mut queued = seed("/m/brave.flac", "Brave Shine", "Aimer", false);
    queued.queued.insert("/m/kataomoi.flac".into());
    assert_eq!(entries(&queued, &Saved::default(), &lib, &aimer_alike), ["/m/lemon.flac"], "nothing queued comes in again");
}

#[test]
fn what_played_lately_waits_while_something_else_can_come_in() {
    let lib = library();
    played_lately(&lib, &[2]);
    let found = entries(&seed("/m/brave.flac", "Brave Shine", "Aimer", false), &Saved::default(), &lib, &aimer_alike);
    assert_eq!(found, ["/m/lemon.flac"]);
    played_lately(&lib, &[3]);
    let found = entries(&seed("/m/brave.flac", "Brave Shine", "Aimer", false), &Saved::default(), &lib, &aimer_alike);
    assert_eq!(found, ["/m/kataomoi.flac", "/m/lemon.flac"], "all of it played lately: it still goes on");
}

#[test]
fn a_seed_nothing_is_known_alike_brings_nothing() {
    let lib = library();
    let found = entries(&seed("/m/so-what.flac", "So What", "Miles Davis", false), &Saved::default(), &lib, &nothing_alike);
    assert!(found.is_empty(), "{found:?}");
    let offline = |_: &str, _: &str| None;
    assert!(entries(&seed("/m/so-what.flac", "So What", "Miles Davis", false), &Saved::default(), &lib, &offline).is_empty());
}

#[test]
fn origins_are_this_computer_each_server_and_each_source() {
    assert_eq!(origin("/m/a.flac"), "local");
    assert_eq!(origin("remote:subsonic/home/1"), "subsonic/home");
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
    assert_eq!(entries(&hiding, &Saved::default(), &lib, &aimer_alike), ["/m/kataomoi.flac"]);
    let shown = seed("/m/brave.flac", "Brave Shine", "Aimer", false);
    assert_eq!(
        entries(&shown, &Saved::default(), &lib, &aimer_alike),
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
        entries(&hiding, &net, &lib, &aimer_alike),
        ["/m/kataomoi.flac", "/m/lemon.flac"],
        "the server's songs are hidden: the scrobbler's come in"
    );
}

/// The analyzer heard these; the lower the number, the closer to 0.
pub(super) fn analyzed(lib: &Library, heard: &[(i64, f32)]) {
    let model = chilpa_library::store::sonic::Model::new("model", 1);
    for (id, away) in heard {
        let mut vector = vec![0.0; chilpa_library::store::sonic::VECTOR_LENGTH];
        (vector[0], vector[1]) = (1.0, *away);
        assert!(lib.hear_now(*id, &model, [0.5; 6], &vector).unwrap());
    }
}

/// `count` tracks on this computer from id 100, each by its own artist.
pub(super) fn songs(lib: &Library, count: i64) {
    let local = lib.source_id("local", "default").unwrap();
    for at in 0..count {
        lib.connection().execute(
            "INSERT INTO tracks(id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, ?5, 1000, 1)",
            params![100 + at, local, format!("/m/song-{at}.flac"), format!("Song {at}"), format!("Artist {at}")],
        ).unwrap();
    }
}

#[test]
fn the_only_other_analyzed_track_is_no_match_for_what_the_scrobbler_knows() {
    let lib = library();
    songs(&lib, 25);
    analyzed(&lib, &[(1, 0.0), (4, 0.1)]);
    let from = seed("/m/brave.flac", "Brave Shine", "Aimer", false);
    let known = |_: &str, _: &str| Some((0..25).map(|at| (format!("Artist {at}"), format!("Song {at}"))).collect());
    let found = entries(&from, &Saved::default(), &lib, &known);
    assert_eq!(found, (0..25).map(|at| format!("/m/song-{at}.flac")).collect::<Vec<_>>());
    assert_eq!(entries(&from, &Saved::default(), &lib, &|_, _| None), ["/m/so-what.flac"], "with Last.fm off there is still something");
}

#[test]
fn what_sounds_alike_comes_first_then_the_scrobbler_s_and_then_the_rest() {
    let lib = library();
    songs(&lib, 60);
    // 62 analyzed: the closest three sound alike.
    let mut heard: Vec<(i64, f32)> = (0..60).map(|at| (100 + at, 0.01 * (at + 1) as f32)).collect();
    heard.extend([(1, 0.0), (4, 0.9)]);
    analyzed(&lib, &heard);
    let from = seed("/m/brave.flac", "Brave Shine", "Aimer", false);
    let known = |_: &str, _: &str| Some(vec![("Artist 40".into(), "Song 40".into()), ("Artist 1".into(), "Song 1".into()), ("Kenshi Yonezu".into(), "Lemon".into())]);
    let found = entries(&from, &Saved::default(), &lib, &known);
    let expected: Vec<String> = ["song-0", "song-1", "song-2", "song-40", "lemon"].iter().map(|name| (*name).to_string())
        .chain((3..23).map(|at| format!("song-{at}"))).map(|name| format!("/m/{name}.flac")).collect();
    assert_eq!(found, expected);
}

#[test]
fn a_batch_of_what_sounds_alike_asks_nothing_of_the_network() {
    let lib = library();
    songs(&lib, 520);
    let mut heard: Vec<(i64, f32)> = (0..520).map(|at| (100 + at, 0.001 * (at + 1) as f32)).collect();
    heard.push((1, 0.0));
    analyzed(&lib, &heard);
    let found = entries(&seed("/m/brave.flac", "Brave Shine", "Aimer", false), &Saved::default(), &lib, &|_, _| panic!("Last.fm was asked"));
    assert_eq!(found, (0..25).map(|at| format!("/m/song-{at}.flac")).collect::<Vec<_>>());
}

#[test]
fn a_local_track_the_analyzer_has_not_heard_goes_to_the_scrobbler() {
    let lib = library();
    analyzed(&lib, &[(2, 0.9), (3, 0.1), (4, 0.4)]);
    let found = entries(&seed("/m/brave.flac", "Brave Shine", "Aimer", false), &Saved::default(), &lib, &aimer_alike);
    assert_eq!(found, ["/m/kataomoi.flac", "/m/lemon.flac"]);
}

#[test]
fn a_server_track_asks_its_server_and_the_scrobbler_before_the_analysis() {
    let lib = library();
    // The server's seed is on this computer as well, and was heard there.
    let local = lib.source_id("local", "default").unwrap();
    lib.connection().execute(
        "INSERT INTO tracks(id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (20, ?1, '/m/seed.flac', 'Seed', 'Band', 1000, 1)",
        params![local]).unwrap();
    analyzed(&lib, &[(20, 0.0), (4, 0.1)]);
    let net = Saved::default();
    net.replies.lock().unwrap().push(br#"{"subsonic-response":{"status":"ok","version":"1.16.1","similarSongs":{"song":[{"id":"s2"}]}}}"#.to_vec());
    assert_eq!(entries(&seed("remote:subsonic/home/seed", "Seed", "Band", true), &net, &lib, &aimer_alike), ["remote:subsonic/home/s2"]);
    let found = entries(&seed("remote:subsonic/home/seed", "Seed", "Band", true), &Saved::default(), &lib, &aimer_alike);
    assert_eq!(found, ["/m/kataomoi.flac", "/m/lemon.flac", "/m/so-what.flac"], "none is of its server: Last.fm's, then the analysis'");
}

#[test]
fn the_analysis_brings_four_tracks_of_an_artist_and_never_the_same_song() {
    let lib = library();
    songs(&lib, 8);
    lib.connection().execute_batch("UPDATE tracks SET artist = 'AIMER ' WHERE id >= 100; UPDATE tracks SET title = 'Brave Shine' WHERE id = 100").unwrap();
    let near: Vec<(i64, f32)> = (0..8).map(|at| (100 + at, 0.01 * at as f32)).chain([(1, 0.0), (3, 0.5)]).collect();
    analyzed(&lib, &near);
    let mut from = seed("/m/brave.flac", "Brave Shine", "Aimer", false);
    from.queued.insert("/m/song-1.flac".into());
    played_lately(&lib, &[102]);
    let found = entries(&from, &Saved::default(), &lib, &nothing_alike);
    assert_eq!(found, ["/m/song-3.flac", "/m/song-4.flac", "/m/song-5.flac", "/m/song-6.flac", "/m/lemon.flac"],
        "what is queued or played lately takes no turn, and the seed's other copy stays out");
}

/// What a batch costs on a copy of a real library: `CHILPA_SCALE_LIBRARY`.
#[test]
#[ignore = "needs a copy of a library; run in release"]
fn a_batch_on_a_real_library() {
    let lib = Library::open_read_only(std::path::Path::new(&std::env::var("CHILPA_SCALE_LIBRARY").unwrap())).unwrap();
    let seeds = chilpa_sonic::like_seeds(&lib).unwrap();
    assert!(!seeds.is_empty());
    for row in lib.rows_by_id(&seeds).unwrap() {
        let path = lib.playable_track_paths(&[row.id]).unwrap().remove(&row.id).unwrap();
        let start = std::time::Instant::now();
        let found = entries(&seed(&path, &row.title, &row.artist, false), &Saved::default(), &lib, &|_, _| None);
        println!("{} tracks in {:.1} ms", found.len(), start.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(found.len(), BATCH);
    }
}
