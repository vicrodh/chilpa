use super::*;
use crate::store::Library;
use std::collections::HashSet;

fn library() -> Library {
    Library::in_memory().unwrap()
}

fn album(lib: &Library, id: i64, title: &str) {
    lib.db.execute("INSERT INTO albums (id, title, album_artist) VALUES (?1, ?2, 'Artist')", params![id, title]).unwrap();
}

fn track(lib: &Library, id: i64, album: Option<i64>, artist: &str, ms: i64) {
    let source = lib.source_id("local", "default").unwrap();
    lib.db
        .execute(
            "INSERT INTO tracks (id, source_id, external_id, title, artist, album_id, duration_ms, added_at)
             VALUES (?1, ?2, '/m/' || ?1 || '.flac', 'T' || ?1, ?3, ?4, ?5, 1)",
            params![id, source, artist, album, ms],
        )
        .unwrap();
}

fn uses(lib: &Library, id: i64) -> i64 {
    lib.tags().unwrap().into_iter().find(|tag| tag.id == id).unwrap().uses
}

#[test]
fn a_name_is_one_tag_whatever_its_case_and_spacing() {
    let lib = library();
    let night = lib.create_tag("  Night   drive ", "mine").unwrap();
    assert_eq!(lib.create_tag("night DRIVE", "occasion").unwrap(), night, "the same words are the same tag");
    assert_eq!(lib.tags().unwrap()[0].name, "Night drive", "kept trimmed, spaces made one");
    assert!(lib.create_tag("   ", "mine").is_err(), "an empty name is no tag");
    assert!(lib.create_tag("Rain", "colour").is_err(), "a group that does not exist is refused");
    let long = "x".repeat(200);
    let id = lib.create_tag(&long, "mine").unwrap();
    assert_eq!(lib.tags().unwrap().into_iter().find(|tag| tag.id == id).unwrap().name.chars().count(), 64);
}

#[test]
fn a_vocabulary_word_is_kept_by_its_key() {
    let lib = library();
    let relaxed = lib.word_tag("mood.relaxed", "Relaxed", "mood").unwrap();
    assert_eq!(lib.word_tag("mood.relaxed", "Ignored", "mood").unwrap(), relaxed);
    let tag = lib.tags().unwrap().into_iter().find(|tag| tag.id == relaxed).unwrap();
    assert_eq!((tag.name.as_str(), tag.group.as_str(), tag.word_key.as_deref()), ("Relaxed", "mood", Some("mood.relaxed")));
}

#[test]
fn renaming_onto_another_tag_is_refused() {
    let lib = library();
    let a = lib.create_tag("Rain", "mine").unwrap();
    lib.create_tag("Sun", "mine").unwrap();
    assert!(lib.rename_tag(a, "sun").is_err());
    lib.rename_tag(a, "Storm").unwrap();
    lib.regroup_tag(a, "occasion").unwrap();
    let tag = lib.tags().unwrap().into_iter().find(|tag| tag.id == a).unwrap();
    assert_eq!((tag.name.as_str(), tag.group.as_str()), ("Storm", "occasion"));
}

#[test]
fn a_record_tag_counts_for_each_of_its_tracks_once() {
    let lib = library();
    album(&lib, 1, "Mezzanine");
    track(&lib, 10, Some(1), "A", 1000);
    track(&lib, 11, Some(1), "A", 1000);
    track(&lib, 12, None, "B", 1000);
    let night = lib.create_tag("Night", "mine").unwrap();
    assert_eq!(lib.tag_albums(night, &[1], true, "hand").unwrap(), 1);
    assert_eq!(lib.tag_tracks(night, &[10, 12, 999], true, "hand").unwrap(), 2, "a track that is not there is passed over");
    assert_eq!(uses(&lib, night), 3, "track 10 has it twice but counts once");
    assert_eq!(lib.tagged_track_ids(&TagRule { all_of: vec![night], ..Default::default() }).unwrap(), vec![10, 11, 12]);
    assert_eq!(lib.tag_tracks(night, &[10], false, "hand").unwrap(), 1);
    assert_eq!(uses(&lib, night), 3, "track 10 still has it through its record");
}

