//! The saved lists, end to end.
//!
//! It is a single test on purpose: it points `XDG_DATA_HOME` at a temporary
//! directory so as not to write into the library of whoever runs it, and
//! that variable belongs to the whole process. With one test there is nobody
//! to fight with.

use std::io::Write;
use std::path::PathBuf;

const OUTPUT: &str = "file:capture";

fn wave(dir: &PathBuf, name: &str, frames: u32) -> PathBuf {
    let p = dir.join(name);
    let data = frames * 4;
    let mut f = std::fs::File::create(&p).unwrap();
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&2u16.to_le_bytes()).unwrap();
    f.write_all(&44_100u32.to_le_bytes()).unwrap();
    f.write_all(&176_400u32.to_le_bytes()).unwrap();
    f.write_all(&4u16.to_le_bytes()).unwrap();
    f.write_all(&16u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&data.to_le_bytes()).unwrap();
    for i in 0..frames {
        let v = (i % 3_000) as i16;
        f.write_all(&v.to_le_bytes()).unwrap();
        f.write_all(&v.to_le_bytes()).unwrap();
    }
    p
}

#[test]
fn save_the_queue_play_it_and_delete_it() {
    let dir = std::env::temp_dir().join("chilpa-api-playlists");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("XDG_DATA_HOME", dir.join("data"));

    let paths: Vec<String> = ["01.wav", "02.wav", "03.wav"]
        .iter()
        .map(|n| wave(&dir, n, 4_410).display().to_string())
        .collect();

    let mut chilpa = chilpa_api::Chilpa::new();
    assert!(chilpa.playlists().is_empty(), "a fresh library carries no playlists");

    // With no queue there is nothing to save, and it is said.
    assert!(chilpa.save_queue_as("Empty").is_none());
    assert!(chilpa.now_playing().error.contains("queue"));

    chilpa.play_tracks(&paths, OUTPUT, true);
    // And a list with no name does not go either.
    assert!(chilpa.save_queue_as("   ").is_none());

    let id = chilpa.save_queue_as("De la mañana").expect("it was saved");
    let lists = chilpa.playlists();
    assert_eq!(lists.len(), 1);
    assert_eq!(lists[0].name, "De la mañana");
    assert_eq!(lists[0].track_count, 3);
    assert_eq!(lists[0].provider, "local", "it is from here");

    // The whole form goes with the queue: description, tags and folder.
    let folder = chilpa.create_playlist_folder("Evenings", "accent").expect("a folder");
    let tags = vec!["night".to_string()];
    let full = chilpa.save_queue_with(0, "Full form", "  For the drive ", None, &tags, Some(folder)).expect("it was saved");
    let saved = chilpa.playlist(full).expect("it is there");
    assert_eq!((saved.description.as_str(), saved.folder_id, saved.track_count), ("For the drive", Some(folder), 3));
    assert_eq!(saved.tags, tags);
    assert!(chilpa.save_queue_with(0, " ", "", None, &[], Some(folder)).is_none(), "the form still needs a name");
    chilpa.delete_playlist(full);

    // A Queues tab that is not the one playing goes whole, in its order,
    // under the same form.
    let tab = chilpa.listen_create("Tab", &[paths[2].clone(), paths[0].clone()]);
    let from_tab = chilpa.save_queue_with(tab, "From a tab", "", None, &[], Some(folder)).expect("it was saved");
    let rows: Vec<String> = chilpa.playlist_rows(from_tab).into_iter().map(|row| row.path).collect();
    assert_eq!(rows, vec![paths[2].clone(), paths[0].clone()]);
    assert_eq!(chilpa.playlist(from_tab).expect("it is there").folder_id, Some(folder));
    assert_eq!(chilpa.queue_paths().len(), 3, "the live queue is left as it was");
    chilpa.delete_playlist(from_tab);

    let titles = chilpa.play_saved_playlist(id, OUTPUT, true);
    assert_eq!(titles.len(), 3, "it plays whole again");
    assert_eq!(chilpa.queue_titles().len(), 3);

    chilpa.rename_playlist(id, "Late night");
    assert_eq!(chilpa.playlists()[0].name, "Late night");

    chilpa.delete_playlist(id);
    assert!(chilpa.playlists().is_empty());

    chilpa.stop();
    let _ = std::fs::remove_dir_all(dir);
}
