use super::{
    model::Row,
    tests::{mp3, session},
    worker::Session,
};
use chilpa_tags::edit::{self, Change, FileChanges, Options};
use serde_json::{Map, Value, json};
use std::sync::atomic::AtomicBool;

const IDENTITY_AND_LABEL: [&str; 9] = [
    "musicbrainz_release_id",
    "musicbrainz_release_group_id",
    "musicbrainz_recording_id",
    "musicbrainz_track_id",
    "disc_number",
    "disc_total",
    "track_number",
    "track_total",
    "label",
];

const OTHER_RELEASE: &str = "00000000-0000-0000-0000-0000000000aa";

/// One disc of five tracks with a complete identity, credited artists and
/// a disc title.
fn five_tracks() -> Value {
    let credits = json!([{"name":"Artist B","join":"","id":"00000000-0000-0000-0000-0000000000b1"}]);
    let tracks: Vec<Value> = (1..=5u32)
        .map(|number| {
            json!({"disc":1,"number":number,"title":format!("Part {number}"),"duration_ms":1000,"credits":credits,
                "recording_id":format!("00000000-0000-0000-0000-0000000001{number:02}"),
                "track_id":format!("00000000-0000-0000-0000-0000000002{number:02}")})
        })
        .collect();
    json!({"provider":"musicbrainz","id":"00000000-0000-0000-0000-000000000001","title":"A record","credits":credits,
        "date":"2001","genres":["Jazz"],"label":"A label","catalog_number":"AL-1","catalog_numbers":[],"country":"","barcode":"",
        "discs":1,"media_titles":["Disc one"],"release_group_id":"00000000-0000-0000-0000-000000000002","url":"","tracks":tracks})
}

/// Saves a lookup that maps every selected file to the candidate track at
/// `index`, with a composer and a work, and returns the group key a request
/// names. A lookup skips what is not selected.
fn offer(session: &Session, index: usize) -> String {
    offer_release(session, index, five_tracks())
}

fn offer_release(session: &Session, index: usize, release: Value) -> String {
    let mut evidence = Map::new();
    let mut mappings = Vec::new();
    let mut group = String::new();
    let mut after = 0;
    while let Some(entry) = session.manifest.next(after).unwrap() {
        after = entry.id;
        if !entry.selected {
            continue;
        }
        let row = Row::read(&entry).unwrap();
        evidence.insert(
            entry.id.to_string(),
            json!(super::lookup::evidence(&row).unwrap()),
        );
        mappings.push(json!({"track":entry.id,"index":index,"composers":["A Composer"],"work":"A Work"}));
        group = entry.group.clone();
    }
    let candidate = json!({"score":95,"release":release,"mappings":mappings});
    let body = json!({"group":group,"evidence":evidence,"candidate":candidate});
    session
        .manifest
        .put_document("candidate", "fixture", &body.to_string())
        .unwrap();
    format!("7:{group}")
}

fn request(
    session: &Session,
    group: &str,
    fields: &[&str],
    fill_empty_only: bool,
) -> super::candidate::Request {
    serde_json::from_value(json!({"candidateKey":"fixture","groupKey":group,"dataRevision":session.revision,
        "targets":{"mode":"selected"},"fields":fields,"genresOperation":"append_unique","fillEmptyOnly":fill_empty_only}))
    .unwrap()
}

#[test]
fn a_candidate_plan_says_whether_it_fills_empty_fields_only() {
    let directory = tempfile::tempdir().unwrap();
    let path = mp3(directory.path(), "one", "Artist A");
    let session = session(directory.path());
    session.open(&[path], &AtomicBool::new(false)).unwrap();
    let group = offer(&session, 1);
    let mut ids = Vec::new();
    for fill_empty_only in [true, false] {
        session
            .candidate(&request(&session, &group, &["label"], fill_empty_only))
            .unwrap();
        let plan = session.document("plan").unwrap();
        assert_eq!(plan["fillEmptyOnly"], fill_empty_only, "{plan}");
        ids.push(plan["id"].clone());
    }
    assert_ne!(ids[0], ids[1], "the mode is part of what the plan is");
}

/// Applies the identity fields and the label of track 2 of 5, filling
/// empty fields only, over a file that says it is `track` of `total`.
fn fill_identity(track: u32, total: Option<u32>) -> (Value, Map<String, Value>) {
    let directory = tempfile::tempdir().unwrap();
    let path = mp3(directory.path(), "one", "Artist A");
    let mut changes = FileChanges::none(path.clone());
    changes.track_number = Change::Set(track);
    if let Some(total) = total {
        changes.track_total = Change::Set(total);
    }
    edit::stage(&[changes], Options::default(), &mut |_, _| {})
        .unwrap()
        .commit()
        .unwrap();
    let session = session(directory.path());
    session.open(&[path], &AtomicBool::new(false)).unwrap();
    let group = offer(&session, 1);
    session
        .candidate(&request(&session, &group, &IDENTITY_AND_LABEL, true))
        .unwrap();
    let plan = session.document("plan").unwrap();
    assert_eq!(plan["canApply"], true, "{plan}");
    session.apply_plan(plan["id"].as_str().unwrap()).unwrap();
    let entry = session.manifest.next(0).unwrap().unwrap();
    (plan, Row::read(&entry).unwrap().changes())
}