#[test]
fn the_tag_column_counts_records_under_the_filter_and_marks_vocabulary_words() {
    let lib = library();
    album(&lib, 1, "Mezzanine");
    track(&lib, 10, Some(1), "A", 1000);
    track(&lib, 11, Some(1), "A", 1000);
    track(&lib, 12, None, "B", 1000);
    let night = lib.create_tag("Night", "mine").unwrap();
    let rain = lib.create_tag("Rain", "mine").unwrap();
    lib.create_tag("Unused", "mine").unwrap();
    let relaxed = lib.word_tag("mood.relaxed", "Relaxed", "mood").unwrap();
    lib.tag_albums(night, &[1], true, "hand").unwrap();
    lib.tag_tracks(night, &[10, 12], true, "hand").unwrap();
    lib.tag_tracks(rain, &[10], true, "hand").unwrap();
    lib.tag_tracks(relaxed, &[11], true, "accepted").unwrap();
    let column = |filter: &crate::store::Filter| -> Vec<(String, usize, Option<String>)> {
        lib.facet_tags(filter).unwrap().into_iter().map(|(entry, word)| (entry.key, entry.albums, word)).collect()
    };
    assert_eq!(column(&crate::store::Filter::default()), vec![
        ("Night".to_string(), 2, None),
        ("Rain".to_string(), 1, None),
        ("Relaxed".to_string(), 1, Some("mood.relaxed".to_string())),
    ], "a record and a loose track, each once; an unused tag is not listed");
    let loose = crate::store::Filter { albumless: true, ..Default::default() };
    assert_eq!(column(&loose), vec![("Night".to_string(), 1, None)], "only what the filter leaves");
    lib.db.execute("UPDATE tracks SET present = 0 WHERE id = 12", []).unwrap();
    assert!(column(&loose).is_empty(), "a track that is gone counts for nothing");
}

#[test]
fn counts_say_how_many_of_a_selection_carry_a_tag_and_how() {
    let lib = library();
    album(&lib, 1, "Mezzanine");
    track(&lib, 10, Some(1), "A", 1000);
    track(&lib, 11, None, "B", 1000);
    track(&lib, 12, None, "C", 1000);
    let night = lib.create_tag("Night", "mine").unwrap();
    let drive = lib.create_tag("Drive", "occasion").unwrap();
    lib.tag_albums(night, &[1], true, "hand").unwrap();
    lib.tag_tracks(night, &[11], true, "hand").unwrap();
    lib.tag_tracks(drive, &[10, 11, 12], true, "hand").unwrap();
    let counts = lib.tag_counts_for_tracks(&[10, 11, 12]).unwrap();
    assert_eq!(counts[&night], (2, 1), "two carry it, one only through its record");
    assert_eq!(counts[&drive], (3, 0));
    assert_eq!(lib.tag_counts_for_albums(&[1]).unwrap()[&night], (1, 0));
}

#[test]
fn a_rule_reads_all_any_and_none() {
    let lib = library();
    for id in 10..15 {
        track(&lib, id, None, "A", 60_000);
    }
    let night = lib.create_tag("Night", "mine").unwrap();
    let drive = lib.create_tag("Drive", "mine").unwrap();
    let sad = lib.create_tag("Sad", "mine").unwrap();
    lib.tag_tracks(night, &[10, 11, 12], true, "hand").unwrap();
    lib.tag_tracks(drive, &[11, 12, 13], true, "hand").unwrap();
    lib.tag_tracks(sad, &[12], true, "hand").unwrap();
    let rule = |all_of: Vec<i64>, any_of: Vec<i64>, none_of: Vec<i64>| TagRule { all_of, any_of, none_of };
    assert_eq!(lib.tagged_track_ids(&rule(vec![night, drive], vec![], vec![])).unwrap(), vec![11, 12]);
    assert_eq!(lib.tagged_track_ids(&rule(vec![night, drive], vec![], vec![sad])).unwrap(), vec![11]);
    assert_eq!(lib.tagged_track_ids(&rule(vec![], vec![night, drive], vec![])).unwrap(), vec![10, 11, 12, 13]);
    assert!(lib.tagged_track_ids(&rule(vec![], vec![], vec![sad])).unwrap().is_empty(), "no tag to look for selects nothing");
    assert_eq!(lib.tagged_duration(&rule(vec![night], vec![], vec![])).unwrap(), (3, 180_000));
}

