//! A collection written to a file.

use super::support::{isolated, streamed, World};
use chilpa_mixtapes::{store, words, Found, Kind, Step, StoreError};
use serde_json::{json, Value};

/// Resolves one for a file, as the window does. The tracks come through the
/// slot, and holding the other keeps them wanted.
type Given = std::sync::Arc<std::sync::Mutex<Option<chilpa_api::MixtapeTracks>>>;
fn steps_of(world: &World, id: i64) -> Result<Vec<Step>, String> { world.api.reader().unwrap().mixtape_steps(id, &[]) }
fn exporting(world: &mut World, id: i64) -> (Given, Option<std::sync::Arc<()>>) {
    let (steps, post, given) = (world.api.reader().unwrap().mixtape_steps(id, &[]).unwrap(), world.post(), Given::default());
    let slot = given.clone();
    let wanted = world.api.export_mixtape(steps, post, Box::new(move |found| *slot.lock().unwrap() = Some(found)));
    assert!(given.lock().unwrap().is_none(), "never before it returns");
    (given, wanted)
}

/// Writes one to a file of that name, and tells its text.
fn exported(world: &mut World, id: i64, name: &str, plain: bool) -> (chilpa_api::PlaylistExport, String, String) {
    let (given, wanted) = exporting(world, id);
    let slot = given.clone();
    world.until(move |_| slot.lock().unwrap().is_some());
    let (found, path) = (given.lock().unwrap().take().unwrap(), folder().join(name));
    let written = world.api.reader().unwrap().write_mixtape_file(id, &found.paths, &path, plain, &std::sync::Arc::downgrade(&wanted.unwrap()));
    (written, found.missed, std::fs::read_to_string(&path).unwrap_or_default())
}

fn folder() -> std::path::PathBuf { std::env::temp_dir().join("lists") }
fn files_in(folder: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}
fn written(tracks: usize, left_out: usize) -> chilpa_api::PlaylistExport { chilpa_api::PlaylistExport { written: tracks, left_out, error: String::new() } }

#[test]
fn an_export_says_what_it_left_out() {
    isolated("export::an_export_says_what_it_left_out", true, |mut world| {
        std::fs::create_dir(folder()).unwrap();
        let (one, two) = (world.track("one", "Ana", 0.1), world.track("two", "Ana", 0.1));
        // A track nobody but the collection knows, and a record that fails.
        let mut alone = streamed(Kind::Track, "track:7");
        (alone.title, alone.artist) = ("Seven \"7\"\nnights".into(), "Eva".into());
        let id = world.collection(&[one, streamed(Kind::Album, "album:slow"), streamed(Kind::Album, "album:down"), alone, two]);
        world.tell("go");
        let before = world.asked();
        let (left, missed, text) = exported(&mut world, id, "a.m3u8", false);
        assert_eq!((left, missed.as_str()), (written(2, 3), "1 of 5 items could not be opened: album:down"));
        assert_eq!(text, format!("#EXTM3U\n#PLAYLIST:Road trip\n#EXTINF:0,Ana - one\n{}\n#EXTINF:0,Ana - two\n{}\n", world.path("one"), world.path("two")));
        let asked = world.asked() - before;
        let (left, missed, text) = exported(&mut world, id, "a.json", false);
        assert_eq!((left, missed.as_str()), (written(5, 0), "1 of 5 items could not be opened: album:down"));
        let told: Value = serde_json::from_str(&text).unwrap();
        let named = |track: &Value| (track["title"].as_str().unwrap_or_default().to_string(), track["artist"].as_str().unwrap_or_default().to_string());
        assert_eq!(told["tracks"].as_array().unwrap().iter().map(named).collect::<Vec<_>>(),
            [("one", "Ana"), ("slow 1", ""), ("slow 2", ""), ("Seven \"7\"\nnights", "Eva"), ("two", "Ana")].map(|(title, artist)| (title.to_string(), artist.to_string())));
        let (left, _, text) = exported(&mut world, id, "a.xspf", true);
        assert_eq!(left, written(5, 0));
        assert!(text.contains("<title>Seven &quot;7&quot;\nnights</title>") && !text.contains("<location>"), "{text}");
        // The two records, whether they answered or not, and no track.
        assert!(asked <= 2, "{asked} questions");
        assert_eq!(files_in(&folder()), ["a.json", "a.m3u8", "a.xspf"], "nothing else is left there");
        assert_eq!((world.names().len(), world.plays(id), world.api.now_playing().error.as_str()), (0, 0, ""), "and nothing plays or counts");
    });
}

