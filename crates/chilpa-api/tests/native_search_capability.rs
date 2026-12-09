//! Search asks only the native sources that say they search.
#![cfg(target_os = "linux")]
use chilpa_api::{Chilpa, Found};
use std::{os::unix::fs::PermissionsExt, time::{Duration, Instant}};

fn fixture(id: &str, name: &str, initialize: &str, search: &str) {
    let folder = Chilpa::plugins_dir().join(id);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("manifest.json"), format!(r#"{{"id":"{id}","name":"{name}","version":"0.1.0","api_version":1,"kind":"source","runtime":"process","capabilities":[{{"type":"register_source"}}]}}"#)).unwrap();
    std::fs::write(folder.join("plugin"), format!(r#"#!/usr/bin/bash
while IFS= read -r line; do
 id=$(printf '%s' "$line" | sed -E 's/.*"id":([0-9]+).*/\1/')
 case "$line" in
 *'"method":"initialize"'*) printf '{{"jsonrpc":"2.0","id":%s,"result":%s}}\n' "$id" '{initialize}' ;;
 *'"method":"search"'*) printf '{{"jsonrpc":"2.0","id":%s,%s}}\n' "$id" '{search}' ;;
 *) printf '{{"jsonrpc":"2.0","id":%s,"result":{{}}}}\n' "$id" ;;
 esac
done
"#)).unwrap();
    std::fs::set_permissions(folder.join("plugin"), std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn a_source_that_does_not_search_is_not_asked() {
    let dir = tempfile::tempdir().unwrap();
    for (key, folder) in [("XDG_DATA_HOME", "data"), ("XDG_CONFIG_HOME", "config"), ("XDG_CACHE_HOME", "cache")] {
        std::env::set_var(key, dir.path().join(folder));
    }
    fixture("com.test.searcher", "Searcher",
        r#"{"protocol":1,"capabilities":{"search":true}}"#,
        r#""result":{"tracks":[{"kind":"track","ref":"track:1","title":"Found"}]}"#);
    // A playlist importer: a source, but its `initialize` names no search.
    fixture("com.test.importer", "Importer",
        r#"{"protocol":1,"capabilities":{"playlist_import":1}}"#,
        r#""error":{"code":-32601,"message":"Unknown importer method."}"#);
    let mut api = Chilpa::new();
    api.load_plugins();
    assert_eq!(api.approve_plugin("com.test.searcher"), 1);
    assert_eq!(api.approve_plugin("com.test.importer"), 2, "both sources are usable");
    api.search_source_catalogs_filtered("music", "all", "", false);
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        api.poll();
        let rows = api.unified_found_rows(&Found::default(), "songs");
        let found = rows.iter().any(|r| r.kind() == 4 && r.title() == "Found");
        if found && !api.search_running() { break; }
        assert!(Instant::now() < end, "the searching source did not answer");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(api.search_problems(), Vec::<String>::new());
}
