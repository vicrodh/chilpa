use crate::Chilpa;
use serde_json::{json, Value};

fn library() -> chilpa_library::Library {
    let lib = chilpa_library::Library::in_memory().unwrap();
    let local = lib.source_id("local", "default").unwrap();
    lib.connection()
        .execute_batch(&format!(
            "INSERT INTO albums(id, title, album_artist) VALUES (1, 'Set', 'Band');
             INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, duration_ms, added_at) VALUES
               (7, {local}, '/m/a.flac', 'One', 'Band', 1, 60000, 0),
               (8, {local}, '/m/b.flac', 'Two', 'Band', 1, 60000, 0),
               (9, {local}, '/m/c.flac', 'Three', 'Other', NULL, 60000, 0);"
        ))
        .unwrap();
    lib
}

fn api() -> Chilpa {
    let mut api = Chilpa::new();
    api.library = Some(library());
    api
}

fn remote(api: &Chilpa, source: &str, kind: &str, id: &str) -> i64 {
    api.catalog.adopt(source, None, &crate::source_search::RemoteFound {
        source: source.into(), name: "Catalog".into(), id: id.into(), title: "Item".into(),
        detail: String::new(), art: String::new(), duration_ms: 0,
        collection: kind != "track", entity: kind.into(), item: None, no_audio: false,
    })
}

fn parsed(text: String) -> Value {
    serde_json::from_str(&text).unwrap()
}

fn entry(api: &mut Chilpa, kind: &str, ids: &str, text: &str) -> Value {
    let menu = parsed(api.tags_menu_json(kind, ids));
    menu[0]["children"].as_array().unwrap().iter().find(|entry| entry["text"] == text).cloned().unwrap_or(Value::Null)
}

#[test]
fn a_toggle_puts_a_tag_on_every_track_or_takes_it_off() {
    let mut api = api();
    let tag = parsed(api.tags_apply_json("tracks", "[7]", "Night", 0, true))["tag"].as_i64().unwrap();
    let night = entry(&mut api, "tracks", "[7, 8]", "Night");
    assert_eq!((night["checked"].clone(), night["hint"].clone()), (json!(false), json!(chilpa_i18n::t_args("{} of {}", &["1", "2"]))));
    assert_eq!(night["act"], format!("tags:toggle:{tag}"));
    assert_eq!(parsed(api.tags_call_json(&format!("tags:toggle:{tag}"), "tracks", "[7, 8]"))["on"], json!(true));
    assert_eq!(entry(&mut api, "tracks", "[7, 8]", "Night")["checked"], json!(true));
    assert_eq!(parsed(api.tags_call_json(&format!("tags:toggle:{tag}"), "tracks", "[7, 8]"))["on"], json!(false));
    assert_eq!(entry(&mut api, "tracks", "[7, 8]", "Night")["checked"], json!(false));
    assert_eq!(parsed(api.tags_call_json("tags:edit", "tracks", "[7]"))["edit"], json!(true));
}

#[test]
fn a_record_tag_reaches_its_tracks_and_stays_on_them() {
    let mut api = api();
    api.tags_apply_json("album", "[1]", "Night", 0, true);
    let night = entry(&mut api, "tracks", "[7]", "Night");
    assert_eq!((night["checked"].clone(), night["enabled"].clone(), night["hint"].clone()), (json!(true), json!(false), json!(chilpa_i18n::t("from its record"))));
    let record = entry(&mut api, "album", "[1]", "Night");
    assert_eq!((record["checked"].clone(), record["enabled"].clone()), (json!(true), json!(true)));
}

#[test]
fn a_source_track_takes_a_tag_by_its_identity() {
    let mut api = api();
    let song = remote(&api, "test.catalog.one", "track", "9");
    assert!(song < 0);
    let applied = parsed(api.tags_apply_json("tracks", &format!("[{song}]"), "Night", 0, true));
    assert_eq!(applied["changed"], json!(1));
    let tagged = api.library().unwrap().source_item_tags().unwrap();
    assert_eq!(tagged.len(), 1);
    assert_eq!(tagged.keys().next().unwrap().0, "test.catalog.one");
    assert_eq!(entry(&mut api, "tracks", &format!("[{song}]"), "Night")["checked"], json!(true));
    let unknown = parsed(api.tags_menu_json("tracks", "[-999999]"));
    assert_eq!(unknown, json!([]), "an id the catalog does not know takes no tag");
}