#[test]
fn an_export_beside_the_music_names_it_from_there() {
    isolated("export::an_export_beside_the_music_names_it_from_there", true, |mut world| {
        std::fs::create_dir(folder()).unwrap();
        let id = world.collection(&[world.track("lists/in", "Ana", 0.1), world.track("out", "Ana", 0.1)]);
        world.library().connection().execute("UPDATE tracks SET title = 'Name\nbroken', artist = '' WHERE external_id = ?1", [world.path("lists/in")]).unwrap();
        let (left, _, text) = exported(&mut world, id, "a.m3u8", false);
        assert_eq!(left, written(2, 0));
        assert!(text.contains("#EXTINF:0,Name broken\nin.wav\n") && text.contains(&format!("\n{}\n", world.path("out"))), "{text}");
    });
}

#[test]
fn an_export_given_up_asks_and_writes_no_more() {
    isolated("export::an_export_given_up_asks_and_writes_no_more", true, |mut world| {
        std::fs::create_dir(folder()).unwrap();
        // More records than are asked for at a time.
        let mut items = vec![streamed(Kind::Album, "album:slow")];
        items.extend((0..60).map(|at| streamed(Kind::Album, &format!("album:late{at}"))));
        let id = world.collection(&items);
        let (given, wanted) = exporting(&mut world, id);
        world.wait(0.5);
        drop(wanted);
        world.tell("go");
        world.tell("late");
        world.wait(2.0);
        assert!(given.lock().unwrap().is_none());
        assert!(world.asked() < 40, "{} of 61 were asked for", world.asked());
        // Given up as it was about to be written.
        let one = world.collection(&[world.track("one", "Ana", 0.1)]);
        let gone = std::sync::Weak::new();
        let left = world.api.reader().unwrap().write_mixtape_file(one, &[world.path("one")], &folder().join("a.m3u8"), false, &gone);
        assert_eq!((left, files_in(&folder())), (written(0, 0), Vec::<String>::new()));
    });
}

