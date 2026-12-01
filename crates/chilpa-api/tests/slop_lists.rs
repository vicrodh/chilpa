//! The AI Lists screen over a sandboxed fake plugin. The tests share the
//! process's XDG variables: run with `--test-threads=1`.
#![cfg(target_os = "linux")]
use serde_json::{json, Value};
use std::{os::unix::fs::PermissionsExt, time::{Duration, Instant}};

const ID: &str = "com.test.slop";
/// Answers the screen's methods and counts every call, so a test can ask
/// what reached it.
const FAKE: &str = r#"#!/usr/bin/python3
import json,sys
calls={}
made=[]
started=False
edits=[]
rows=[{'title':'A','artist':'X','source':'com.test.cloud','ref':'t:1','duration_ms':1000},{'title':'B','artist':'Y','source':'com.test.cloud','ref':'t:2','duration_ms':2000}]
for line in sys.stdin:
    q=json.loads(line);m=q.get('method');p=q.get('params',{})
    if 'id' not in q: continue
    calls[m]=calls.get(m,0)+1
    if m=='initialize': r={'protocol':1,'capabilities':{'slop_lists':1,'settings':True}}
    elif m=='slop.options': r={'connected':True,'provider':'other','model':'fake','recent':[]}
    elif m=='slop.status': r={'phase':'review' if made or edits else 'asking' if started else 'idle','busy':started and not made,'rows':rows if edits or made else [],'made':made}
    elif m in ('slop.remove','slop.move'): edits.append({'method':m,'params':p});r={}
    elif m=='slop.edits': r=edits
    elif m=='slop.start': started=True;r={}
    elif m=='slop.create':
        made.append({'grant':p.get('grant',''),'target':p.get('target'),'title':p.get('title'),'folder':p.get('folder')});r={'ref':str(len(made)),'added':0}
    elif m=='slop.calls': r=calls
    else: r={}
    print(json.dumps({'jsonrpc':'2.0','id':q['id'],'result':r}),flush=True)
"#;