/// The analyzer heard this in a track.
fn hear(api: &mut Chilpa, track: i64, scores: [f32; 6]) {
    let model = chilpa_library::store::sonic::Model::new("model", 1);
    let vector = vec![0.5; chilpa_library::store::sonic::VECTOR_LENGTH];
    assert!(api.library().unwrap().hear_now(track, &model, scores, &vector).unwrap());
}

#[test]
fn without_the_analyzer_nothing_of_it_is_offered() {
    let mut api = api();
    hear(&mut api, 7, [0.9; 6]);
    assert_eq!(parsed(api.tags_mood_state_json())["state"], json!("absent"));
    let menu = parsed(api.tags_menu_json("tracks", "[7]"));
    assert!(!menu.to_string().contains("tags:word:"), "no mood word without the plugin: {menu}");
    let editor = parsed(api.tags_editor_json("tracks", "[7]"));
    assert_eq!((editor["mood"].clone(), editor["suggested"].clone()), (json!(false), json!([])));
}

#[test]
fn with_the_analyzer_its_words_are_offered_and_taken() {
    super::ANALYZER_RUNNING.with(|running| running.set(true));
    let mut api = api();
    assert_eq!(parsed(api.tags_mood_state_json())["state"], json!("setup"), "running, nothing analyzed yet");
    hear(&mut api, 7, [0.1, 0.1, 0.95, 0.1, 0.1, 0.1]);
    hear(&mut api, 8, [0.1; 6]);
    let moods = std::collections::HashMap::from([(7, "mood.relaxed")]);
    api.library().unwrap().set_sonic_moods(&chilpa_library::store::sonic::Model::new("model", 1), &moods, &[]).unwrap();
    assert_eq!(parsed(api.tags_mood_state_json()), json!({"state": "ready", "analyzed": 2}));
    let word = entry(&mut api, "tracks", "[7]", &chilpa_i18n::t("Relaxed"));
    assert_eq!(word["act"], json!("tags:word:mood.relaxed"));
    assert_eq!(entry(&mut api, "tracks", "[8]", &chilpa_i18n::t("Relaxed")), Value::Null, "not a relaxed track");
    let editor = parsed(api.tags_editor_json("tracks", "[7]"));
    assert_eq!((editor["mood"].clone(), editor["suggested"].clone()), (json!(true), json!([{"key": "mood.relaxed", "label": chilpa_i18n::t("Relaxed")}])));
    let taken = parsed(api.tags_call_json("tags:word:mood.relaxed", "tracks", "[7]"));
    assert!(taken["tag"].as_i64().is_some(), "{taken}");
    let tags = api.library().unwrap().tags().unwrap();
    assert_eq!((tags[0].group.as_str(), tags[0].word_key.as_deref()), ("mood", Some("mood.relaxed")));
    assert_eq!(entry(&mut api, "tracks", "[7]", &chilpa_i18n::t("Relaxed"))["checked"], json!(true), "now it is one of its tags");
    super::ANALYZER_RUNNING.with(|running| running.set(false));
}

#[test]
fn the_cloud_weighs_words_by_use_and_then_by_what_they_share() {
    let mut api = api();
    let a = parsed(api.tags_apply_json("tracks", "[7, 8]", "Night", 0, true))["tag"].as_i64().unwrap();
    let b = parsed(api.tags_apply_json("tracks", "[8]", "Drive", 0, true))["tag"].as_i64().unwrap();
    let value = |cloud: &Value, id: i64| cloud["tags"].as_array().unwrap().iter().find(|t| t["id"] == id).unwrap()["value"].clone();
    let all = parsed(api.tags_cloud_json("[]"));
    assert_eq!((value(&all, a), value(&all, b)), (json!(2), json!(1)));
    let picked = parsed(api.tags_cloud_json(&format!("[{b}]")));
    assert_eq!((value(&picked, a), value(&picked, b)), (json!(1), json!(1)));
    assert_eq!((picked["count"].clone(), picked["ms"].clone()), (json!(1), json!(60000)));
    let layout = parsed(api.tags_pack_json(&json!([{"id": a, "unit": 0.55, "bold": 0.6, "value": 2, "picked": false}]).to_string(), 600.0, 200.0));
    assert_eq!(layout["words"][0]["shown"], json!(true));
}