#[test]
fn source_items_carry_tags_by_their_identity() {
    let lib = library();
    track(&lib, 10, None, "A", 1000);
    let night = lib.create_tag("Night", "mine").unwrap();
    let drive = lib.create_tag("Drive", "mine").unwrap();
    let item = |identity| SourceItem { source: "app.example.music", kind: "track", identity, isrc: Some("USAAA0000001") };
    assert_eq!(lib.tag_source_items(night, &[item("song-1"), item("song-2")], true, "hand").unwrap(), 2);
    lib.tag_source_items(drive, &[item("song-1")], true, "hand").unwrap();
    lib.tag_tracks(night, &[10], true, "hand").unwrap();
    lib.tag_tracks(drive, &[10], true, "hand").unwrap();
    assert_eq!(uses(&lib, night), 3);
    let both = TagRule { all_of: vec![night, drive], ..Default::default() };
    assert_eq!(lib.tagged_source_tracks(&both).unwrap(), vec![("app.example.music".to_string(), "song-1".to_string())]);
    let shared = lib.tag_co_counts(&[night, drive]).unwrap();
    assert_eq!((shared[&night], shared[&drive]), (2, 2), "track 10 and song-1 carry both");
    let names = lib.source_item_tags().unwrap();
    assert_eq!(names[&("app.example.music".to_string(), "track".to_string(), "song-1".to_string())], vec!["Drive", "Night"]);
    let bad = SourceItem { source: "", kind: "track", identity: "x", isrc: None };
    assert!(lib.tag_source_items(night, &[bad], true, "hand").is_err());
}

#[test]
fn shared_counts_follow_what_is_picked() {
    let lib = library();
    for id in 10..14 {
        track(&lib, id, None, "A", 1000);
    }
    let night = lib.create_tag("Night", "mine").unwrap();
    let drive = lib.create_tag("Drive", "mine").unwrap();
    let rain = lib.create_tag("Rain", "mine").unwrap();
    lib.tag_tracks(night, &[10, 11, 12], true, "hand").unwrap();
    lib.tag_tracks(drive, &[11, 12], true, "hand").unwrap();
    lib.tag_tracks(rain, &[13], true, "hand").unwrap();
    let shared = lib.tag_co_counts(&[night]).unwrap();
    assert_eq!(shared.get(&night), Some(&3));
    assert_eq!(shared.get(&drive), Some(&2));
    assert_eq!(shared.get(&rain), None, "nothing tagged Night is tagged Rain");
    assert!(lib.tag_co_counts(&[]).unwrap().is_empty());
}

#[test]
fn deleting_a_tag_takes_it_off_everything() {
    let lib = library();
    album(&lib, 1, "Mezzanine");
    track(&lib, 10, Some(1), "A", 1000);
    let night = lib.create_tag("Night", "mine").unwrap();
    lib.tag_tracks(night, &[10], true, "hand").unwrap();
    lib.tag_albums(night, &[1], true, "hand").unwrap();
    lib.tag_source_items(night, &[SourceItem { source: "p", kind: "album", identity: "r", isrc: None }], true, "hand").unwrap();
    lib.dismiss_suggestion(&format!("tag:{night}"), "track:10").unwrap();
    lib.delete_tag(night).unwrap();
    for table in ["track_tags", "album_tags", "source_tags", "tag_dismissed"] {
        let left: i64 = lib.db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0, "{table} keeps nothing of a deleted tag");
    }
}

#[test]
fn a_deleted_track_or_record_leaves_no_link() {
    let lib = library();
    album(&lib, 1, "Mezzanine");
    track(&lib, 10, Some(1), "A", 1000);
    let night = lib.create_tag("Night", "mine").unwrap();
    lib.tag_tracks(night, &[10], true, "hand").unwrap();
    lib.tag_albums(night, &[1], true, "hand").unwrap();
    lib.db.execute_batch("DELETE FROM tracks; DELETE FROM albums;").unwrap();
    assert_eq!(uses(&lib, night), 0);
    let links: i64 = lib.db.query_row("SELECT (SELECT count(*) FROM track_tags) + (SELECT count(*) FROM album_tags)", [], |r| r.get(0)).unwrap();
    assert_eq!(links, 0);
}