fn install() {
    let folder = chilpa_api::Chilpa::plugins_dir().join(ID);
    std::fs::create_dir_all(&folder).unwrap();
    let capabilities = json!([{"type":"library_read"},{"type":"plugins_read"},{"type":"playlists_write"}]);
    std::fs::write(folder.join("manifest.json"), json!({"id":ID,"name":"AI Lists","version":"0.1.0","api_version":1,"kind":"source","runtime":"process","capabilities":capabilities}).to_string()).unwrap();
    std::fs::write(folder.join("plugin"), FAKE).unwrap();
    std::fs::set_permissions(folder.join("plugin"), std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn fresh_profile() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("XDG_DATA_HOME", dir.path().join("data"));
    std::env::set_var("XDG_CACHE_HOME", dir.path().join("cache"));
    std::env::set_var("XDG_CONFIG_HOME", dir.path().join("config"));
    dir
}

fn running() -> chilpa_api::Chilpa {
    install();
    let mut api = chilpa_api::Chilpa::new();
    api.load_plugins();
    assert_eq!(api.approve_plugin(ID), 1);
    api
}

/// The screen's document once `ready` holds, read the way its timer does.
fn wait(api: &mut chilpa_api::Chilpa, ready: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let state: Value = serde_json::from_str(&api.slop_lists_json()).unwrap();
        if ready(&state) {
            return state;
        }
        assert!(Instant::now() < deadline, "timed out: {state}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn calls(api: &chilpa_api::Chilpa, method: &str) -> u64 {
    let counted = api.native_call(ID, "slop.calls", json!({}), Duration::from_secs(10)).unwrap();
    counted[method].as_u64().unwrap_or(0)
}

#[test]
fn the_screen_appears_only_while_an_approved_slop_list_plugin_runs() {
    let _profile = fresh_profile();
    install();
    let mut api = chilpa_api::Chilpa::new();
    api.load_plugins();
    assert!(!api.slop_lists_available(), "installed, never approved");
    let sources: Value = serde_json::from_str(&api.sources_json()).unwrap();
    assert_eq!(sources["slop_lists"], false);
    assert_eq!(api.approve_plugin(ID), 1);
    assert!(api.slop_lists_available());
    let sources: Value = serde_json::from_str(&api.sources_json()).unwrap();
    assert_eq!(sources["slop_lists"], true, "the sidebar learns of it through the sources' revision");
    let state = wait(&mut api, |s| s["options"]["connected"] == true);
    assert_eq!((state["installed"].as_bool(), state["plugin"].as_str()), (Some(true), Some(ID)), "{state}");
    assert_eq!(state["folder"], "AI Lists");
}

#[test]
fn create_grants_one_destination_and_puts_the_playlist_in_the_ai_lists_folder() {
    let _profile = fresh_profile();
    let mut api = running();
    assert!(api.playlist_folders().is_empty(), "a new library");
    wait(&mut api, |s| s["options"]["connected"] == true);
    api.slop_lists_command("create", &json!({"target":"local","title":"T"}).to_string());
    let state = wait(&mut api, |s| s["state"]["made"].as_array().is_some_and(|m| m.len() == 1) && s["pending"] == false);
    let made = &state["state"]["made"][0];
    assert_eq!(made["grant"].as_str().map(str::len), Some(64), "a grant for this write: {made}");
    assert_eq!((made["target"].as_str(), made["title"].as_str()), (Some("local"), Some("T")));
    let folders: Vec<_> = api.playlist_folders().into_iter().filter(|f| f.name == "AI Lists").collect();
    assert_eq!(folders.len(), 1);
    assert_eq!(made["folder"].as_i64(), Some(folders[0].id));
    api.slop_lists_command("create", &json!({"target":"local","title":"U"}).to_string());
    let state = wait(&mut api, |s| s["state"]["made"].as_array().is_some_and(|m| m.len() == 2));
    assert_eq!(state["state"]["made"][1]["folder"].as_i64(), Some(folders[0].id), "the folder is made once");
    assert_eq!(api.playlist_folders().iter().filter(|f| f.name == "AI Lists").count(), 1);
    assert_ne!(state["state"]["made"][0]["grant"], state["state"]["made"][1]["grant"], "each write its own grant");
}

#[test]
fn the_screen_waits_until_it_reads_where_a_request_stands() {
    let _profile = fresh_profile();
    let mut api = running();
    let first: Value = serde_json::from_str(&api.slop_lists_json()).unwrap();
    assert_eq!(first["pending"], true, "the status is not read yet: {first}");
    let idle = wait(&mut api, |s| s["pending"] == false);
    assert_eq!(idle["state"]["phase"], "idle", "{idle}");
    api.slop_lists_command("start", &json!({"mode":"playlist","count":10,"from":{"kind":"any"},"prompt":"p"}).to_string());
    let after = wait(&mut api, |s| s["pending"] == false);
    assert_eq!(after["state"]["phase"], "asking", "the wait ends with the request's own status: {after}");
}

#[test]
fn the_rows_under_review_are_track_rows_whose_actions_reach_the_plugin() {
    let _profile = fresh_profile();
    let mut api = running();
    wait(&mut api, |s| s["pending"] == false);
    // An edit puts the fake in review with two source rows.
    api.slop_lists_command("move", &json!({"row": 0, "to": 1}).to_string());
    wait(&mut api, |s| s["state"]["rows"].as_array().is_some_and(|r| r.len() == 2) && s["pending"] == false);
    let (entries, keys) = api.slop_lists_rows();
    assert_eq!(keys, ["slop:0", "slop:1"]);
    let titles: Vec<String> = entries.iter().filter_map(|e| match e { chilpa_api::TrackEntry::Track(t) => Some(t.title.clone()), _ => None }).collect();
    assert_eq!(titles, ["A", "B"]);
    assert!(entries.iter().all(|e| matches!(e, chilpa_api::TrackEntry::Track(t) if t.available && !t.path.is_empty())), "a source row plays through its source");
    let menu: Vec<String> = api.listen_menu("slop:1").iter().filter_map(|i| i["act"].as_str().map(str::to_owned)).collect();
    assert_eq!(menu, ["play", "listen:remove"]);
    assert!(api.listen_row_action("slop:1", "remove", ""));
    assert!(api.listen_row_action("slop:1", "move", "slop:0"));
    assert!(!api.listen_row_action("slop:1", "move", "slop:1"), "a row does not move onto itself");
    let deadline = Instant::now() + Duration::from_secs(10);
    let edits = loop {
        let _ = api.slop_lists_json();
        let edits = api.native_call(ID, "slop.edits", json!({}), Duration::from_secs(10)).unwrap();
        if edits.as_array().is_some_and(|e| e.len() == 3) { break edits; }
        assert!(Instant::now() < deadline, "the row actions reach the plugin: {edits}");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(edits[1], json!({"method": "slop.remove", "params": {"row": 1}}));
    assert_eq!(edits[2], json!({"method": "slop.move", "params": {"row": 1, "to": 0}}), "two quick commands both go, in their order");
}

#[test]
fn a_hidden_screen_does_not_poll() {
    let _profile = fresh_profile();
    let api = running();
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(calls(&api, "slop.status"), 0, "nothing read the screen's document");
    assert_eq!(calls(&api, "slop.options"), 0);
    assert!(api.slop_lists_available(), "the sidebar's question asks the plugin nothing");
    assert_eq!(calls(&api, "slop.status"), 0);
    let mut api = api;
    wait(&mut api, |s| s["options"]["connected"] == true);
    let deadline = Instant::now() + Duration::from_secs(10);
    while calls(&api, "slop.status") == 0 {
        assert!(Instant::now() < deadline, "the shown screen polls");
        let _ = api.slop_lists_json();
        std::thread::sleep(Duration::from_millis(400));
    }
}
