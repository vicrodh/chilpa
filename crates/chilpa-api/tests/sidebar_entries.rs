//! The sidebar layout through the facade, in a disposable profile.
use std::process::Command;

fn row(api: &mut chilpa_api::Chilpa) -> chilpa_api::SettingsRow {
    api.settings_rows("navigation", &chilpa_api::RowNotes::default())
        .0.into_iter().find(|row| row.key == "navigation.sidebar").expect("the sidebar row")
}

const DEFAULT: &str = "home,library,artists,albums,tracks,-playlistManager,labels,genres,tags,slopLists,composers,compositions,folders,openMedia,deviceSync";

#[test]
fn the_layout_starts_whole_and_keeps_a_new_order_across_runs() {
    isolated("the_layout_starts_whole_and_keeps_a_new_order_across_runs", || {
        let mut api = chilpa_api::Chilpa::new();
        let first = row(&mut api);
        assert_eq!(first.control, "entries");
        assert_eq!(first.value, DEFAULT);
        let moved = "albums,home,-library,artists,tracks,-playlistManager,labels,genres,tags,slopLists,composers,compositions,folders,openMedia,deviceSync";
        assert!(api.adjust("navigation.sidebar", moved));
        drop(api);
        let mut reopened = chilpa_api::Chilpa::new();
        assert_eq!(row(&mut reopened).value, moved);
        assert_eq!(reopened.sidebar_layout(), moved);
    });
}

#[test]
fn a_layout_with_nothing_shown_or_not_whole_is_refused() {
    isolated("a_layout_with_nothing_shown_or_not_whole_is_refused", || {
        let mut api = chilpa_api::Chilpa::new();
        let none = DEFAULT.split(',').map(|id| format!("-{}", id.trim_start_matches('-'))).collect::<Vec<_>>().join(",");
        assert!(!api.adjust("navigation.sidebar", &none), "at least one stays on");
        assert!(!api.adjust("navigation.sidebar", "home,library"), "every entry is sent");
        assert!(!api.adjust("navigation.sidebar", &format!("{DEFAULT},nowhere")), "no unknown entry");
        assert_eq!(row(&mut api).value, DEFAULT);
    });
}

#[test]
fn devices_turned_off_before_the_list_stays_off() {
    isolated("devices_turned_off_before_the_list_stays_off", || {
        let mut api = chilpa_api::Chilpa::new();
        // The old switch, as an earlier version kept it.
        api.remember_preference("navigation.devices", "false");
        assert_eq!(row(&mut api).value, DEFAULT.replace("deviceSync", "-deviceSync"));
        assert!(api.settings_rows("navigation", &chilpa_api::RowNotes::default()).0.iter().all(|row| row.key != "navigation.devices"),
            "the old switch has no row of its own");
    });
}

#[test]
fn with_home_hidden_and_no_tabs_kept_chilpa_opens_on_the_first_entry_shown() {
    isolated("with_home_hidden_and_no_tabs_kept_chilpa_opens_on_the_first_entry_shown", || {
        use chilpa_api::navigation::Screen;
        let mut api = chilpa_api::Chilpa::new();
        assert!(api.restored_tabs().is_none(), "Home shown: nothing changes");
        api.remember_preference("navigation.restoreTabs", "false");
        assert!(api.adjust("navigation.sidebar", &DEFAULT.replace("home,library", "-home,library")));
        let tabs = api.restored_tabs().expect("a tab on the first entry shown");
        assert_eq!(tabs.routes().len(), 1);
        assert_eq!(tabs.current().screen, Screen::Library);
    });
}

