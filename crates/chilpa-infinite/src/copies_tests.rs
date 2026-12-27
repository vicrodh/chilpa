//! Copies of what is queued, played or already coming in.

use super::tests::*;
use super::*;
use rusqlite::params;

/// Another file of the track `of`, with its names and nearly its length.
fn copy(lib: &Library, id: i64, of: i64, path: &str, rate: i64) {
    let kind = if path.starts_with("remote:") { "server" } else { "local" };
    lib.connection().execute(
        "INSERT INTO tracks(id, source_id, external_id, title, artist, duration_ms, bit_depth, sample_rate_hz, added_at)
         SELECT ?1, (SELECT id FROM sources WHERE kind = ?5), ?3, title, artist, duration_ms + 200, 16, ?4, 1 FROM tracks WHERE id = ?2",
        params![id, of, path, rate, kind]).unwrap();
}

/// A record of six in MP3 from 200 and in FLAC from 300, all analyzed, with
/// ten other songs around it.
fn twice() -> Library {
    let lib = library();
    songs(&lib, 10);
    let local = lib.source_id("local", "default").unwrap();
    let mut near: Vec<(i64, f32)> = vec![(1, 0.0)];
    for at in 0..6 {
        lib.connection().execute(
            "INSERT INTO tracks(id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)",
            params![200 + at, local, format!("/m/album-{at}.mp3"), format!("Part {at}"), format!("Player {at}"), 100_000 + at * 9_000]).unwrap();
        copy(&lib, 300 + at, 200 + at, &format!("/m/album-{at}.flac"), 44_100);
        near.extend([(200 + at, 0.01 * (at + 1) as f32), (300 + at, 0.01 * (at + 1) as f32)]);
    }
    near.extend((0..10).map(|at| (100 + at, 0.5 + at as f32 / 10.0)));
    analyzed(&lib, &near);
    lib
}

fn brave() -> Seed {
    seed("/m/brave.flac", "Brave Shine", "Aimer", false)
}

fn of_the_record(found: &[String]) -> Vec<&String> {
    found.iter().filter(|entry| entry.starts_with("/m/album-")).collect()
}

#[test]
fn a_better_copy_of_what_is_queued_does_not_come_in() {
    let lib = twice();
    let mut from = brave();
    from.queued.extend((0..6).map(|at| format!("/m/album-{at}.mp3")));
    let found = entries(&from, &Saved::default(), &lib, &nothing_alike);
    assert_eq!((of_the_record(&found).len(), found.len()), (0, 10), "{found:?}");
}

#[test]
fn a_second_batch_does_not_bring_the_copies_of_the_first() {
    let lib = twice();
    let mut from = brave();
    from.queued.extend((0..10).map(|at| format!("/m/song-{at}.flac")));
    // The first brought these by name, in the other format.
    from.queued.extend((0..6).map(|at| format!("/m/album-{at}.flac")));
    let known = |_: &str, _: &str| Some((0..6).map(|at| (format!("Player {at}"), format!("Part {at}"))).collect());
    lib.connection().execute_batch("UPDATE tracks SET bit_depth = 24, sample_rate_hz = 96000 WHERE id BETWEEN 200 AND 205").unwrap();
    let second = entries(&from, &Saved::default(), &lib, &known);
    assert!(second.is_empty(), "{second:?}");
}

#[test]
fn a_better_copy_of_what_played_lately_waits_too() {
    let lib = twice();
    played_lately(&lib, &[200, 201]);
    let found = entries(&brave(), &Saved::default(), &lib, &nothing_alike);
    assert_eq!(of_the_record(&found), ["/m/album-2.flac", "/m/album-3.flac", "/m/album-4.flac", "/m/album-5.flac"]);
}

#[test]
fn a_track_of_a_server_keeps_out_the_copies_on_this_computer_of_what_is_queued() {
    let lib = twice();
    copy(&lib, 400, 200, "remote:subsonic/home/part", 0);
    let mut from = seed("remote:subsonic/home/seed", "Seed", "Band", true);
    from.queued.extend(["remote:subsonic/home/part".to_string(), "/m/album-1.mp3".to_string()]);
    let known = |_: &str, _: &str| Some((0..3).map(|at| (format!("Player {at}"), format!("Part {at}"))).collect());
    let came = entries(&from, &Saved::default(), &lib, &known);
    assert_eq!(of_the_record(&came).len(), 1, "only the third is not there in some form: {came:?}");
}

#[test]
fn what_a_server_brings_is_asked_the_same() {
    let lib = twice();
    copy(&lib, 401, 201, "remote:subsonic/home/other", 0);
    let mut from = seed("remote:subsonic/home/seed", "Seed", "Band", true);
    from.queued.insert("/m/album-1.mp3".to_string());
    let net = Saved::default();
    net.replies.lock().unwrap().push(br#"{"subsonic-response":{"status":"ok","version":"1.16.1","similarSongs":{"song":[{"id":"other"},{"id":"s2"}]}}}"#.to_vec());
    assert_eq!(entries(&from, &net, &lib, &nothing_alike), ["remote:subsonic/home/s2"]);
}

#[test]
fn two_songs_with_one_title_and_no_artist_are_two_songs() {
    let lib = library();
    songs(&lib, 2);
    lib.connection().execute_batch("UPDATE tracks SET artist = '', title = 'Track 1', duration_ms = id * 1000 WHERE id >= 100").unwrap();
    analyzed(&lib, &[(1, 0.0), (100, 0.1), (101, 0.2)]);
    assert_eq!(entries(&brave(), &Saved::default(), &lib, &nothing_alike), ["/m/song-0.flac", "/m/song-1.flac"]);
}

/// N6.
#[test]
fn a_recording_whose_best_copy_is_hidden_comes_in_as_another() {
    let lib = library();
    songs(&lib, 1);
    copy(&lib, 300, 100, "/m/better.flac", 96_000);
    analyzed(&lib, &[(1, 0.0), (100, 0.1)]);
    lib.connection().execute("INSERT INTO blacklist_hidden_tracks (track_id) VALUES (300)", []).unwrap();
    let mut from = brave();
    from.hiding = true;
    assert_eq!(entries(&from, &Saved::default(), &lib, &nothing_alike), ["/m/song-0.flac"]);
}
