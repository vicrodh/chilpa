use super::{
    model::Row,
    tests::{mp3, session},
    worker::Session,
};
use chilpa_tags::edit::{self, Change, FileChanges, Options};
use serde_json::{Map, Value, json};
use std::sync::atomic::AtomicBool;

pub(super) const IDENTITY_AND_LABEL: [&str; 9] = [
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

pub(super) fn request(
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
    if plan["canApply"] == true {
        session.apply_plan(plan["id"].as_str().unwrap()).unwrap();
    }
    let entry = session.manifest.next(0).unwrap().unwrap();
    (plan, Row::read(&entry).unwrap().changes())
}

#[test]
fn filling_empty_fields_writes_the_release_identity_whole_or_not_at_all() {
    let (plan, changes) = fill_identity(1, Some(3));
    assert!(
        changes.is_empty(),
        "a file that says 1/3 takes nothing of track 2/5, not even the label: {changes:?} {plan}"
    );

    let (plan, changes) = fill_identity(2, None);
    assert_eq!(plan["canApply"], true, "{plan}");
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
pub(super) fn planned(session: &Session) -> Vec<Vec<String>> {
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
    assert!(plan["error"].as_str().unwrap().contains(ANOTHER_RELEASE), "{plan}");
    assert!(planned(&session).iter().all(Vec::is_empty), "{:?}", planned(&session));
}

/// What the plan says when a file of the group names another release.
pub(super) const ANOTHER_RELEASE: &str = "names another release";

#[test]
fn a_file_that_contradicts_its_track_or_disc_takes_nothing() {
    let fields = [
        &IDENTITY_AND_LABEL[..],
        &["title", "artist_credit", "artists", "composers", "work", "disc_subtitle", "musicbrainz_artist_ids", "musicbrainz_album_artist_ids"],
    ]
    .concat();
    // Empty in the file, so filling empty fields writes them unless the
    // file says it is another track or a track of a disc of another length.
    let mapped = ["label", "composers", "work", "disc_subtitle", "musicbrainz_artist_ids", "musicbrainz_recording_id"];
    for (track, total, contradicts) in [(1, Some(3), true), (2, Some(3), true), (2, Some(5), false), (2, None, false)] {
        let directory = tempfile::tempdir().unwrap();
        let path = record(directory.path(), "one", track, total, None);
        let session = session(directory.path());
        session.open(&[path], &AtomicBool::new(false)).unwrap();
        let group = offer(&session, 1);
        session
            .candidate(&request(&session, &group, &fields, true))
            .unwrap();
        let written = planned(&session).first().cloned().unwrap_or_default();
        if contradicts {
            assert!(written.is_empty(), "{track}/{total:?}: {written:?}");
        }
        for field in mapped {
            assert_eq!(
                written.contains(&field.to_string()),
                !contradicts,
                "{track}/{total:?}, {field}: {written:?}"
            );
        }
    }
}

/// A file that says it is 2/3 is no track of a disc of five, in the batch
/// as in the editor.
#[test]
fn a_file_of_a_three_track_disc_takes_nothing_of_a_five_track_one() {
    let directory = tempfile::tempdir().unwrap();
    let path = record(directory.path(), "one", 2, Some(3), None);
    let session = session(directory.path());
    session.open(&[path], &AtomicBool::new(false)).unwrap();
    let group = offer(&session, 1);
    session
        .candidate(&request(&session, &group, &IDENTITY_AND_LABEL, true))
        .unwrap();
    let written = planned(&session).first().cloned().unwrap_or_default();
    assert!(written.is_empty(), "{written:?}");
}

/// Changes every open file's row in the manifest.
pub(super) fn regroup(session: &Session, mut change: impl FnMut(&mut Row)) {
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

/// Like [`offer_release`], with the track each selected file is mapped to.
pub(super) fn offer_each(session: &Session, release: Value, index: impl Fn(&Row) -> usize) -> String {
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
        evidence.insert(entry.id.to_string(), json!(super::lookup::evidence(&row).unwrap()));
        mappings.push(json!({"track":entry.id,"index":index(&row),"composers":[],"work":""}));
        group = entry.group.clone();
    }
    let body = json!({"group":group,"evidence":evidence,"candidate":{"score":95,"release":release,"mappings":mappings}});
    session.manifest.put_document("candidate", "fixture", &body.to_string()).unwrap();
    format!("7:{group}")
}

pub(super) fn select_only(session: &Session, name: &str) {
    regroup(session, |row| row.selected = row.path.ends_with(&format!("{name}.mp3")));
}

/// Fills `first` alone with the five-track release, filling empty fields
/// only, and leaves it pending.
fn fill_first_pending(session: &Session) {
    select_only(session, "first");
    let group = offer(session, 1);
    session
        .candidate(&request(session, &group, &IDENTITY_AND_LABEL, true))
        .unwrap();
    let plan = session.document("plan").unwrap();
    assert_eq!(plan["canApply"], true, "{plan}");
    session.apply_plan(plan["id"].as_str().unwrap()).unwrap();
}

fn another_release() -> Value {
    let mut release = five_tracks();
    release["id"] = json!(OTHER_RELEASE);
    release
}

#[test]
fn a_pending_release_of_one_disc_counts_when_another_disc_is_filled() {
    let directory = tempfile::tempdir().unwrap();
    let first = record(directory.path(), "first", 2, None, None);
    let second = record(directory.path(), "second", 2, None, None);
    let session = session(directory.path());
    session.open(&[first, second], &AtomicBool::new(false)).unwrap();
    regroup(&session, |row| row.group = "local:fixture".into());
    fill_first_pending(&session);
    // The other disc alone, looked up after the first was filled and not saved.
    select_only(&session, "second");
    let group = offer_release(&session, 1, another_release());
    session
        .candidate(&request(&session, &group, &IDENTITY_AND_LABEL, true))
        .unwrap();
    let plan = session.document("plan").unwrap();
    assert_eq!(plan["canApply"], false, "{plan}");
    assert!(plan["error"].as_str().unwrap().contains(ANOTHER_RELEASE), "{plan}");
    assert!(planned(&session).iter().all(Vec::is_empty), "{:?}", planned(&session));
}

#[test]
fn a_pending_release_of_part_of_a_plain_group_keeps_another_out_of_the_rest() {
    let directory = tempfile::tempdir().unwrap();
    let first = record(directory.path(), "first", 2, None, None);
    let second = record(directory.path(), "second", 2, None, None);
    let session = session(directory.path());
    session.open(&[first, second], &AtomicBool::new(false)).unwrap();
    let mut groups = std::collections::BTreeSet::new();
    regroup(&session, |row| { groups.insert(row.group.clone()); });
    assert_eq!(groups.len(), 1, "one plain group");
    fill_first_pending(&session);
    regroup(&session, |row| row.selected = true);
    let group = offer_release(&session, 1, another_release());
    session
        .candidate(&request(&session, &group, &IDENTITY_AND_LABEL, true))
        .unwrap();
    let plan = session.document("plan").unwrap();
    assert_eq!(plan["canApply"], false, "{plan}");
    assert!(plan["error"].as_str().unwrap().contains(ANOTHER_RELEASE), "{plan}");
    assert!(planned(&session).iter().all(Vec::is_empty), "{:?}", planned(&session));
}

#[test]
fn a_held_id_in_another_case_is_not_required_again() {
    let mut release = five_tracks();
    release["id"] = json!("00000000-0000-0000-0000-0000000000ab");
    let directory = tempfile::tempdir().unwrap();
    let path = record(directory.path(), "one", 2, None, Some("00000000-0000-0000-0000-0000000000AB"));
    let session = session(directory.path());
    session.open(&[path], &AtomicBool::new(false)).unwrap();
    let group = offer_release(&session, 1, release);
    // What the window can offer: the release id has a value, so it is no choice.
    let fields: Vec<&str> = IDENTITY_AND_LABEL
        .iter()
        .copied()
        .filter(|field| *field != "musicbrainz_release_id")
        .collect();
    session
        .candidate(&request(&session, &group, &fields, true))
        .unwrap();
    let plan = session.document("plan").unwrap();
    assert_eq!(plan["canApply"], true, "{plan}");
    assert!(planned(&session)[0].contains(&"musicbrainz_recording_id".to_string()), "{plan}");
}

/// A release of two discs of one track each, as the joined fixture is.
fn two_disc_release() -> Value {
    let tracks: Vec<Value> = (1..=2u32)
        .map(|disc| {
            json!({"disc":disc,"number":1,"title":format!("Disc {disc}"),"duration_ms":1000,"credits":[],
                "recording_id":format!("00000000-0000-0000-0000-0000000003{disc:02}"),
                "track_id":format!("00000000-0000-0000-0000-0000000004{disc:02}")})
        })
        .collect();
    json!({"provider":"musicbrainz","id":"00000000-0000-0000-0000-000000000005","title":"A record","credits":[],
        "date":"","genres":[],"label":"","catalog_number":"","catalog_numbers":[],"country":"","barcode":"",
        "discs":2,"media_titles":[],"release_group_id":"00000000-0000-0000-0000-000000000006","url":"","tracks":tracks})
}

/// Joins the two-disc fixture and saves the join.
fn joined_album(directory: &std::path::Path) -> (Session, String) {
    let music = directory.join("music");
    super::tests::two_discs(&music);
    let session = session(directory);
    let cancel = AtomicBool::new(false);
    session.open(&[music], &cancel).unwrap();
    session.group_plan(&super::tests::joining(&session), &cancel).unwrap();
    let plan = session.document("plan").unwrap();
    session.apply_plan(plan["id"].as_str().unwrap()).unwrap();
    session.save(&cancel).unwrap();
    let mut groups = std::collections::BTreeSet::new();
    regroup(&session, |row| { groups.insert(row.group.clone()); });
    assert_eq!(groups.len(), 1, "{groups:?}");
    let group = groups.into_iter().next().unwrap();
    assert!(group.starts_with("local:"), "{group}");
    (session, group)
}

#[test]
fn filling_a_joined_album_keeps_its_files_in_it() {
    let directory = tempfile::tempdir().unwrap();
    let (session, joined) = joined_album(directory.path());
    let group = offer_each(&session, two_disc_release(), |row| usize::from(row.path.contains("Bonus")));
    let ids = ["musicbrainz_release_id", "musicbrainz_release_group_id", "musicbrainz_recording_id", "musicbrainz_track_id"];
    session.candidate(&request(&session, &group, &ids, true)).unwrap();
    let plan = session.document("plan").unwrap();
    assert_eq!(plan["canApply"], true, "{plan}");
    session.apply_plan(plan["id"].as_str().unwrap()).unwrap();
    session.save(&AtomicBool::new(false)).unwrap();
    regroup(&session, |row| {
        assert_eq!(row.status, "saved", "{}", row.error);
        assert_eq!(row.group, joined, "{} left the joined album", row.path);
        let said = chilpa_tags::edit::snapshot(std::path::Path::new(&row.path)).unwrap();
        assert_eq!(said.musicbrainz_release_id.as_deref(), Some("00000000-0000-0000-0000-000000000005"));
    });
}

#[test]
fn a_pending_join_is_kept_and_a_release_match_waits_for_its_save() {
    let directory = tempfile::tempdir().unwrap();
    let music = directory.path().join("music");
    super::tests::two_discs(&music);
    let session = session(directory.path());
    let cancel = AtomicBool::new(false);
    session.open(&[music], &cancel).unwrap();
    session.group_plan(&super::tests::joining(&session), &cancel).unwrap();
    let plan = session.document("plan").unwrap();
    session.apply_plan(plan["id"].as_str().unwrap()).unwrap();
    // A field written by hand keeps the file in the album being joined.
    session
        .patch(&super::fields::Patch { field: "album_artist".into(), operation: "set".into(), value: json!("Artist B"), group_key: None })
        .unwrap();
    regroup(&session, |row| assert!(row.membership.is_some(), "{} left the pending join", row.path));
    // A release match waits until the join is saved.
    regroup(&session, |row| row.selected = row.path.contains("Original"));
    let group = offer_each(&session, two_disc_release(), |_| 0);
    let refused = session
        .candidate(&request(&session, &group, &["musicbrainz_recording_id"], true))
        .unwrap_err();
    assert!(refused.contains("Save the pending album grouping"), "{refused}");
}

pub(super) const R1: &str = "00000000-0000-0000-0000-0000000000c1";
pub(super) const R2: &str = "00000000-0000-0000-0000-0000000000c2";

/// One disc of `count` tracks of release `id`, every track with ids of
/// its own release.
pub(super) fn numbered_release(id: &str, count: u32) -> Value {
    let tag = &id[id.len() - 2..];
    let tracks: Vec<Value> = (1..=count)
        .map(|number| {
            json!({"disc":1,"number":number,"title":format!("Part {number}"),"duration_ms":1000,"credits":[],
                "recording_id":format!("00000000-0000-0000-00{tag}-0000000001{number:02}"),
                "track_id":format!("00000000-0000-0000-00{tag}-0000000002{number:02}")})
        })
        .collect();
    json!({"provider":"musicbrainz","id":id,"title":"A record","credits":[],"date":"","genres":[],"label":"A label",
        "catalog_number":"","catalog_numbers":[],"country":"","barcode":"","discs":1,"media_titles":[],
        "release_group_id":format!("00000000-0000-0000-00{tag}-000000000002"),"url":"","tracks":tracks})
}

pub(super) fn number_of(row: &Row) -> usize {
    row.effective["track_number"].as_u64().unwrap_or(0) as usize
}

/// Asks for `release` on the selected files, each mapped by its number,
/// filling empty fields only, and returns the plan.
pub(super) fn fill_by_number(session: &Session, release: Value) -> Value {
    let group = offer_each(session, release, |row| number_of(row) - 1);
    session
        .candidate(&request(session, &group, &IDENTITY_AND_LABEL, true))
        .unwrap();
    session.document("plan").unwrap()
}

#[test]
fn a_release_saved_on_part_of_an_album_keeps_another_out_of_the_rest() {
    let directory = tempfile::tempdir().unwrap();
    let paths: Vec<_> = (1..=12)
        .map(|number| record(directory.path(), &format!("t{number}"), number, None, None))
        .collect();
    let session = session(directory.path());
    session.open(&paths, &AtomicBool::new(false)).unwrap();
    regroup(&session, |row| row.selected = number_of(row) <= 10);
    let plan = fill_by_number(&session, numbered_release(R1, 10));
    assert_eq!(plan["canApply"], true, "{plan}");
    session.apply_plan(plan["id"].as_str().unwrap()).unwrap();
    session.save(&AtomicBool::new(false)).unwrap();
    // The other two are a group of their own now.
    regroup(&session, |row| row.selected = number_of(row) > 10);
    let plan = fill_by_number(&session, numbered_release(R2, 12));
    assert_eq!(plan["canApply"], false, "{plan}");
    assert!(plan["error"].as_str().unwrap().contains(ANOTHER_RELEASE), "{plan}");
    assert!(planned(&session).iter().all(Vec::is_empty), "{:?}", planned(&session));
}

#[test]
fn a_release_the_rest_of_the_library_album_names_keeps_another_out() {
    let directory = tempfile::tempdir().unwrap();
    let music = directory.path().join("music");
    std::fs::create_dir(&music).unwrap();
    let paths: Vec<_> = (1..=12)
        .map(|number| record(&music, &format!("t{number}"), number, None, (number <= 10).then_some(R1)))
        .collect();
    let database = directory.path().join("library.sqlite");
    let library = chilpa_library::Library::open(&database).unwrap();
    chilpa_library::scan::scan_root(&library, &music).unwrap();
    let album = |path: &std::path::PathBuf| -> i64 {
        let id = library.metadata_track_id(path).unwrap().unwrap();
        library.connection().query_row("SELECT album_id FROM tracks WHERE id=?1", [id], |row| row.get(0)).unwrap()
    };
    assert_eq!(album(&paths[0]), album(&paths[11]), "one album in the library");
    drop(album);
    drop(library);
    // Only the two files R1 does not have are opened.
    let session = Session::new(7, database, &directory.path().join("cache")).unwrap();
    session.open(&paths[10..], &AtomicBool::new(false)).unwrap();
    let plan = fill_by_number(&session, numbered_release(R2, 12));
    assert_eq!(plan["canApply"], false, "{plan}");
    assert!(plan["error"].as_str().unwrap().contains(ANOTHER_RELEASE), "{plan}");
}

#[test]
fn a_plan_that_fills_nothing_says_why() {
    // A file that says it is 1/3 against track 2 of 5.
    let directory = tempfile::tempdir().unwrap();
    let path = record(directory.path(), "one", 1, Some(3), None);
    let session = session(directory.path());
    session.open(&[path], &AtomicBool::new(false)).unwrap();
    let group = offer(&session, 1);
    session
        .candidate(&request(&session, &group, &IDENTITY_AND_LABEL, true))
        .unwrap();
    let plan = session.document("plan").unwrap();
    assert_eq!(plan["canApply"], false, "{plan}");
    assert!(!plan["error"].as_str().unwrap().is_empty(), "{plan}");
    let page = session.page("plan", 0, 100, 1).unwrap();
    assert!(!page["items"][0]["error"].as_str().unwrap_or_default().is_empty(), "the file says nothing of why: {page}");
    // A file that already holds what is asked for.
    let directory = tempfile::tempdir().unwrap();
    let path = record(directory.path(), "two", 2, None, None);
    let session = super::tests::session(directory.path());
    session.open(&[path], &AtomicBool::new(false)).unwrap();
    let group = offer(&session, 1);
    session.candidate(&request(&session, &group, &["title"], true)).unwrap();
    let plan = session.document("plan").unwrap();
    assert_eq!(plan["canApply"], false, "{plan}");
    assert!(!plan["error"].as_str().unwrap().is_empty(), "{plan}");
}

#[test]
fn a_save_cancelled_before_writing_leaves_no_grouping_pending() {
    let directory = tempfile::tempdir().unwrap();
    let (session, _) = joined_album(directory.path());
    session
        .patch(&super::fields::Patch { field: "album_artist".into(), operation: "set".into(), value: json!("Artist B"), group_key: None })
        .unwrap();
    let entry = session.manifest.next(0).unwrap().unwrap();
    let mut row = Row::read(&entry).unwrap();
    assert!(row.membership.is_none());
    super::files::save(&mut row, &session.manifest, &AtomicBool::new(true)).unwrap();
    assert!(!row.file_written);
    assert!(row.membership.is_none(), "a save that wrote nothing left an album grouping pending");
}

#[test]
fn undoing_a_release_patch_waits_for_the_pending_join() {
    let directory = tempfile::tempdir().unwrap();
    let music = directory.path().join("music");
    let paths = super::tests::two_discs(&music);
    // The original disc says R2, the bonus disc R1.
    for (path, release) in paths.iter().zip([R2, R1]) {
        let mut changes = FileChanges::none(path.clone());
        changes.musicbrainz_release_id = Change::Set(release.into());
        edit::stage(&[changes], Options::default(), &mut |_, _| {}).unwrap().commit().unwrap();
    }
    let session = session(directory.path());
    let cancel = AtomicBool::new(false);
    session.open(&[music], &cancel).unwrap();
    // The original takes R1 by hand, and joins the bonus disc.
    let release = |operation: &str, value: Value| super::fields::Patch {
        field: "musicbrainz_release_id".into(), operation: operation.into(), value, group_key: None };
    regroup(&session, |row| row.selected = row.path.contains("Original"));
    session.patch(&release("set", json!(R1))).unwrap();
    regroup(&session, |row| row.selected = true);
    session.group_plan(&super::tests::joining(&session), &cancel).unwrap();
    let plan = session.document("plan").unwrap();
    assert_eq!(plan["canApply"], true, "{plan}");
    session.apply_plan(plan["id"].as_str().unwrap()).unwrap();
    // Undoing the hand patch would leave R2 in the joined album.
    regroup(&session, |row| row.selected = row.path.contains("Original"));
    let refused = session.patch(&release("keep", Value::Null)).unwrap_err();
    assert!(refused.contains("Save the pending album grouping"), "{refused}");
}

/// A file of the record numbered `track`, with `album` as its title or none.
fn titled(directory: &std::path::Path, name: &str, track: u32, album: Option<&str>) -> std::path::PathBuf {
    let path = mp3(directory, name, "Artist A");
    let mut changes = FileChanges::none(path.clone());
    changes.track_number = Change::Set(track);
    changes.album = album.map_or(Change::Clear, |album| Change::Set(album.into()));
    edit::stage(&[changes], Options::default(), &mut |_, _| {}).unwrap().commit().unwrap();
    path
}

/// `music` scanned into a library beside it, and a session on that library.
pub(super) fn library_session(directory: &std::path::Path, music: &std::path::Path) -> Session {
    let database = directory.join("library.sqlite");
    let library = chilpa_library::Library::open(&database).unwrap();
    chilpa_library::scan::scan_root(&library, music).unwrap();
    drop(library);
    Session::new(7, database, &directory.join("cache")).unwrap()
}

/// The rule: a release is judged against what the library will put in one
/// album with the file after saving, not against the batch group or the
/// folder. These twelve files carry no album title, so the library keeps
/// them out of any album: once t1..t10 are saved with R1, t11 and t12 share
/// no album with them and R2 may fill those two. Before that save, an offer
/// of R2 that names t1..t10 holds them in its own scope, and their pending
/// R1 refuses it whole. With an album title the twelve are one album, and
/// `a_release_the_rest_of_the_library_album_names_keeps_another_out` covers it.
#[test]
fn the_scope_is_what_the_library_puts_in_one_album_after_saving() {
    let directory = tempfile::tempdir().unwrap();
    let music = directory.path().join("music");
    std::fs::create_dir(&music).unwrap();
    let paths: Vec<_> = (1..=12).map(|number| titled(&music, &format!("t{number}"), number, None)).collect();
    let database = directory.path().join("library.sqlite");
    let session = library_session(directory.path(), &music);
    session.open(&paths, &AtomicBool::new(false)).unwrap();
    regroup(&session, |row| row.selected = number_of(row) <= 10);
    let plan = fill_by_number(&session, numbered_release(R1, 10));
    assert_eq!(plan["canApply"], true, "{plan}");
    session.apply_plan(plan["id"].as_str().unwrap()).unwrap();

    // Before any save: R2 offered to the twelve while t1..t10 hold R1 pending.
    regroup(&session, |row| row.selected = true);
    let plan = fill_by_number(&session, numbered_release(R2, 12));
    assert_eq!(plan["canApply"], false, "{plan}");
    let error = plan["error"].as_str().unwrap();
    assert!(error.contains(ANOTHER_RELEASE), "{plan}");
    assert!((1..=10).any(|number| error.contains(&format!("t{number}.mp3"))), "the message names the file: {error}");
    assert!(planned(&session).iter().all(Vec::is_empty), "{:?}", planned(&session));

    // The album the library gives a file, if any.
    let album = |path: &std::path::PathBuf| -> Option<i64> {
        let library = chilpa_library::Library::open_read_only(&database).unwrap();
        let id = library.metadata_track_id(path).unwrap().unwrap();
        library.connection().query_row("SELECT album_id FROM tracks WHERE id=?1", [id], |row| row.get(0)).unwrap()
    };
    let shares = |one: &std::path::PathBuf, other: &std::path::PathBuf| album(one).is_some() && album(one) == album(other);
    let one_album = |files: &[std::path::PathBuf]| files.iter().map(|path| album(path)).collect::<std::collections::BTreeSet<_>>().len() == 1;

    // R1 saved: t1..t10 are R1's album, and t11 and t12 are not in it.
    session.save(&AtomicBool::new(false)).unwrap();
    assert!(one_album(&paths[..10]), "t1..t10 are one album or none");
    assert!(paths[10..].iter().all(|loose| paths[..10].iter().all(|kept| !shares(loose, kept))), "t11 and t12 are outside R1's album");

    // t11 and t12 receive R2 and end up in an album of their own.
    regroup(&session, |row| row.selected = number_of(row) > 10);
    let plan = fill_by_number(&session, numbered_release(R2, 12));
    assert_eq!(plan["canApply"], true, "{plan}");
    session.apply_plan(plan["id"].as_str().unwrap()).unwrap();
    session.save(&AtomicBool::new(false)).unwrap();
    assert!(one_album(&paths[..10]), "t1..t10 stay one album or none");
    assert!(one_album(&paths[10..]), "t11 and t12 are one album or none");
    assert!(paths[10..].iter().all(|loose| paths[..10].iter().all(|kept| !shares(loose, kept))), "t11 and t12 stay outside R1's album");

    // No file of R1's album received anything from R2.
    for (number, path) in paths.iter().enumerate().map(|(index, path)| (index + 1, path)) {
        let said = chilpa_tags::edit::snapshot(path).unwrap();
        let release = said.musicbrainz_release_id.as_deref().unwrap_or_default().to_ascii_lowercase();
        let ids = [&said.musicbrainz_release_group_id, &said.musicbrainz_recording_id, &said.musicbrainz_track_id];
        if number <= 10 {
            assert_eq!(release, R1, "t{number}");
            assert!(ids.iter().all(|id| !id.as_deref().unwrap_or_default().contains("-00c2-")), "t{number}: {ids:?}");
        } else {
            assert_eq!(release, R2, "t{number}");
        }
    }
}

#[test]
fn a_pending_title_and_release_of_another_group_count() {
    let directory = tempfile::tempdir().unwrap();
    let paths = [
        titled(directory.path(), "b1", 1, Some("Abbey Road")),
        titled(directory.path(), "b2", 2, Some("Abbey Road")),
        titled(directory.path(), "c3", 3, Some("Something else")),
    ];
    let session = session(directory.path());
    session.open(&paths, &AtomicBool::new(false)).unwrap();
    // The third file takes the title and R1 by hand, and is not saved.
    select_only(&session, "c3");
    for (field, value) in [("album", "Abbey Road"), ("musicbrainz_release_id", R1)] {
        session
            .patch(&super::fields::Patch { field: field.into(), operation: "set".into(), value: json!(value), group_key: None })
            .unwrap();
    }
    regroup(&session, |row| row.selected = !row.path.ends_with("c3.mp3"));
    let plan = fill_by_number(&session, numbered_release(R2, 3));
    assert_eq!(plan["canApply"], false, "{plan}");
    assert!(plan["error"].as_str().unwrap().contains(ANOTHER_RELEASE), "{plan}");
    assert!(planned(&session).iter().all(Vec::is_empty), "{:?}", planned(&session));
}

/// Four files of one album in the library; the session opens the last.
pub(super) fn one_of_four(directory: &std::path::Path) -> Session {
    let music = directory.join("music");
    std::fs::create_dir(&music).unwrap();
    let paths: Vec<_> = (1..=4).map(|number| record(&music, &format!("t{number}"), number, None, None)).collect();
    let session = library_session(directory, &music);
    session.open(&paths[3..], &AtomicBool::new(false)).unwrap();
    session
}

#[test]
fn over_the_cap_the_plan_is_refused() {
    let directory = tempfile::tempdir().unwrap();
    let session = one_of_four(directory.path());
    // Three files outside the session: one more than it reads.
    session.scope_cap.set(2);
    let plan = fill_by_number(&session, numbered_release(R1, 4));
    assert_eq!(plan["canApply"], false, "{plan}");
    assert!(!plan["error"].as_str().unwrap().is_empty(), "{plan}");
    assert!(planned(&session).iter().all(Vec::is_empty), "{:?}", planned(&session));
}

#[test]
fn the_scope_read_stops_on_cancel() {
    let directory = tempfile::tempdir().unwrap();
    let session = one_of_four(directory.path());
    let group = offer_each(&session, numbered_release(R1, 4), |row| number_of(row) - 1);
    let request = request(&session, &group, &IDENTITY_AND_LABEL, true);
    let result = session.candidate_with(&request, &AtomicBool::new(true));
    assert!(result.is_err(), "a cancelled read decides nothing");
    assert_eq!(session.scope_reads.get(), 0);
    assert!(session.document("plan").unwrap().is_null(), "no plan is made");
}

#[test]
fn the_scope_is_read_once_per_session() {
    let directory = tempfile::tempdir().unwrap();
    let session = one_of_four(directory.path());
    let plan = fill_by_number(&session, numbered_release(R1, 4));
    assert_eq!(plan["canApply"], true, "{plan}");
    assert_eq!(session.scope_reads.get(), 3, "the three files outside the session");
    let plan = fill_by_number(&session, numbered_release(R1, 4));
    assert_eq!(plan["canApply"], true, "{plan}");
    assert_eq!(session.scope_reads.get(), 3, "read once per session");
}

#[test]
fn choosing_a_candidate_without_fields_shows_no_error() {
    let directory = tempfile::tempdir().unwrap();
    let path = record(directory.path(), "one", 2, None, None);
    let session = session(directory.path());
    session.open(&[path], &AtomicBool::new(false)).unwrap();
    let group = offer(&session, 1);
    for fill_empty_only in [true, false] {
        session.candidate(&request(&session, &group, &[], fill_empty_only)).unwrap();
        let plan = session.document("plan").unwrap();
        assert_eq!(plan["error"], "", "{fill_empty_only}: {plan}");
        assert_eq!(plan["canApply"], false, "{plan}");
        assert!(!plan["fieldChoices"].as_array().unwrap().is_empty(), "the fields are offered: {plan}");
    }
}

#[test]
fn a_held_field_is_not_written_even_marked_by_hand() {
    let directory = tempfile::tempdir().unwrap();
    let path = record(directory.path(), "one", 2, None, None);
    let mut changes = FileChanges::none(path.clone());
    changes.label = Change::Set("EMI".into());
    edit::stage(&[changes], Options::default(), &mut |_, _| {}).unwrap().commit().unwrap();
    let session = session(directory.path());
    session.open(&[path], &AtomicBool::new(false)).unwrap();
    let group = offer(&session, 1);
    session
        .candidate(&request(&session, &group, &["label", "musicbrainz_recording_id"], true))
        .unwrap();
    let written = planned(&session).first().cloned().unwrap_or_default();
    assert!(!written.contains(&"label".to_string()), "{written:?}");
    assert!(written.contains(&"musicbrainz_recording_id".to_string()), "{written:?}");
}

/// What a plan writes, filling empty fields only, is what one decision
/// over the session's files allows. Returns how many fields it writes.
fn inside_the_decision(session: &Session, release: &Value) -> usize {
    let release: chilpa_meta::beets::Release = serde_json::from_value(release.clone()).unwrap();
    let body: Value = serde_json::from_str(&session.manifest.document("candidate", "fixture").unwrap().unwrap()).unwrap();
    let pairs: std::collections::HashMap<i64, usize> = body["candidate"]["mappings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|mapping| (mapping["track"].as_i64().unwrap(), mapping["index"].as_u64().unwrap() as usize))
        .collect();
    let (mut ids, mut scope) = (Vec::new(), Vec::new());
    let mut after = 0;
    while let Some(entry) = session.manifest.next(after).unwrap() {
        after = entry.id;
        let row = Row::read(&entry).unwrap();
        ids.push(entry.id);
        scope.push(super::candidate::member(&row.proposed(), pairs.get(&entry.id).copied().filter(|at| *at < release.tracks.len())));
    }
    let decision = chilpa_meta::identity::decide(scope, &chilpa_meta::identity::Offer::from(&release));
    let mut written = 0;
    let mut after = 0;
    while let Some((id, body)) = session.manifest.next_plan_entry(after).unwrap() {
        after = id;
        let at = ids.iter().position(|other| *other == id).unwrap();
        let row: Value = serde_json::from_str(&body).unwrap();
        for patch in row["patches"].as_array().unwrap() {
            let field = patch["field"].as_str().unwrap();
            assert!(decision.allows(at, field), "{field} of file {at} is written and not allowed");
            written += 1;
        }
    }
    written
}

#[test]
fn batch_and_editor_stay_inside_one_decision() {
    let fields = [
        &IDENTITY_AND_LABEL[..],
        &["title", "artist_credit", "artists", "composers", "work", "disc_subtitle", "musicbrainz_artist_ids",
            "musicbrainz_album_artist_ids", "album", "album_artist", "album_artists", "date", "genres", "catalog_number"],
    ]
    .concat();
    let release = five_tracks();
    let capitals = release["id"].as_str().unwrap().to_uppercase();
    // Two or three files numbered 1 to 3, as each scenario has them.
    let scenarios: [(&str, &[(u32, Option<u32>, Option<&str>)], bool); 6] = [
        ("agrees", &[(1, None, None), (2, None, None)], true),
        ("another release", &[(1, None, None), (2, None, Some(OTHER_RELEASE))], false),
        ("another track", &[(1, Some(3), None), (2, Some(3), None)], false),
        ("a held label", &[(1, None, None), (2, None, None)], true),
        ("a file without a pair", &[(1, None, None), (2, None, None), (6, None, None)], true),
        ("its release in capitals", &[(1, None, Some(&capitals)), (2, None, None)], true),
    ];
    for (name, files, fills) in scenarios {
        let directory = tempfile::tempdir().unwrap();
        let paths: Vec<_> = files
            .iter()
            .map(|(track, total, named)| record(directory.path(), &format!("t{track}"), *track, *total, *named))
            .collect();
        if name == "a held label" {
            let mut changes = FileChanges::none(paths[0].clone());
            changes.label = Change::Set("EMI".into());
            edit::stage(&[changes], Options::default(), &mut |_, _| {}).unwrap().commit().unwrap();
        }
        let session = session(directory.path());
        session.open(&paths, &AtomicBool::new(false)).unwrap();
        let group = offer_each(&session, release.clone(), |row| number_of(row) - 1);
        session.candidate(&request(&session, &group, &fields, true)).unwrap();
        assert_eq!(inside_the_decision(&session, &release) > 0, fills, "{name}: {}", session.document("plan").unwrap());
    }
}

/// A set of `discs` discs of `count` tracks each of release `id`, every
/// track with ids of its own.
pub(super) fn set_release(id: &str, discs: u32, count: u32) -> Value {
    let tag = &id[id.len() - 2..];
    let tracks: Vec<Value> = (1..=discs)
        .flat_map(|disc| {
            (1..=count).map(move |number| {
                json!({"disc":disc,"number":number,"title":format!("Part {disc}-{number}"),"duration_ms":1000,"credits":[],
                    "recording_id":format!("00000000-0000-0000-00{tag}-00000000{disc:02}{number:02}"),
                    "track_id":format!("00000000-0000-0000-00{tag}-00000001{disc:02}{number:02}")})
            })
        })
        .collect();
    json!({"provider":"musicbrainz","id":id,"title":"A record","credits":[],"date":"","genres":[],"label":"A label",
        "catalog_number":"","catalog_numbers":[],"country":"","barcode":"","discs":discs,"media_titles":[],
        "release_group_id":format!("00000000-0000-0000-00{tag}-000000000002"),"url":"","tracks":tracks})
}

/// What the judge lets agree, filling empty fields only, the batch does
/// not ask for again: a set numbered straight through, a release group
/// merged into another with the same release, and a total of the whole
/// set. The window offers no field the file holds.
#[test]
fn what_the_judge_lets_agree_is_not_required_again() {
    const MERGED: &str = "00000000-0000-0000-00c1-0000000000ff";
    // (case, disc, number, track total, release group the file holds, track of the set)
    let cases: [(&str, u32, u32, Option<u32>, Option<&str>, usize); 3] = [
        ("numbered straight through", 2, 13, None, None, 12),
        ("a merged release group", 1, 1, None, Some(MERGED), 0),
        ("the total of the set", 2, 1, Some(24), None, 12),
    ];
    for (case, disc, number, total, group, index) in cases {
        let directory = tempfile::tempdir().unwrap();
        let path = record(directory.path(), "one", number, total, Some(R1));
        let mut changes = FileChanges::none(path.clone());
        changes.disc_number = Change::Set(disc);
        if let Some(group) = group {
            changes.musicbrainz_release_group_id = Change::Set(group.into());
        }
        edit::stage(&[changes], Options::default(), &mut |_, _| {}).unwrap().commit().unwrap();
        let session = session(directory.path());
        session.open(&[path], &AtomicBool::new(false)).unwrap();
        let group_key = offer_each(&session, set_release(R1, 2, 12), |_| index);
        let held = ["musicbrainz_release_id", "disc_number", "track_number"]
            .into_iter()
            .chain(total.map(|_| "track_total"))
            .chain(group.map(|_| "musicbrainz_release_group_id"))
            .collect::<Vec<_>>();
        let fields: Vec<&str> = IDENTITY_AND_LABEL.iter().copied().filter(|field| !held.contains(field)).collect();
        session.candidate(&request(&session, &group_key, &fields, true)).unwrap();
        let plan = session.document("plan").unwrap();
        assert_eq!(plan["canApply"], true, "{case}: {plan}");
        assert!(planned(&session)[0].contains(&"musicbrainz_recording_id".to_string()), "{case}: {plan}");
    }
}

/// Fills a file numbered `track`, holding no release, with `release`'s
/// track at `index`, asking for `fields` and filling empty fields only.
fn fill_one(track: u32, index: usize, release: Value, fields: &[&str]) -> Value {
    let directory = tempfile::tempdir().unwrap();
    let path = record(directory.path(), "one", track, None, None);
    let session = session(directory.path());
    session.open(&[path], &AtomicBool::new(false)).unwrap();
    let group = offer_release(&session, index, release);
    session.candidate(&request(&session, &group, fields, true)).unwrap();
    session.document("plan").unwrap()
}

/// The release written without the recording would leave the file's
/// identity half written.
#[test]
fn a_release_left_without_its_recording_is_refused() {
    let fields: Vec<&str> = IDENTITY_AND_LABEL.into_iter().filter(|field| *field != "musicbrainz_recording_id").collect();
    let plan = fill_one(2, 1, five_tracks(), &fields);
    assert_eq!(plan["canApply"], false, "{plan}");
    assert!(plan["error"].as_str().unwrap().contains("Select the required release identity fields together"), "{plan}");
}

#[test]
fn a_candidate_with_two_tracks_in_one_place_is_refused() {
    let mut release = five_tracks();
    release["tracks"][2]["number"] = json!(2);
    let plan = fill_one(1, 0, release, &IDENTITY_AND_LABEL);
    assert_eq!(plan["canApply"], false, "{plan}");
    assert!(plan["error"].as_str().unwrap().contains("inconsistent disc or track positions"), "{plan}");
}

/// An id the candidate leaves empty is no identity to write: it is said,
/// not dropped.
#[test]
fn a_candidate_without_a_recording_id_is_refused() {
    let mut release = five_tracks();
    release["tracks"][1]["recording_id"] = json!("");
    let plan = fill_one(2, 1, release, &IDENTITY_AND_LABEL);
    assert_eq!(plan["canApply"], false, "{plan}");
    assert!(plan["error"].as_str().unwrap().contains("complete release identity"), "{plan}");
}
