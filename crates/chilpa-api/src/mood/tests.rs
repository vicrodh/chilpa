use super::*;
use chilpa_library::store::sonic::{Model, VECTOR_LENGTH};
use chilpa_sonic::Analyzer;

#[test]
fn a_plugin_nobody_knows_any_more_is_off_and_not_on_its_way_back() {
    let plugin = Plugin(Arc::default());
    let answer = plugin.call("analysis.status", serde_json::json!({}), Duration::from_secs(1));
    assert!(matches!(answer, Err(Fault::Off)));
    assert_eq!(Chilpa::new().mood_models().readiness(), Ok(Readiness::Off));
}

#[test]
fn the_reason_a_plugin_gives_beside_its_message_says_whose_fault_it_is() {
    let told = |data: Option<Value>| fault(NativeError::Rpc { code: -32000, message: "no".into(), data });
    let because = |reason: &str| told(Some(serde_json::json!({ "reason": reason })));
    assert!(matches!(because("busy"), Fault::Refused(said) if said == "no"));
    assert!(matches!(because("audio"), Fault::Audio(said) if said == "no"));
    assert!(matches!(because("disabled"), Fault::Off));
    assert!(matches!(because("downloading"), Fault::Unready(chilpa_sonic::Readiness::Downloading(None))));
    for none in [None, Some(serde_json::json!(7)), Some(serde_json::json!({"reason": "another"}))] {
        assert!(matches!(told(none), Fault::Said(said) if said == "no"), "as one that gives no reason");
    }
    assert!(matches!(fault(NativeError::Timeout), Fault::Said(_)));
}

#[test]
fn what_the_listener_decides_is_kept_and_raises_the_moods_revision_only() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("library.db");
    let library = Library::open(&path).unwrap();
    let local = library.source_id("local", "default").unwrap();
    for id in 1..=10 {
        library.connection().execute(
            "INSERT INTO tracks(id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?3, ?3, ?1 * 20000, 0)",
            rusqlite::params![id, local, format!("/m/{id}.flac")]).unwrap();
        library.hear_now(id, &Model::new("model", 1), [0.1, id as f32 / 10.0, 0.1, 0.1, 0.1, 0.1], &vec![0.5; VECTOR_LENGTH]).unwrap();
    }
    let api = Chilpa::new();
    let editor = MoodEditor { path, ..api.mood_editor() };
    let sad = || chilpa_sonic::mood(&library, "mood.sad", 1).unwrap().tracks.into_iter().map(|entry| entry.track).collect::<Vec<_>>();
    assert_eq!((sad(), api.moods_revision()), (vec![10, 9, 8], 0));
    assert_eq!(editor.reject("mood.sad", 9), Ok(true));
    assert_eq!((sad(), api.moods_revision()), (vec![10, 8], 1));
    assert_eq!(editor.reject("mood.none", 9), Ok(false));
    assert_eq!(editor.undo("mood.sad", 9), Ok(true));
    assert_eq!((sad(), api.moods_revision()), (vec![10, 9, 8], 2));
    assert_eq!(MoodEditor { path: editor.path.clone(), revision: editor.revision.clone(), hearing: true }.forget(), Ok(false));
    assert_eq!(editor.forget(), Ok(true));
    assert_eq!((sad(), api.moods_revision()), (vec![], 3));
}