#[test]
fn a_saved_layout_whose_first_entry_is_absent_opens_home() {
    isolated("a_saved_layout_whose_first_entry_is_absent_opens_home", || {
        use chilpa_api::navigation::{Route, Screen};
        let mut api = chilpa_api::Chilpa::new();
        api.remember_preference("navigation.restoreTabs", "false");
        api.remember_preference("navigation.sidebar", "-home,collections,library");
        assert!(api.restored_tabs().is_none(), "Home, not the entry after it");
        api.remember_preference("navigation.sidebar", "-home,library,collections");
        assert_eq!(api.restored_tabs().unwrap().current(), Route::of(Screen::Library));
    });
}

#[test]
fn playlists_leave_the_sidebar_and_their_page_takes_the_name() {
    isolated("playlists_leave_the_sidebar_and_their_page_takes_the_name", || {
        const KEY: &str = "navigation.playlistsInSidebar";
        let value = |api: &mut chilpa_api::Chilpa| api.settings_rows("navigation", &chilpa_api::RowNotes::default()).0.into_iter().find(|row| row.key == KEY).unwrap().value;
        let mut api = chilpa_api::Chilpa::new();
        assert!(api.playlists_in_sidebar());
        assert_eq!(value(&mut api), "true");
        assert!(!api.adjust(KEY, "perhaps"));
        assert_eq!(api.sidebar_layout(), DEFAULT, "listed already, their page is no entry");
        assert!(api.adjust(KEY, "false"));
        drop(api);
        let mut reopened = chilpa_api::Chilpa::new();
        assert!(!reopened.playlists_in_sidebar());
        assert_eq!(value(&mut reopened), "false");
        let entry = DEFAULT.replace("-playlistManager", "playlistManager");
        assert_eq!(reopened.sidebar_layout(), entry, "their entry takes the place of the list");
        assert!(reopened.adjust(KEY, "true"));
        assert_eq!(reopened.sidebar_layout(), DEFAULT);
        assert!(reopened.adjust("navigation.sidebar", &entry), "both, for whoever wants them");
        assert!(reopened.playlists_in_sidebar());
        // A layout an earlier version kept gains it off, after Tracks.
        reopened.remember_preference("navigation.sidebar", "genres,tracks,home,library,artists,albums,labels,tags,slopLists,composers,compositions,folders,openMedia,deviceSync");
        assert!(reopened.sidebar_layout().starts_with("genres,tracks,-playlistManager,home,"));
    });
}

fn isolated(name: &str, run: impl FnOnce()) {
    if std::env::var("CHILPA_SIDEBAR_TEST").as_deref() == Ok(name) {
        run();
        return;
    }
    let profile = tempfile::tempdir().unwrap();
    child(name, profile.path(), &[("CHILPA_SIDEBAR_TEST", name), ("CHILPA_COLLECTIONS", "0")]);
}

/// Collections turned on, off for an edit, and on again: one run each over
/// the same profile.
#[test]
fn collections_goes_and_comes_back_where_it_was() {
    use chilpa_api::navigation::{Route, Screen};
    const MOVED: &str = "-home,albums,-collections,library,artists,tracks,-playlistManager,labels,genres,tags,slopLists,composers,compositions,folders,openMedia,deviceSync";
    let Ok(step) = std::env::var("CHILPA_SIDEBAR_STEP") else {
        let profile = tempfile::tempdir().unwrap();
        for (step, on) in [("on", "1"), ("off", "0"), ("on again", "1")] {
            child("collections_goes_and_comes_back_where_it_was", profile.path(), &[("CHILPA_SIDEBAR_STEP", step), ("CHILPA_COLLECTIONS", on)]);
        }
        return;
    };
    let mut api = chilpa_api::Chilpa::new();
    assert_eq!(api.collections_on(), step != "off");
    let edited = MOVED.replace("tags,slopLists", "slopLists,-tags").replace("-playlistManager", "playlistManager");
    let route = api.plan_route("collection", 7).unwrap().route;
    match step.as_str() {
        "on" => {
            assert_eq!(row(&mut api).value, DEFAULT.replace("labels", "collections,labels"));
            assert!(api.adjust("navigation.sidebar", MOVED));
            assert_eq!(route, Route { screen: Screen::Mixtape, id: 7, key: String::new() });
            api.remember_preference_checked("ui.tabs", "0\\ncollections\t0\t").unwrap();
            assert_eq!(api.restored_tabs().unwrap().current(), Route::of(Screen::Mixtapes));
        }
        "off" => {
            assert_eq!(row(&mut api).value, MOVED.replace("-collections,", ""));
            assert_eq!((route, api.restored_tabs().unwrap().current()), (Route::of(Screen::Home), Route::of(Screen::Home)));
            assert_eq!(api.route_key(Screen::Home, "of a collection"), "");
            assert!(!api.adjust("navigation.sidebar", MOVED), "no entry of that name");
            assert!(api.adjust("navigation.sidebar", &edited.replace("-collections,", "").replace("playlistManager", "-playlistManager")));
            assert!(api.adjust("navigation.playlistsInSidebar", "false"));
        }
        _ => assert_eq!(row(&mut api).value, edited, "in the place and the state it had"),
    }
}

