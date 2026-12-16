use super::*;

fn api() -> Chilpa {
    let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
    api.library = Some(chilpa_library::Library::in_memory().unwrap());
    api
}

fn saved_paths(api: &Chilpa, id: i64) -> Vec<String> {
    api.library.as_ref().unwrap().playlist_entries(id).unwrap().into_iter().map(|entry| entry.external_id).collect()
}

#[test]
fn the_form_saves_the_queue_tab_it_names_and_not_the_live_queue() {
    let mut api = api();
    let live = api.listen_create("Live", &["/live.wav".into()]);
    api.install_buffer(&api.buffer_snapshot(live).unwrap());
    let other = api.listen_create("Other", &["/a.wav".into(), "/b.wav".into(), "/c.wav".into()]);
    assert_ne!(api.listen.active, other, "the tab saved is not the one in play");
    let mut b = api.buffer_snapshot(other).unwrap();
    b.removed[1] = true;
    b.order = vec![2, 1, 0];
    api.store_buffer(b);
    let folder = api.create_playlist_folder("Evenings", "accent").expect("a folder");
    let tags = vec!["night".to_string()];
    let id = api.save_queue_with(other, " Road trip ", " Slow ", None, &tags, Some(folder)).expect("it was saved");
    assert_eq!(saved_paths(&api, id), vec!["/c.wav".to_string(), "/a.wav".to_string()], "that tab's live tracks, in its order");
    let saved = api.playlist(id).expect("it is there");
    assert_eq!((saved.name.as_str(), saved.description.as_str(), saved.folder_id), ("Road trip", "Slow", Some(folder)));
    assert_eq!(saved.tags, tags);
    assert_eq!(api.queue_paths().to_vec(), vec!["/live.wav".to_string()], "the live queue is left as it was");
    let from_live = api.save_queue_with(0, "Live form", "", None, &[], Some(folder)).expect("it was saved");
    assert_eq!(saved_paths(&api, from_live), vec!["/live.wav".to_string()], "0 is still the live queue");
}

#[test]
fn a_queue_tab_saved_under_the_form_still_needs_a_name() {
    let mut api = api();
    let tab = api.listen_create("Tab", &["/a.wav".into()]);
    assert_eq!(api.save_queue_with(tab, "  ", "", None, &[], None), None);
    assert_eq!(api.now.error, chilpa_i18n::t("a list needs a name"));
    assert_eq!(api.save_queue_with(tab + 1, "Gone", "", None, &[], None), None, "a tab that is not there saves nothing");
}

#[test]
fn the_tab_name_still_names_a_plain_save() {
    let mut api = api();
    let tab = api.listen_create("Road trip", &["/a.wav".into(), "/b.wav".into()]);
    let id = api.listen_save(tab).expect("it was saved");
    assert_eq!(api.playlist(id).expect("it is there").name, "Road trip");
    let named = api.listen_save_named(tab, " Evenings ").expect("it was saved");
    assert_eq!(api.playlist(named).expect("it is there").name, "Evenings");
    assert_eq!(saved_paths(&api, named), vec!["/a.wav".to_string(), "/b.wav".to_string()]);
}

#[test]
fn a_lone_queue_offers_the_form_its_name_and_not_its_label() {
    let mut api = api();
    api.listen = Workspace::default();
    let state: serde_json::Value = serde_json::from_str(&api.listen_json()).unwrap();
    assert_eq!(state["name"], chilpa_i18n::t("Now playing"));
    assert_eq!(state["save_name"], chilpa_i18n::t("Queue"), "what a plain save of it is called");
    let tab = api.listen_create("Road trip", &[]);
    let state: serde_json::Value = serde_json::from_str(&api.listen_json()).unwrap();
    assert_eq!((state["selected"].as_str(), state["save_name"].as_str()), (Some(tab.to_string().as_str()), Some("Road trip")));
}