#[test]
fn filling_empty_fields_writes_the_release_identity_whole_or_not_at_all() {
    let (plan, changes) = fill_identity(1, Some(3));
    assert_eq!(changes.get("label"), Some(&json!("A label")), "{plan}");
    for field in &IDENTITY_AND_LABEL[..8] {
        assert!(
            !changes.contains_key(*field),
            "a file that says 1/3 takes no identity of track 2/5, {field}: {changes:?}"
        );
    }

    let (plan, changes) = fill_identity(2, None);
    assert_eq!(
        changes.get("musicbrainz_recording_id"),
        Some(&json!("00000000-0000-0000-0000-000000000102")),
        "{plan}"
    );
    assert_eq!(
        changes.get("musicbrainz_release_id"),
        Some(&json!("00000000-0000-0000-0000-000000000001"))
    );
    assert_eq!(changes.get("track_total"), Some(&json!(5)));
    assert_eq!(changes.get("disc_number"), Some(&json!(1)));
    assert!(
        !changes.contains_key("track_number"),
        "the position it already has stays"
    );
}

/// A file of the record: `track` of `total`, and the release it names.
fn record(directory: &std::path::Path, name: &str, track: u32, total: Option<u32>, release: Option<&str>) -> std::path::PathBuf {
    let path = mp3(directory, name, "Artist A");
    let mut changes = FileChanges::none(path.clone());
    changes.track_number = Change::Set(track);
    if let Some(total) = total {
        changes.track_total = Change::Set(total);
    }
    if let Some(release) = release {
        changes.musicbrainz_release_id = Change::Set(release.into());
    }
    edit::stage(&[changes], Options::default(), &mut |_, _| {})
        .unwrap()
        .commit()
        .unwrap();
    path
}

/// The fields each file's preview row would write.
fn planned(session: &Session) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut after = 0;
    while let Some((id, body)) = session.manifest.next_plan_entry(after).unwrap() {
        after = id;
        let row: Value = serde_json::from_str(&body).unwrap();
        rows.push(
            row["patches"]
                .as_array()
                .unwrap()
                .iter()
                .map(|patch| patch["field"].as_str().unwrap().to_string())
                .collect(),
        );
    }
    rows
}

#[test]
fn filling_empty_fields_refuses_to_leave_two_releases_in_one_group() {
    let directory = tempfile::tempdir().unwrap();
    let kept = record(directory.path(), "kept", 2, None, Some(OTHER_RELEASE));
    let filled = record(directory.path(), "filled", 2, None, None);
    let session = session(directory.path());
    session.open(&[kept, filled], &AtomicBool::new(false)).unwrap();
    regroup(&session, |row| row.group = "local:fixture".into());
    let group = offer(&session, 1);
    session
        .candidate(&request(&session, &group, &IDENTITY_AND_LABEL, true))
        .unwrap();
    let plan = session.document("plan").unwrap();
    assert_eq!(plan["canApply"], false, "{plan}");
    assert!(
        plan["error"]
            .as_str()
            .unwrap()
            .contains("These files identify different releases"),
        "{plan}"
    );
}

#[test]
fn a_file_that_keeps_its_identity_takes_nothing_from_a_contradicting_track() {
    let fields = [
        &IDENTITY_AND_LABEL[..],
        &["title", "artist_credit", "artists", "composers", "work", "disc_subtitle", "musicbrainz_artist_ids", "musicbrainz_album_artist_ids"],
    ]
    .concat();
    // Empty in the file, so filling empty fields writes them unless the
    // track contradicts the file.
    let mapped = ["composers", "work", "disc_subtitle", "musicbrainz_artist_ids"];
    for (track, total, contradicts) in [(1, Some(3), true), (2, Some(3), false)] {
        let directory = tempfile::tempdir().unwrap();
        let path = record(directory.path(), "one", track, total, None);
        let session = session(directory.path());
        session.open(&[path], &AtomicBool::new(false)).unwrap();
        let group = offer(&session, 1);
        session
            .candidate(&request(&session, &group, &fields, true))
            .unwrap();
        let rows = planned(&session);
        let written = rows.first().cloned().unwrap_or_default();
        assert!(written.contains(&"label".to_string()), "{written:?}");
        assert!(!written.iter().any(|field| field.starts_with("musicbrainz_") && !field.ends_with("artist_ids")), "{written:?}");
        for field in mapped {
            assert_eq!(
                written.contains(&field.to_string()),
                !contradicts,
                "{track}/{total:?}, {field}: {written:?}"
            );
        }
    }
}