#[test]
fn an_export_that_fails_leaves_the_file_there_was() {
    isolated("export::an_export_that_fails_leaves_the_file_there_was", true, |mut world| {
        std::fs::create_dir(folder()).unwrap();
        let there = folder().join("a.m3u8");
        std::fs::write(&there, "mine").unwrap();
        let down = world.collection(&[streamed(Kind::Album, "album:down")]);
        let (left, missed, text) = exported(&mut world, down, "a.m3u8", false);
        assert_eq!((left.error.as_str(), left.written), ("Nothing in this collection can be played now.", 0));
        assert_eq!((missed.as_str(), text.as_str()), ("1 of 1 items could not be opened: album:down", "mine"));
        let one = world.collection(&[world.track("one", "Ana", 0.1)]);
        // The dialog asked about "a", which is not the file there is.
        let (left, ..) = exported(&mut world, one, "a", false);
        assert_eq!((left.error.as_str(), std::fs::read_to_string(&there).unwrap().as_str()), ("There is a file called “a.m3u8” there already.", "mine"));
        // One that was deleted while it was read.
        let (given, wanted) = exporting(&mut world, one);
        world.wait(0.2);
        world.tell_it(json!({ "do": "delete", "id": one }));
        let found = given.lock().unwrap().take().unwrap();
        let left = world.api.reader().unwrap().write_mixtape_file(one, &found.paths, &there, false, &std::sync::Arc::downgrade(&wanted.unwrap()));
        assert_eq!((left.error, std::fs::read_to_string(&there).unwrap().as_str()), (words::store_error(&StoreError::Gone), "mine"));
        // A folder that takes nothing.
        let two = world.collection(&[world.track("two", "Ana", 0.1)]);
        std::fs::set_permissions(folder(), std::os::unix::fs::PermissionsExt::from_mode(0o555)).unwrap();
        let (left, ..) = exported(&mut world, two, "a.m3u8", false);
        std::fs::set_permissions(folder(), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        assert!(left.error.starts_with("the list could not be saved: "), "{left:?}");
        assert_eq!((std::fs::read_to_string(&there).unwrap().as_str(), files_in(&folder())), ("mine", vec!["a.m3u8".to_string()]));
        // And one chosen in the dialog is replaced.
        let (left, _, text) = exported(&mut world, two, "a.m3u8", false);
        assert!(left == written(1, 0) && text.starts_with("#EXTM3U\n"));
    });
}

// Its items are read once the file was chosen, and it can be gone by then.
#[test]
fn an_export_of_one_that_is_gone_or_cannot_be_read_says_so() {
    isolated("export::an_export_of_one_that_is_gone_or_cannot_be_read_says_so", true, |mut world| {
        std::fs::create_dir(folder()).unwrap();
        let (gone, locked) = (world.collection(&[world.track("one", "Ana", 0.1)]), world.collection(&[world.track("two", "Ana", 0.1)]));
        world.tell_it(json!({ "do": "delete", "id": gone }));
        assert_eq!(exported(&mut world, gone, "a.m3u8", false).0.error, words::store_error(&StoreError::Gone));
        world.library().connection().execute_batch("ALTER TABLE mixtape_items RENAME TO away").unwrap();
        let error = steps_of(&world, locked).unwrap_err();
        world.library().connection().execute_batch("ALTER TABLE away RENAME TO mixtape_items").unwrap();
        assert!(error.starts_with("The collection could not be read: "), "{error}");
        // One that is there and holds nothing is still that.
        let empty = world.collection(&[]);
        assert_eq!(exported(&mut world, empty, "a.m3u8", false).0.error, "Nothing in this collection can be played now.");
        assert_eq!(files_in(&folder()), Vec::<String>::new());
    });
}

/// They may be there again when the file is written, which is not the reason.
#[test]
fn an_export_whose_items_cannot_be_read_for_a_moment_says_so() {
    isolated("export::an_export_whose_items_cannot_be_read_for_a_moment_says_so", true, |mut world| {
        std::fs::create_dir(folder()).unwrap();
        let id = world.collection(&[world.track("one", "Ana", 0.1)]);
        world.library().connection().execute_batch("ALTER TABLE mixtape_items RENAME TO away").unwrap();
        let steps = steps_of(&world, id);
        world.library().connection().execute_batch("ALTER TABLE away RENAME TO mixtape_items").unwrap();
        let error = match steps {
            Ok(steps) => {
                let given = Given::default();
                let slot = given.clone();
                let wanted = world.api.export_mixtape(steps, world.post(), Box::new(move |found| *slot.lock().unwrap() = Some(found))).unwrap();
                world.wait(0.2);
                let found = given.lock().unwrap().take().unwrap();
                world.api.reader().unwrap().write_mixtape_file(id, &found.paths, &folder().join("a.m3u8"), false, &std::sync::Arc::downgrade(&wanted)).error
            }
            Err(error) => error,
        };
        assert!(error.starts_with("The collection could not be read: "), "{error}");
        assert_eq!(files_in(&folder()), Vec::<String>::new());
    });
}

#[test]
fn a_list_of_files_with_no_file_is_not_written() {
    isolated("export::a_list_of_files_with_no_file_is_not_written", true, |mut world| {
        const NONE: &str = "None of these tracks is a file on this computer, so there is nothing to write. An XSPF or JSON file keeps them by name.";
        std::fs::create_dir(folder()).unwrap();
        let id = world.collection(&[streamed(Kind::Track, "track:7"), streamed(Kind::Track, "track:8")]);
        let (left, _, text) = exported(&mut world, id, "a.m3u8", false);
        assert_eq!((left.error.as_str(), left.written, text.as_str()), (NONE, 0, ""));
        assert_eq!(files_in(&folder()), Vec::<String>::new());
        // The file the listener chose to replace is still theirs.
        std::fs::write(folder().join("b.m3u"), "mine").unwrap();
        let (left, _, text) = exported(&mut world, id, "b.m3u", false);
        assert_eq!((left.error.as_str(), text.as_str()), (NONE, "mine"));
        let (left, _, text) = exported(&mut world, id, "a.json", false);
        assert!(left == written(2, 0) && text.contains("track"), "{left:?}");
    });
}

#[test]
fn a_file_is_named_as_its_collection() {
    isolated("export::a_file_is_named_as_its_collection", true, |mut world| {
        let id = store::create(&world.library(), "Road\ntrip", &[], 0).unwrap();
        assert_eq!((world.api.mixtape_export_name(id, false), world.api.mixtape_export_name(id, true)), ("Road trip.m3u8".into(), "Road trip.json".into()));
        assert_eq!(world.api.mixtape_export_name(id + 1, true), "Collection.json");
    });
}

#[test]
fn off_nothing_is_written() {
    isolated("export::off_nothing_is_written", false, |mut world| {
        std::fs::create_dir(folder()).unwrap();
        let one = world.track("one", "Ana", 0.1);
        let id = world.collection(&[one, streamed(Kind::Album, "album:slow")]);
        let steps = vec![Step { title: "One".into(), found: Found::Tracks(vec![world.path("one")]) }];
        let post = world.post();
        assert!(world.api.export_mixtape(steps, post, Box::new(|_| unreachable!())).is_none());
        world.wait(0.2);
        let held = std::sync::Arc::new(());
        let left = world.api.reader().unwrap().write_mixtape_file(id, &[world.path("one")], &folder().join("a.m3u8"), false, &std::sync::Arc::downgrade(&held));
        assert_eq!((left.written, files_in(&folder())), (0, Vec::<String>::new()));
    });
}