fn child(name: &str, profile: &std::path::Path, said: &[(&str, &str)]) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .envs(said.iter().copied())
        .envs(chilpa_dirs::profile_environment(profile))
        .output()
        .unwrap();
    assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}

/// The collections beside the playlists: absent without Collections, and
/// with it off until the listener asks.
#[test]
fn the_section_is_off_until_asked_for() {
    const KEY: &str = "navigation.collectionsInSidebar";
    const NAME: &str = "the_section_is_off_until_asked_for";
    let Ok(step) = std::env::var("CHILPA_SIDEBAR_STEP") else {
        let profile = tempfile::tempdir().unwrap();
        for (step, on) in [("off", "0"), ("on", "1"), ("off again", "0"), ("on again", "1")] {
            child(NAME, profile.path(), &[("CHILPA_SIDEBAR_STEP", step), ("CHILPA_COLLECTIONS", on)]);
        }
        return;
    };
    let mut api = chilpa_api::Chilpa::new();
    let value = |api: &mut chilpa_api::Chilpa| {
        let rows = api.settings_rows("navigation", &chilpa_api::RowNotes::default()).0;
        rows.into_iter().find(|row| row.key == KEY).map(|row| row.value)
    };
    let found = |api: &mut chilpa_api::Chilpa| (
        api.settings_find("Collections in the sidebar", 40).iter().any(|found| found.key == KEY),
        api.command_complete_json("set navigation.coll").contains(KEY),
        !api.command_line_json(&format!(":set {KEY} true")).contains("error"));
    match step.as_str() {
        "off" | "off again" => {
            assert_eq!((value(&mut api), found(&mut api)), (None, (false, false, false)));
            assert!(!api.adjust(KEY, "true") && !api.collections_in_sidebar());
        }
        "on" => {
            assert_eq!((value(&mut api), found(&mut api)), (Some("false".into()), (true, true, true)));
            assert!(!api.collections_in_sidebar(), "naming it changes nothing");
            assert!(!api.adjust(KEY, "perhaps"));
            assert!(api.adjust(KEY, "true"));
            assert_eq!((value(&mut api), api.collections_in_sidebar()), (Some("true".into()), true));
            assert_eq!(api.sidebar_layout(), DEFAULT.replace("labels", "collections,labels"), "the entry of their page is another thing");
        }
        _ => {
            assert!(api.collections_in_sidebar(), "kept through a run without it");
            // They are listed in the section of the playlists.
            assert!(api.adjust("navigation.playlistsInSidebar", "false"));
            assert_eq!((value(&mut api), api.collections_in_sidebar()), (Some("true".into()), false));
            assert!(api.adjust("navigation.playlistsInSidebar", "true") && api.collections_in_sidebar());
            assert!(api.adjust(KEY, "false") && !api.collections_in_sidebar());
        }
    }
}
