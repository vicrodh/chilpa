//! Runs of a server's covers against saved answers of real servers, into a
//! library in memory: its playlists' covers.

use super::super::tests::{answer, navidrome, never, subsonic, Saved, JPEG};
use super::super::{reading, run, Event};
use super::*;

/// Navidrome's answer for its second playlist, with nothing in it.
const EMPTY: &str = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","playlist":{"id":"0QwErTyUiOpAsDfGhJkLzX","name":"Empty for now","entry":[]}}}"#;

#[test]
fn a_subsonic_playlist_with_cover_art_fetches_its_cover_and_one_without_falls_back() {
    let lab = subsonic();
    assert_eq!(run(&lab.lib, &navidrome(Saved::default()), &lab.keys, &Mutex::new(()), lab.source, &|_| {}, &never), Event::Finished { source: lab.source, gone: 0 });
    // Fetch album covers first so a playlist without coverArt has track covers to fall back to.
    assert_eq!(covers(&lab.lib, &Saved::default().jpeg("a1").jpeg("a2").jpeg("a3"), &lab.keys, &Mutex::new(()), lab.source, 0, &never), None);

    let mut listing = answer("navidrome/subsonic-playlists.json");
    let second = &mut listing["subsonic-response"]["playlists"]["playlist"][1];
    second["name"] = serde_json::json!("No Cover");
    second.as_object_mut().unwrap().remove("coverArt");

    let mut without_cover = answer("navidrome/subsonic-playlist.json");
    without_cover["subsonic-response"]["playlist"]["id"] = serde_json::json!("0QwErTyUiOpAsDfGhJkLzX");
    without_cover["subsonic-response"]["playlist"]["name"] = serde_json::json!("No Cover");
    without_cover["subsonic-response"]["playlist"].as_object_mut().unwrap().remove("coverArt");

    let lists = Saved::default().body(&listing.to_string()).file("navidrome/subsonic-playlist.json").body(&without_cover.to_string());
    assert_eq!(reading::read(&lab.lib, &lists, &lab.keys, lab.source, &Mutex::new(()), &never), Event::Playlists { source: lab.source, kept: 2, left_out: 0 });

    let cover_net = Saved::default().jpeg("playlist-cover");
    assert_eq!(covers(&lab.lib, &cover_net, &lab.keys, &Mutex::new(()), lab.source, 0, &never), None);
    let asked = cover_net.asked();
    assert_eq!(asked.len(), 1, "only the playlist with coverArt asks for one: {asked:?}");
    assert!(asked[0].contains("/rest/getCoverArt.view?"), "{}", asked[0]);
    assert!(asked[0].contains("id=pl-5tL2pRqWm9XbKc3VdNf8Gh_0"), "{}", asked[0]);
    assert!(asked[0].contains("u=lab&t=") && asked[0].contains("&s="), "uses server auth: {}", asked[0]);

    let instance = lab.lib.server(lab.source).unwrap().unwrap().instance;
    let stored = lab.lib.playlists().unwrap();
    let road = stored.iter().find(|p| p.name == "Road Trip").unwrap();
    let art = road.artwork_path.as_deref().expect("Road Trip has its own cover");
    assert!(art.starts_with(&covers_dir(&instance).display().to_string()), "{art}");
    assert_eq!(std::fs::read(art).unwrap(), [JPEG, b"playlist-cover"].concat());

    let plain = stored.iter().find(|p| p.name == "No Cover").unwrap();
    assert_eq!(plain.artwork_path, None, "without coverArt, falls back instead of keeping a fake cover");
    assert!(!lab.lib.playlist_covers(plain.id, 4).unwrap().is_empty(), "falls back to its tracks' album covers");

    // Cached: a second run makes no network request.
    let quiet = Saved::default();
    assert_eq!(covers(&lab.lib, &quiet, &lab.keys, &Mutex::new(()), lab.source, 0, &never), None);
    assert!(quiet.asked().is_empty(), "cached cover is not fetched again");

    // Replacing coverArt on the server fetches the new cover and deletes the old cached file.
    let old_art = art.to_string();
    listing["subsonic-response"]["playlists"]["playlist"][0]["coverArt"] = serde_json::json!("pl-5tL2pRqWm9XbKc3VdNf8Gh_9");
    let mut updated_road = answer("navidrome/subsonic-playlist.json");
    updated_road["subsonic-response"]["playlist"]["coverArt"] = serde_json::json!("pl-5tL2pRqWm9XbKc3VdNf8Gh_9");
    let reread = Saved::default().body(&listing.to_string()).body(&updated_road.to_string()).body(&without_cover.to_string());
    assert_eq!(reading::read(&lab.lib, &reread, &lab.keys, lab.source, &Mutex::new(()), &never), Event::Playlists { source: lab.source, kept: 2, left_out: 0 });
    let replaced_net = Saved::default().jpeg("playlist-cover-v2");
    assert_eq!(covers(&lab.lib, &replaced_net, &lab.keys, &Mutex::new(()), lab.source, 0, &never), None);
    assert_eq!(replaced_net.asked().len(), 1);
    assert!(replaced_net.asked()[0].contains("id=pl-5tL2pRqWm9XbKc3VdNf8Gh_9"));
    let new_art = lab.lib.playlists().unwrap().into_iter().find(|p| p.name == "Road Trip").unwrap().artwork_path.unwrap();
    assert_ne!(new_art, old_art, "new cover id lands at a fresh path");
    assert!(!std::path::Path::new(&old_art).exists(), "superseded cached file is removed");
    assert_eq!(std::fs::read(&new_art).unwrap(), [JPEG, b"playlist-cover-v2"].concat());
    let _ = std::fs::remove_dir_all(covers_dir(&instance));
}