#[test]
fn an_occasion_list_is_a_playlist_written_from_its_rule() {
    let lib = library();
    for id in 10..14 {
        track(&lib, id, None, if id < 12 { "A" } else { "B" }, 60_000);
    }
    let night = lib.create_tag("Night", "mine").unwrap();
    lib.tag_tracks(night, &[10, 11], true, "hand").unwrap();
    let rule = TagRule { all_of: vec![night], ..Default::default() };
    let id = lib.save_tag_list(None, "Night drive", &rule, None, None).unwrap();
    let (writable, folder): (i64, Option<i64>) = lib.db.query_row("SELECT writable, folder_id FROM playlists WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(writable, 0, "nobody edits it by hand");
    assert!(folder.is_some(), "it lives in the lists folder");
    let entries = |lib: &Library| lib.db.prepare("SELECT track_id FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY position").unwrap()
        .query_map([id], |r| r.get::<_, i64>(0)).unwrap().map(Result::unwrap).collect::<Vec<_>>();
    assert_eq!(entries(&lib), vec![10, 11]);
    lib.tag_tracks(night, &[12, 13], true, "hand").unwrap();
    assert_eq!(lib.rebuild_tag_lists(Some(&[night])).unwrap(), 1);
    assert_eq!(entries(&lib), vec![10, 11, 12, 13], "a track tagged later joins");
    let other = lib.create_tag("Other", "mine").unwrap();
    assert_eq!(lib.rebuild_tag_lists(Some(&[other])).unwrap(), 0, "a list is written again only when its tags change");
    assert_eq!(lib.save_tag_list(Some(id), "Late drive", &rule, None, Some(1)).unwrap(), id, "editing keeps the playlist");
    assert_eq!(entries(&lib).len(), 2, "one per artist");
    assert_eq!(lib.tag_lists().unwrap()[0].name, "Late drive");
    let second = lib.save_tag_list(None, "Second", &rule, None, None).unwrap();
    let folders: i64 = lib.db.query_row("SELECT count(DISTINCT folder_id) FROM playlists WHERE id IN (?1, ?2)", [id, second], |r| r.get(0)).unwrap();
    assert_eq!(folders, 1, "every list goes to the same folder");
}

#[test]
fn a_time_cap_stops_the_pick_and_a_copy_keeps_it() {
    let lib = library();
    for id in 10..20 {
        track(&lib, id, None, &format!("Artist {id}"), 60_000);
    }
    let night = lib.create_tag("Night", "mine").unwrap();
    lib.tag_tracks(night, &(10..20).collect::<Vec<_>>(), true, "hand").unwrap();
    let rule = TagRule { all_of: vec![night], ..Default::default() };
    assert_eq!(lib.tag_list_preview(&rule, Some(3), None).unwrap(), (10, 3, 180_000));
    let id = lib.save_tag_list(None, "Short", &rule, Some(3), None).unwrap();
    let copy = lib.copy_playlist(id, "Short, today").unwrap();
    let (count, writable): (i64, i64) = lib.db.query_row(
        "SELECT (SELECT count(*) FROM playlist_tracks WHERE playlist_id = ?1), writable FROM playlists WHERE id = ?1",
        [copy], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((count, writable), (3, 1), "a hand-made copy of today's pick");
    assert!(lib.save_tag_list(None, "Empty", &TagRule::default(), None, None).is_err(), "a list needs a tag");
}

#[test]
fn a_list_may_hold_source_tracks() {
    let lib = library();
    let night = lib.create_tag("Night", "mine").unwrap();
    lib.tag_source_items(night, &[SourceItem { source: "app.example.music", kind: "track", identity: "song-1", isrc: None }], true, "hand").unwrap();
    let id = lib.save_tag_list(None, "Night", &TagRule { all_of: vec![night], ..Default::default() }, None, None).unwrap();
    let (external, provider): (String, String) = lib.db.query_row(
        "SELECT p.external_id, s.provider FROM playlist_tracks p JOIN sources s ON s.id = p.source_id WHERE p.playlist_id = ?1",
        [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    let entry = chilpa_models::RemoteEntry::new(chilpa_models::SourceId::new("plugin", "app.example.music"), "song-1").to_entry();
    assert_eq!((external, provider.as_str()), (entry, "local"), "kept as a queue entry, the way a playlist keeps one");
}

fn vector(direction: usize, noise: f32) -> Vec<f32> {
    (0..crate::store::sonic::VECTOR_LENGTH).map(|i| if i == direction { 1.0 } else { noise * ((i % 7) as f32 - 3.0) / 3.0 }).collect()
}

#[test]
fn tracks_that_sound_like_a_tag_are_offered_it() {
    let lib = library();
    for id in 1..=20 {
        track(&lib, id, None, "A", 1000);
        let direction = if id <= 12 { 0 } else { 5 };
        assert!(lib.hear_now(id, &crate::store::sonic::Model::new("a", 1), [0.1; 6], &vector(direction, 0.01 * (id % 3) as f32)).unwrap());
    }
    let night = lib.create_tag("Night", "mine").unwrap();
    lib.tag_tracks(night, &[1, 2, 3, 4, 5, 6], true, "hand").unwrap();
    let found = lib.similar_suggestions(&[night]).unwrap();
    let offered: Vec<i64> = found.iter().map(|s| s.track).collect();
    assert!(!offered.is_empty());
    assert!(offered.iter().all(|id| (7..=12).contains(id)), "only the ones pointing the same way, not tagged yet: {offered:?}");
    let few = lib.create_tag("Few", "mine").unwrap();
    lib.tag_tracks(few, &[13, 14], true, "hand").unwrap();
    assert!(lib.similar_suggestions(&[few]).unwrap().is_empty(), "two tracks teach nothing");
}

#[test]
fn another_copy_of_a_recording_is_offered_its_tag() {
    let lib = library();
    track(&lib, 10, None, "A", 1000);
    track(&lib, 11, None, "A", 1000);
    track(&lib, 12, None, "A", 1000);
    lib.db.execute_batch("UPDATE tracks SET isrc = 'USAAA0000001' WHERE id IN (10, 11); UPDATE tracks SET isrc = 'USAAA0000002' WHERE id = 12;").unwrap();
    let night = lib.create_tag("Night", "mine").unwrap();
    lib.tag_tracks(night, &[10], true, "hand").unwrap();
    let drive = lib.create_tag("Drive", "mine").unwrap();
    lib.tag_source_items(drive, &[SourceItem { source: "p", kind: "track", identity: "s", isrc: Some("USAAA0000002") }], true, "hand").unwrap();
    let mut found: Vec<(String, i64)> = lib.recording_suggestions().unwrap().into_iter().map(|s| (s.tag_key, s.track)).collect();
    found.sort();
    assert_eq!(found, vec![(format!("tag:{night}"), 11), (format!("tag:{drive}"), 12)]);
}

#[test]
fn a_dismissed_suggestion_is_remembered() {
    let lib = library();
    lib.dismiss_suggestion("mood.relaxed", "track:10").unwrap();
    lib.dismiss_suggestion("mood.relaxed", "track:10").unwrap();
    assert_eq!(lib.dismissed_suggestions().unwrap(), HashSet::from([("mood.relaxed".to_string(), "track:10".to_string())]));
}

#[test]
fn tags_go_to_a_file_and_back() {
    let from = library();
    album(&from, 1, "Mezzanine");
    track(&from, 10, Some(1), "A", 1000);
    track(&from, 11, None, "B", 1000);
    let night = from.create_tag("Night", "occasion").unwrap();
    from.tag_tracks(night, &[11], true, "hand").unwrap();
    from.tag_albums(night, &[1], true, "hand").unwrap();
    from.tag_source_items(night, &[SourceItem { source: "p", kind: "track", identity: "s", isrc: None }], true, "hand").unwrap();
    from.save_tag_list(None, "Night", &TagRule { all_of: vec![night], ..Default::default() }, Some(30), None).unwrap();
    let doc = from.export_tags().unwrap();

    let to = library();
    album(&to, 7, "Mezzanine");
    track(&to, 10, Some(7), "A", 1000);
    let done = to.import_tags(&doc).unwrap();
    assert_eq!(done, Imported { tags: 1, links: 2, missing: 1 }, "track 11 is not in this library");
    let tag = to.tags().unwrap().into_iter().next().unwrap();
    assert_eq!((tag.name.as_str(), tag.group.as_str(), tag.uses), ("Night", "occasion", 2));
    assert_eq!(to.tag_lists().unwrap().len(), 1);
    assert!(to.import_tags(&serde_json::json!({"tags": []})).is_err(), "not a tags file");
}

/// 2 and N4: another copy of what carries the tag is not a find, and of the
/// copies of one recording one is enough.
#[test]
fn what_sounds_like_a_tag_is_offered_once_whatever_its_copies() {
    let lib = library();
    for id in 1..=20 {
        track(&lib, id, None, "A", 1000);
        assert!(lib.hear_now(id, &crate::store::sonic::Model::new("a", 1), [0.1; 6], &vector(if id <= 12 { 0 } else { 5 }, 0.01 * (id % 3) as f32)).unwrap());
    }
    lib.db.execute_batch("UPDATE tracks SET title = 'T1' WHERE id = 7; UPDATE tracks SET title = 'T9' WHERE id IN (10, 11)").unwrap();
    let night = lib.create_tag("Night", "mine").unwrap();
    lib.tag_tracks(night, &[1, 2, 3, 4, 5, 6], true, "hand").unwrap();
    let mut offered: Vec<i64> = lib.similar_suggestions(&[night]).unwrap().iter().map(|s| s.track).collect();
    offered.sort_unstable();
    assert_eq!(offered.len(), 3, "one of 9, 10 and 11, and not 7: {offered:?}");
    assert!(offered.contains(&8) && offered.contains(&12), "{offered:?}");
}

/// 2: one code on two songs, or none that is one, joins nothing.
#[test]
fn a_code_alone_does_not_make_another_copy() {
    let lib = library();
    for (id, ms) in [(10, 100_000), (11, 101_000), (12, 300_000), (13, 50_000), (14, 51_000)] {
        track(&lib, id, None, "A", ms);
    }
    lib.db.execute_batch("UPDATE tracks SET isrc = 'USAAA0000001' WHERE id IN (10, 11, 12); UPDATE tracks SET isrc = 'PMEDIA' WHERE id IN (13, 14)").unwrap();
    let offered = || lib.recording_suggestions().unwrap().into_iter().map(|s| (s.tag_key, s.track)).collect::<Vec<_>>();
    let night = lib.create_tag("Night", "mine").unwrap();
    lib.tag_tracks(night, &[10, 13], true, "hand").unwrap();
    assert_eq!(offered(), [(format!("tag:{night}"), 11)]);
    lib.tag_tracks(night, &[10, 13], false, "hand").unwrap();
    let item = |identity: &'static str, isrc: &'static str| SourceItem { source: "p", kind: "track", identity, isrc: Some(isrc) };
    lib.tag_source_items(night, &[item("s", "USAAA0000001"), item("t", "PMEDIA")], true, "hand").unwrap();
    assert_eq!(offered(), [], "it may be any of the two songs");
    lib.db.execute("UPDATE tracks SET isrc = NULL WHERE id = 12", []).unwrap();
    assert_eq!(offered(), [(format!("tag:{night}"), 10), (format!("tag:{night}"), 11)]);
    lib.db.execute("UPDATE tracks SET isrc = 'us-aaa-00-00001' WHERE id = 11", []).unwrap();
    assert_eq!(offered().len(), 2, "however it is written");
}

#[test]
fn the_code_of_a_track_of_a_source_that_is_off_says_nothing() {
    let lib = library();
    track(&lib, 10, None, "A", 100_000);
    track(&lib, 11, None, "A", 300_000);
    let server = lib.source_id("subsonic", "home").unwrap();
    lib.db.execute_batch(&format!("UPDATE sources SET kind = 'server' WHERE id = {server}; UPDATE tracks SET isrc = 'USAAA0000001' WHERE id IN (10, 11);
        UPDATE tracks SET source_id = {server} WHERE id = 11")).unwrap();
    let night = lib.create_tag("Night", "mine").unwrap();
    lib.tag_source_items(night, &[SourceItem { source: "p", kind: "track", identity: "s", isrc: Some("USAAA0000001") }], true, "hand").unwrap();
    let offered = || lib.recording_suggestions().unwrap().into_iter().map(|s| s.track).collect::<Vec<_>>();
    assert!(offered().is_empty(), "it may be any of the two songs");
    lib.db.execute("UPDATE sources SET enabled = 0 WHERE id = ?1", [server]).unwrap();
    assert_eq!(offered(), [10]);
}

/// The number of a tag is given again, so nothing may keep it when it goes.
#[test]
fn a_list_does_not_follow_the_next_tag_with_the_number_of_one_that_went() {
    let lib = library();
    track(&lib, 1, None, "A", 1000);
    track(&lib, 2, None, "B", 1000);
    let keep = lib.create_tag("Keep", "mine").unwrap();
    lib.tag_tracks(keep, &[1, 2], true, "hand").unwrap();
    let night = lib.create_tag("Night", "mine").unwrap();
    let list = lib.save_tag_list(None, "Road", &TagRule { any_of: vec![keep], none_of: vec![night], ..Default::default() }, None, None).unwrap();
    lib.delete_tag(night).unwrap();
    let other = lib.create_tag("Morning", "mine").unwrap();
    assert_eq!(other, night, "the number is given again");
    lib.tag_tracks(other, &[1], true, "hand").unwrap();
    assert_eq!(lib.tag_list(list).unwrap().unwrap().rule, TagRule { any_of: vec![keep], ..Default::default() });
    lib.rebuild_tag_lists(None).unwrap();
    assert_eq!(lib.playlist_entries(list).unwrap().len(), 2);
}
