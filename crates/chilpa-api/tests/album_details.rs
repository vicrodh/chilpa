//! A record's details are what is already in memory: opening them asks its
//! source for nothing, whether its tracks were never read or were read long
//! ago. The source here is a process plugin that writes down each question.
//!
//! Each part is a process of its own, so the second one reads from the disk
//! what the first one left, with its times moved back.
#![cfg(target_os = "linux")]
use chilpa_api::navigation::{Route, Screen};
use chilpa_api::Chilpa;
use serde_json::Value;
use std::{os::unix::fs::PermissionsExt, path::{Path, PathBuf}, process::Command, time::{Duration, Instant}};

const PART: &str = "CHILPA_TEST_ALBUM_DETAILS";
const PLUGIN: &str = "com.test.details";
const ANSWERS: &str = r#"#!/usr/bin/bash
while IFS= read -r line; do
 id=$(printf '%s' "$line" | sed -E 's/.*"id":([0-9]+).*/\1/')
 printf '%s\n' "$line" >> /data/asked
 case "$line" in
 *'"method":"initialize"'*) result='{"protocol":1,"capabilities":{"pages":true},"name":"Details fixture"}' ;;
 *'"method":"album.get"'*) result='{"album":{"kind":"album","ref":"album:1","title":"Sampler","artist":"Various Artists","label":"Own Label"},"tracks":[{"kind":"track","ref":"track:1","title":"One","artist":"Ann","duration_ms":1000},{"kind":"track","ref":"track:2","title":"Two","artist":"Bea","duration_ms":1000},{"kind":"track","ref":"track:3","title":"Three","artist":"Ann, Bea","duration_ms":1000}]}' ;;
 *) result='{}' ;;
 esac
 printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
done
"#;

fn until<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(found) = found() { return found; }
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// How many times the source was asked for a record.
fn asked() -> usize {
    fn read(folder: &Path, found: &mut usize) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                read(&path, found);
            } else if path.file_name().is_some_and(|name| name == "asked") {
                *found += std::fs::read_to_string(&path).unwrap_or_default().matches("\"method\":\"album.get\"").count();
            }
        }
    }
    let mut found = 0;
    read(&PathBuf::from(std::env::var("XDG_DATA_HOME").unwrap()), &mut found);
    found
}

fn names(api: &mut Chilpa, id: i64) -> Vec<String> {
    let found: Value = api.source_album_details(id).unwrap();
    found["people"].as_array().unwrap().iter().map(|who| who["name"].as_str().unwrap().to_string()).collect()
}

/// The details, read again and again, and what the source heard meanwhile.
fn quietly(api: &mut Chilpa, id: i64) -> (Vec<String>, usize) {
    let before = asked();
    let named = names(api, id);
    for _ in 0..10 {
        api.poll();
        names(api, id);
        std::thread::sleep(Duration::from_millis(50));
    }
    (named, asked() - before)
}

fn unread() {
    let library = chilpa_library::Library::open(&chilpa_library::Library::default_path()).unwrap();
    library.state_credit("Ann, Bea", &["Ann".into(), "Bea".into()]).unwrap();
    drop(library);
    let mut api = Chilpa::new();
    api.load_plugins();
    assert_eq!(api.approve_plugin(PLUGIN), 1);
    // The disk is read on another thread, which replaces what was there.
    std::thread::sleep(Duration::from_millis(500));
    let id = until("the record has no card", || Some(api.native_reference_card(PLUGIN, "album:1")).filter(|id| *id < 0));
    assert_eq!(quietly(&mut api, id).1, 0, "its tracks were never read, and nobody asked for them");
    let before = api.source_entity_revision(id);
    until("the page's own question was not answered", || {
        api.poll();
        (!api.album_track_rows(id).is_empty()).then_some(())
    });
    assert_eq!(asked(), 1, "the page asks, and the source writes it down");
    assert_ne!(api.source_entity_revision(id), before, "an open panel is told");
    assert_eq!(names(&mut api, id), ["Ann", "Bea"], "it shows what the tracks added");
    let header: Value = serde_json::from_str(&api.album_artist_information(id)).unwrap();
    let counted = |joined: bool| header["artist_links"].as_array().unwrap().iter().filter(|who| (who["joined"] == true) == joined).map(|who| who["name"].as_str().unwrap()).collect::<Vec<_>>();
    assert_eq!((counted(false), counted(true)), (vec!["Ann", "Bea"], vec!["Ann, Bea"]), "the header counts those the panel has");
    let saved = PathBuf::from(std::env::var("XDG_CACHE_HOME").unwrap()).join("chilpa/source-catalog.json");
    until("the disk was not written", || std::fs::read_to_string(&saved).ok().filter(|text| text.contains("track:2")));
}

fn old() {
    let mut api = Chilpa::new();
    api.load_plugins();
    std::thread::sleep(Duration::from_millis(500));
    let id = until("the record did not come back", || Some(api.native_reference_card(PLUGIN, "album:1")).filter(|id| *id < 0));
    api.set_browse_route(&Route { screen: Screen::Album, id, key: String::new() });
    assert_eq!(quietly(&mut api, id), (vec!["Ann".to_string(), "Bea".to_string()], 0), "its tracks are old, and nobody asked for them");
    let before = asked();
    api.album_track_rows(id);
    until("the page does not read old tracks again", || (asked() > before).then_some(()));
}

#[test]
fn a_records_details_ask_nothing_of_its_source() {
    match std::env::var(PART).as_deref() {
        Ok("unread") => return unread(),
        Ok(_) => return old(),
        Err(_) => {}
    }
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("data/chilpa/plugins").join(PLUGIN);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("manifest.json"), r#"{"id":"com.test.details","name":"Details fixture","version":"0.1.0","api_version":1,"kind":"source","runtime":"process","capabilities":[{"type":"register_source"},{"type":"register_panel"}]}"#).unwrap();
    std::fs::write(folder.join("plugin"), ANSWERS).unwrap();
    std::fs::set_permissions(folder.join("plugin"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let profile = [("XDG_DATA_HOME", "data"), ("XDG_CONFIG_HOME", "config"), ("XDG_CACHE_HOME", "cache"), ("XDG_STATE_HOME", "state")]
        .map(|(key, name)| (key, dir.path().join(name)));
    let run = |part: &str| {
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "a_records_details_ask_nothing_of_its_source", "--nocapture"])
            .envs(profile.clone()).envs([(PART, part)]).status().unwrap();
        assert!(status.success(), "the part with {part} tracks failed");
    };
    run("unread");
    let file = dir.path().join("cache/chilpa/source-catalog.json");
    let mut store: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let mut moved = 0;
    for card in store["cards"].as_object_mut().unwrap().values_mut().filter(|card| card["tracks"].is_array()) {
        card["read_at"] = 1.into();
        moved += 1;
    }
    assert_eq!(moved, 1, "one record had its tracks read");
    std::fs::write(&file, store.to_string()).unwrap();
    run("old");
}
