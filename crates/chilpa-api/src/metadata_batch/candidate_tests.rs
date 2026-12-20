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

/// One disc of five tracks with a complete identity.
fn five_tracks() -> Value {
    let tracks: Vec<Value> = (1..=5u32)
        .map(|number| {
            json!({"disc":1,"number":number,"title":format!("Part {number}"),"duration_ms":1000,"credits":[],
                "recording_id":format!("00000000-0000-0000-0000-0000000001{number:02}"),
                "track_id":format!("00000000-0000-0000-0000-0000000002{number:02}")})
        })
        .collect();
    json!({"provider":"musicbrainz","id":"00000000-0000-0000-0000-000000000001","title":"A record","credits":[],
        "date":"","genres":[],"label":"A label","catalog_number":"","catalog_numbers":[],"country":"","barcode":"",
        "discs":1,"media_titles":[],"release_group_id":"00000000-0000-0000-0000-000000000002","url":"","tracks":tracks})
}

/// Saves a lookup that maps every open file to the candidate track at
/// `index`, and returns the group key a request names.
fn offer(session: &Session, index: usize) -> String {
    let mut evidence = Map::new();
    let mut mappings = Vec::new();
    let mut group = String::new();
    let mut after = 0;
    while let Some(entry) = session.manifest.next(after).unwrap() {
        after = entry.id;
        let row = Row::read(&entry).unwrap();
        evidence.insert(
            entry.id.to_string(),
            json!(super::lookup::evidence(&row).unwrap()),
        );
        mappings.push(json!({"track":entry.id,"index":index,"composers":[],"work":""}));
        group = entry.group.clone();
    }
    let candidate = json!({"score":95,"release":five_tracks(),"mappings":mappings});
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