#[test]
fn an_occasion_list_saved_from_the_window_holds_its_tracks() {
    let mut api = api();
    let a = parsed(api.tags_apply_json("tracks", "[7, 9]", "Night", 0, true))["tag"].as_i64().unwrap();
    let saved = parsed(api.tag_list_save_json(&json!({"name": "Road", "all_of": [a]}).to_string()));
    let playlist = saved["playlist"].as_i64().unwrap();
    let lists = parsed(api.tag_lists_json());
    assert_eq!((lists[0]["name"].clone(), lists[0]["count"].clone()), (json!("Road"), json!(2)));
    api.tags_apply_json("tracks", "[8]", "", a, true);
    assert_eq!(parsed(api.tag_lists_json())[0]["count"], json!(3), "tagging writes the list again");
    let preview = parsed(api.tag_list_preview_json(&json!({"all_of": [a], "minutes": 1}).to_string()));
    assert_eq!((preview["matched"].clone(), preview["picked"].clone()), (json!(3), json!(1)));
    assert!(parsed(api.tag_list_copy_json(playlist, "Road today"))["playlist"].as_i64().unwrap() > playlist);
    assert!(parsed(api.tag_list_save_json(&json!({"name": "Empty"}).to_string()))["error"].is_string());
}

#[test]
fn an_occasion_list_is_not_changed_by_hand() {
    let mut api = api();
    let a = parsed(api.tags_apply_json("tracks", "[7, 8, 9]", "Night", 0, true))["tag"].as_i64().unwrap();
    let playlist = parsed(api.tag_list_save_json(&json!({"name": "Road", "all_of": [a]}).to_string()))["playlist"].as_i64().unwrap();
    assert!(api.playlist(playlist).is_some_and(|list| list.mixed), "it is still one of the library's own");
    assert!(!api.move_in_playlist(playlist, 0, 1), "its order is the rule's");
    assert!(!api.remove_from_playlist(playlist, 0));
    assert_eq!(api.remove_tracks_from_playlist(playlist, &[7]), 0);
    assert_eq!(parsed(api.tag_lists_json())[0]["count"], json!(3));
    let copy = parsed(api.tag_list_copy_json(playlist, "Road today"))["playlist"].as_i64().unwrap();
    assert!(api.move_in_playlist(copy, 0, 1), "a copy is an ordinary list");
}

#[test]
fn renaming_onto_another_tag_says_why() {
    let mut api = api();
    let a = parsed(api.tags_apply_json("tracks", "[7]", "Night", 0, true))["tag"].as_i64().unwrap();
    api.tags_apply_json("tracks", "[7]", "Drive", 0, true);
    let refused = parsed(api.tags_edit_json(&json!({"op": "rename", "id": a, "name": "drive"}).to_string()));
    assert_eq!(refused["error"], json!(chilpa_i18n::t("Another tag already has that name.")));
    assert_eq!(parsed(api.tags_edit_json(&json!({"op": "regroup", "id": a, "group": "occasion"}).to_string()))["ok"], json!(true));
    assert_eq!(parsed(api.tags_edit_json(&json!({"op": "delete", "id": a}).to_string()))["ok"], json!(true));
    assert_eq!(parsed(api.tags_json()).as_array().unwrap().len(), 1);
}

#[test]
fn another_copy_of_a_recording_is_offered_without_the_analyzer() {
    let lib = library();
    lib.connection().execute_batch("UPDATE tracks SET isrc = 'USAAA0000001' WHERE id IN (7, 9);").unwrap();
    let night = lib.create_tag("Night", "mine").unwrap();
    lib.tag_tracks(night, &[7], true, "hand").unwrap();
    let reader = crate::Reader::of(lib);
    let found = parsed(reader.tags_suggestions_json(false));
    let group = &found["groups"][0];
    assert_eq!((group["reason"].clone(), group["label"].clone(), group["tracks"][0]["id"].clone()), (json!("recording"), json!("Night"), json!(9)));
    let mut api = Chilpa::new();
    api.library = Some(reader.lib);
    assert_eq!(parsed(api.tags_dismiss_json(&json!({"key": format!("tag:{night}"), "tracks": [9]}).to_string()))["dismissed"], json!(1));
    let reader = crate::Reader::of(api.library.take().unwrap());
    assert_eq!(parsed(reader.tags_suggestions_json(false))["groups"], json!([]), "turned down, it does not come back");
}

#[test]
fn tags_go_to_a_file_and_come_back() {
    let mut api = api();
    api.tags_apply_json("tracks", "[7]", "Night", 0, true);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("tags.json");
    let path = path.to_str().unwrap();
    assert_eq!(parsed(api.tags_export(path))["tags"], json!(1));
    let mut other = Chilpa::new();
    other.library = Some(library());
    let done = parsed(other.tags_import(path));
    assert_eq!((done["tags"].clone(), done["links"].clone(), done["missing"].clone()), (json!(1), json!(1), json!(0)));
    std::fs::write(path, "{}").unwrap();
    assert_eq!(parsed(other.tags_import(path))["error"], json!(chilpa_i18n::t("That file is not a tags file.")));
}
