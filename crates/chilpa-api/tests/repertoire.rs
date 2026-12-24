//! Periods and instruments through the facade, in a disposable profile.
use chilpa_library::Library;
use chilpa_tags::{RoleCredit, Tags};
use std::process::Command;

fn track(lib: &Library, id: i64, genre: &str, work: &str, composer: &str, performers: &[&str], orchestra: bool) {
    let source = lib.source_id("local", "default").unwrap();
    let album = lib.source_edition(source, work, work, "Somebody", None).unwrap();
    lib.connection().execute("INSERT INTO tracks(id, source_id, external_id, title, album_id, track_number, present, added_at) VALUES(?1, ?2, ?3, 'Track', ?4, ?1, 1, 1)",
        rusqlite::params![id, source, format!("/m/{id}.flac"), album]).unwrap();
    lib.connection().execute("INSERT OR IGNORE INTO genres(name) VALUES(?1)", [genre]).unwrap();
    lib.connection().execute("INSERT INTO track_genres(track_id, genre_id) SELECT ?1, id FROM genres WHERE name = ?2", rusqlite::params![id, genre]).unwrap();
    let tags = Tags {
        work: Some(work.into()), composers: vec![composer.into()], performers: performers.iter().map(|name| name.to_string()).collect(),
        roles: if orchestra { vec![RoleCredit { role: "orchestra", name: "Town Orchestra".into() }] } else { Vec::new() },
        ..Default::default()
    };
    lib.save_track_classical_records(id, Some(album), &tags, "tag").unwrap();
}

fn names(page: &serde_json::Value, rows: &str) -> Vec<String> {
    page["sections"].as_array().unwrap().iter().map(|section| format!("{}: {}", section["name"].as_str().unwrap(),
        section[rows].as_array().unwrap().iter().map(|row| row["name"].as_str().unwrap()).collect::<Vec<_>>().join(" | "))).collect()
}

#[test]
fn the_library_is_read_by_period_and_by_instrument() {
    isolated("the_library_is_read_by_period_and_by_instrument", || {
        let path = chilpa_dirs::data().join("library.db");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        {
            let lib = Library::open(&path).unwrap();
            track(&lib, 1, "Classical", "Cello Suite No. 10", "Johann Sebastian Bach", &[], false);
            track(&lib, 2, "Classical", "Cello Suite No. 2", "Johann Sebastian Bach", &[], false);
            track(&lib, 3, "Classical", "Arabeske", "Robert Schumann", &["Ann (piano)"], false);
            track(&lib, 4, "Classical", "Ein Heldenleben", "Richard Strauss", &["Bob (violin)"], true);
            track(&lib, 5, "Rock", "Piano Concerto No. 1", "Some Rocker", &["Cy (piano)"], false);
            lib.rebuild_composers().unwrap();
            lib.set_artist_artwork("Robert Schumann", Some("/pictures/schumann.jpg")).unwrap();
        }
        let api = chilpa_api::Chilpa::new();
        let reader = api.reader().expect("the library is open");
        let periods = reader.repertoire_page("periods", "");
        assert_eq!(names(&periods, "composers"), ["Romantic: Richard Strauss | Robert Schumann", "Baroque: Johann Sebastian Bach"]);
        assert_eq!(periods["sections"][0]["composers"][1]["portrait"], "/pictures/schumann.jpg");
        assert_eq!(names(&reader.repertoire_page("periods", "baroque"), "composers"), ["Baroque: Johann Sebastian Bach"]);
        let instruments = reader.repertoire_page("instruments", "");
        assert_eq!(names(&instruments, "works"), ["Cello: Cello Suite No. 2 | Cello Suite No. 10", "Piano: Arabeske"], "neither an orchestra's violin nor a rock record");
        let row = &instruments["sections"][1]["works"][0];
        let key = serde_json::json!({"kind": "work", "name": row["name"], "work": row["work"], "composers": row["composers"]}).to_string();
        assert_eq!(reader.discovery_snapshot(&key).ids, [3], "the row's key plays its work");
    });
}