/// The window reads its playlists again only for a run that changed the
/// cover of one of them: a run with nothing to change says nothing.
#[test]
fn a_run_of_covers_says_when_it_changed_a_playlist_s_cover() {
    let lab = subsonic();
    assert_eq!(run(&lab.lib, &navidrome(Saved::default()), &lab.keys, &Mutex::new(()), lab.source, &|_| {}, &never), Event::Finished { source: lab.source, gone: 0 });
    assert_eq!(covers(&lab.lib, &Saved::default().jpeg("a1").jpeg("a2").jpeg("a3"), &lab.keys, &Mutex::new(()), lab.source, 0, &never), None);
    let mut listing = answer("navidrome/subsonic-playlists.json");
    listing["subsonic-response"]["playlists"]["playlist"][1].as_object_mut().unwrap().remove("coverArt");
    let lists = Saved::default().body(&listing.to_string()).file("navidrome/subsonic-playlist.json").body(EMPTY);
    assert_eq!(reading::read(&lab.lib, &lists, &lab.keys, lab.source, &Mutex::new(()), &never), Event::Playlists { source: lab.source, kept: 2, left_out: 0 });

    let mut changed = false;
    assert_eq!(covers_from(&lab.lib, &Saved::default().jpeg("playlist-cover"), &lab.keys, &Mutex::new(()), lab.source, CoverCursor::start(), &never, &mut changed), None);
    assert!(changed, "Road Trip has its cover now");
    let mut changed = false;
    let quiet = Saved::default();
    assert_eq!(covers_from(&lab.lib, &quiet, &lab.keys, &Mutex::new(()), lab.source, CoverCursor::start(), &never, &mut changed), None);
    assert!(quiet.asked().is_empty() && !changed, "nothing to change, nothing said");
    let _ = std::fs::remove_dir_all(covers_dir(&lab.lib.server(lab.source).unwrap().unwrap().instance));
}

#[test]
fn a_subsonic_playlist_cover_error_falls_back_and_retries_are_bounded() {
    let lab = subsonic();
    assert_eq!(run(&lab.lib, &navidrome(Saved::default()), &lab.keys, &Mutex::new(()), lab.source, &|_| {}, &never), Event::Finished { source: lab.source, gone: 0 });
    assert_eq!(covers(&lab.lib, &Saved::default().jpeg("a1").jpeg("a2").jpeg("a3"), &lab.keys, &Mutex::new(()), lab.source, 0, &never), None);

    // First playlist has coverArt only in getPlaylist (getPlaylists omitted it);
    // second has coverArt in getPlaylists and gets a transient 503.
    let mut listing = answer("navidrome/subsonic-playlists.json");
    listing["subsonic-response"]["playlists"]["playlist"][0].as_object_mut().unwrap().remove("coverArt");
    let lists = Saved::default().body(&listing.to_string()).file("navidrome/subsonic-playlist.json").body(EMPTY);
    assert_eq!(reading::read(&lab.lib, &lists, &lab.keys, lab.source, &Mutex::new(()), &never), Event::Playlists { source: lab.source, kept: 2, left_out: 0 });
    assert_eq!(lab.lib.pending_server_playlist_covers_after(lab.source, 0, 10).unwrap().len(), 2);

    // Subsonic JSON error (HTTP 200) for first playlist -> rejected, marked fetched, no artwork_path.
    // Transient network error for second -> retried up to COVER_TRIES times, then stops.
    let json_err = r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":70,"message":"Cover art not found"}}}"#;
    let first_try = Saved::default().body(json_err).silence();
    assert_eq!(covers(&lab.lib, &first_try, &lab.keys, &Mutex::new(()), lab.source, 0, &never), None);
    let stored = lab.lib.playlists().unwrap();
    assert_eq!(stored.iter().find(|p| p.name == "Road Trip").unwrap().artwork_path, None);
    assert_eq!(lab.lib.pending_server_playlist_covers_after(lab.source, 0, 10).unwrap().len(), 1, "only the transient failure stays pending");

    for _ in 1..chilpa_library::store::servers::COVER_TRIES {
        assert_eq!(covers(&lab.lib, &Saved::default().silence(), &lab.keys, &Mutex::new(()), lab.source, 0, &never), None);
    }
    assert!(lab.lib.pending_server_playlist_covers_after(lab.source, 0, 10).unwrap().is_empty(), "bounded retries stop after COVER_TRIES");
    let _ = std::fs::remove_dir_all(covers_dir(&lab.lib.server(lab.source).unwrap().unwrap().instance));
}