/// Changes every open file's row in the manifest.
fn regroup(session: &Session, mut change: impl FnMut(&mut Row)) {
    let mut after = 0;
    while let Some(entry) = session.manifest.next(after).unwrap() {
        after = entry.id;
        let mut row = Row::read(&entry).unwrap();
        change(&mut row);
        session.manifest.update(&row.entry(entry.id).unwrap()).unwrap();
    }
}

fn deselect(session: &Session, name: &str) {
    regroup(session, |row| {
        if row.path.ends_with(&format!("{name}.mp3")) {
            row.selected = false;
        }
    });
}

#[test]
fn a_contradicting_track_gives_nothing_even_without_identity_fields() {
    for fields in [&["composers", "work", "musicbrainz_artist_ids"][..], &["composers", "work", "musicbrainz_artist_ids", "track_number"]] {
        let directory = tempfile::tempdir().unwrap();
        let path = record(directory.path(), "one", 1, Some(3), None);
        let session = session(directory.path());
        session.open(&[path], &AtomicBool::new(false)).unwrap();
        let group = offer(&session, 1);
        session.candidate(&request(&session, &group, fields, true)).unwrap();
        let written = planned(&session).first().cloned().unwrap_or_default();
        assert!(written.is_empty(), "{fields:?}: {written:?}");
        let plan = session.document("plan").unwrap();
        assert!(!plan["fieldChoices"].as_array().unwrap().iter().any(|choice| choice["field"] == "composers"), "{plan}");
    }
}

#[test]
fn a_file_of_another_release_takes_nothing_of_this_one() {
    let fields = [
        &IDENTITY_AND_LABEL[..],
        &["catalog_number", "date", "genres", "musicbrainz_album_artist_ids", "composers"],
    ]
    .concat();
    let directory = tempfile::tempdir().unwrap();
    let path = record(directory.path(), "one", 2, None, Some(OTHER_RELEASE));
    let session = session(directory.path());
    session.open(&[path], &AtomicBool::new(false)).unwrap();
    let group = offer(&session, 1);
    session.candidate(&request(&session, &group, &fields, true)).unwrap();
    let written = planned(&session).first().cloned().unwrap_or_default();
    assert!(written.is_empty(), "{written:?}");
}

#[test]
fn a_file_left_out_before_the_lookup_still_counts_in_a_joined_group() {
    let directory = tempfile::tempdir().unwrap();
    let kept = record(directory.path(), "kept", 2, None, Some(OTHER_RELEASE));
    let filled = record(directory.path(), "filled", 2, None, None);
    let session = session(directory.path());
    session.open(&[kept, filled], &AtomicBool::new(false)).unwrap();
    regroup(&session, |row| row.group = "local:fixture".into());
    deselect(&session, "kept");
    let group = offer(&session, 1);
    session
        .candidate(&request(&session, &group, &IDENTITY_AND_LABEL, false))
        .unwrap();
    let plan = session.document("plan").unwrap();
    assert!(plan["error"].as_str().unwrap().contains("These files identify different releases"), "{plan}");
}

#[test]
fn replacing_the_release_of_part_of_a_plain_group_is_no_join() {
    let directory = tempfile::tempdir().unwrap();
    let first = record(directory.path(), "first", 1, None, Some(OTHER_RELEASE));
    let second = record(directory.path(), "second", 2, None, Some(OTHER_RELEASE));
    let session = session(directory.path());
    session.open(&[first, second], &AtomicBool::new(false)).unwrap();
    let mut groups = std::collections::BTreeSet::new();
    regroup(&session, |row| { groups.insert(row.group.clone()); });
    assert_eq!(groups.len(), 1, "one plain group");
    let group = offer(&session, 1);
    deselect(&session, "first");
    session
        .candidate(&request(&session, &group, &IDENTITY_AND_LABEL, false))
        .unwrap();
    let plan = session.document("plan").unwrap();
    assert!(!plan["error"].as_str().unwrap().contains("different releases"), "{plan}");
    assert!(planned(&session).iter().any(|row| row.contains(&"musicbrainz_release_id".to_string())), "{plan}");
}

#[test]
fn a_held_id_in_another_case_is_the_same_id() {
    let mut release = five_tracks();
    release["id"] = json!("00000000-0000-0000-0000-0000000000ab");
    let directory = tempfile::tempdir().unwrap();
    let path = record(directory.path(), "one", 2, None, Some("00000000-0000-0000-0000-0000000000AB"));
    let session = session(directory.path());
    session.open(&[path], &AtomicBool::new(false)).unwrap();
    let group = offer_release(&session, 1, release);
    session
        .candidate(&request(&session, &group, &IDENTITY_AND_LABEL, true))
        .unwrap();
    let written = planned(&session).first().cloned().unwrap_or_default();
    assert!(written.contains(&"musicbrainz_recording_id".to_string()), "{written:?}");
}