#[test]
fn a_soloist_has_a_page_like_a_conductors_and_the_lists_agree_with_the_page() {
    isolated("a_soloist_has_a_page_like_a_conductors_and_the_lists_agree_with_the_page", || {
        let path = chilpa_dirs::data().join("library.db");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        {
            let lib = Library::open(&path).unwrap();
            track(&lib, 1, "Classical", "Arabeske", "Robert Schumann", &["Ann (piano)"], false);
            track(&lib, 2, "Classical", "Kinderszenen", "Robert Schumann", &["Ann (piano)"], false);
            track(&lib, 3, "Classical", "Ein Heldenleben", "Richard Strauss", &["Bob (violin)"], true);
            track(&lib, 4, "Rock", "Rock Opera", "Some Rocker", &[], true);
            lib.rebuild_composers().unwrap();
        }
        let api = chilpa_api::Chilpa::new();
        let reader = api.reader().expect("the library is open");
        assert_eq!(names(&reader.repertoire_page("performers", ""), "people"), ["Piano: Ann", "Orchestras: Town Orchestra"]);
        let list = |kind: &str, key: &str, options: &str| reader.discovery_page_options(kind, key, "", options, 0);
        assert_eq!((list("soloists", "", "{}")["total"].as_u64(), list("soloists", r#"{"role":"piano"}"#, "{}")["title"].as_str()), (Some(1), Some("Piano")));
        assert_eq!(list("ensembles", r#"{"role":"orchestra"}"#, r#"{"classical":true}"#)["items"][0]["albums"], 1, "the rock record does not count");
        assert_eq!(list("ensembles", "", "{}")["items"][0]["albums"], 2);
        let pianist = r#"{"kind":"soloist","name":"Ann"}"#;
        let works = list("compositions", pianist, "{}");
        assert_eq!(works["items"].as_array().unwrap().iter().map(|row| row["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Arabeske", "Kinderszenen"]);
        assert_eq!(list("recordings", pianist, "{}")["total"], 2);
        assert_eq!(reader.discovery_snapshot(pianist).ids, [1, 2]);
        let nobody = r#"{"kind":"soloist","name":"Bob"}"#;
        assert_eq!((list("compositions", nobody, "{}")["total"].as_u64(), reader.discovery_snapshot(nobody).ids.len()), (Some(0), 0));
        assert_eq!(list("compositions", r#"{"kind":"ensemble","name":"town orchestra"}"#, "{}")["total"], 2);
    });
}

#[test]
fn a_tab_is_named_after_what_it_opened() {
    isolated("a_tab_is_named_after_what_it_opened", || {
        use chilpa_api::navigation::{Route, Screen};
        let mut api = chilpa_api::Chilpa::new();
        let mut label = |screen, key: &str| api.tab_label(&Route { screen, id: 0, key: key.into() }).0;
        assert_eq!(label(Screen::Periods, ""), "Periods");
        assert_eq!(label(Screen::Periods, "baroque"), "Baroque");
        assert_eq!(label(Screen::Instruments, "cello"), "Cello");
        assert_eq!(label(Screen::Ensembles, r#"{"role":"choir"}"#), "Choirs");
        assert_eq!(label(Screen::Soloists, ""), "Soloists");
        assert_eq!(label(Screen::Soloists, r#"{"role":"cello"}"#), "Cello");
        assert_eq!(label(Screen::Soloists, r#"{"kind":"soloist","name":"Ann"}"#), "Ann");
        assert_eq!(label(Screen::Instruments, "nothing"), "Instruments");
    });
}

fn isolated(name: &str, run: impl FnOnce()) {
    if std::env::var("CHILPA_REPERTOIRE_TEST").as_deref() == Ok(name) {
        run();
        return;
    }
    let profile = tempfile::tempdir().unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .envs([("CHILPA_REPERTOIRE_TEST", name), ("LC_ALL", "C")])
        .envs(chilpa_dirs::profile_environment(profile.path()))
        .output()
        .unwrap();
    assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}
