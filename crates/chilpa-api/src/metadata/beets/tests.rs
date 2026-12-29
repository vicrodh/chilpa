use super::*;
use super::super::draft::testing::plain;
use super::super::worker::Done;

fn candidate() -> Candidate {
    let id = "3d3207f9-c4c2-425c-a364-f359b4320805";
    Candidate { score:93, whole:80, discs:vec![1], format:"CD".into(), release:engine::Release { provider:engine::Source::MusicBrainz,
        id:id.into(), title:"Found album".into(), credits:vec![], date:"2001".into(), genres:vec!["Jazz".into()],
        label:String::new(), catalog_number:String::new(), catalog_numbers:vec![], country:String::new(), barcode:String::new(),
        discs:1, media_titles:vec![], release_group_id:id.into(), url:String::new(), tracks:(1..=2).map(|number| engine::ReleaseTrack {
            disc:1, number, title:format!("Found {number}"), duration_ms:1000, credits:vec![], recording_id:id.into(), track_id:id.into(),
        }).collect() }, mappings:vec![engine::Mapping { track:1, index:1, composers:vec!["Writer".into()], work:"Suite".into(), composer_ids:vec![], work_id:String::new() },
            engine::Mapping { track:2, index:0, composers:vec![], work:String::new(), composer_ids:vec![], work_id:String::new() }] }
}

fn ready() -> Editor {
    let candidate = candidate();
    let mut editor = Editor { state:EditorState::Ready, draft:Some(plain()), release:Some(release(&candidate)),
        beets:BeetsState { enabled:true, candidates:vec![candidate], selected:Some(0), ..BeetsState::default() }, ..Editor::default() };
    editor.rebuild_preview(); editor.refresh(); editor
}

fn response() -> Response {
    Response { protocol:engine::PROTOCOL, beets_version:engine::BEETS_VERSION.into(),
        recommendation:"strong".into(), candidates:vec![candidate()], error:None }
}

#[test]
fn proposals_follow_beets_mapping_and_keep_the_real_metadata_source() {
    let editor = ready();
    assert_eq!(editor.view.lookup.engine, "beets");
    assert_eq!(editor.view.lookup.provider, "musicbrainz");
    assert_eq!(editor.view.lookup.matched, 2);
    let changes = &editor.view.lookup.changes;
    assert_eq!(changes.iter().find(|change| change.key == "track:1:title").unwrap().proposed, "Found 2");
    assert_eq!(changes.iter().find(|change| change.key == "track:2:title").unwrap().proposed, "Found 1");
    assert!(changes.iter().any(|change| change.field == "musicbrainz_recording_id"));
    assert!(!changes.iter().any(|change| change.field == "discogs_release_id"));
    assert!(!changes.iter().find(|change| change.field == "genres").unwrap().selected);
    assert!(!editor.draft.as_ref().unwrap().touched, "previewing must not edit the form");
}

#[test]
fn a_song_is_not_proposed_as_its_own_work_and_a_part_proposes_the_whole_work() {
    let mut candidate = candidate();
    candidate.mappings[0].work = "Found 2".into();
    candidate.mappings[1].work = "Suite No. 1, Op. 9: II. Found 1".into();
    let mut editor = Editor { state:EditorState::Ready, draft:Some(plain()), release:Some(release(&candidate)),
        beets:BeetsState { enabled:true, candidates:vec![candidate], selected:Some(0), ..BeetsState::default() }, ..Editor::default() };
    editor.rebuild_preview(); editor.refresh();
    let changes = &editor.view.lookup.changes;
    assert!(!changes.iter().any(|change| change.key == "track:1:work"), "a song's own title is not its work");
    assert_eq!(changes.iter().find(|change| change.key == "track:2:work").unwrap().proposed, "Suite No. 1, Op. 9");
}

#[test]
fn applying_selected_fields_preserves_unselected_tracks_and_curated_genres() {
    let mut api = Chilpa::with_listed(Vec::new(),Vec::new());
    api.metadata = ready();
    let keys: Vec<_> = api.metadata.changes.iter().map(|change| change.key.clone()).collect();
    for key in keys { assert!(api.metadata_choose_change(&key, key == "track:1:title")); }
    assert_eq!(api.metadata_apply(),2);
    let draft = api.metadata.draft.as_ref().unwrap();
    assert_eq!(draft.rows[0].cells[fields::track("title").unwrap()].now,"Found 2");
    assert_eq!(draft.rows[1].cells[fields::track("title").unwrap()].now,"Track 2");
    assert_eq!(draft.album_cell("genres").now,"Rock");
    assert_eq!(draft.album_cell("title").now,"A record");
    assert!(api.metadata_view().dirty);
    assert!(api.metadata_choose_change("album:genres",true));
    api.metadata_apply();
    assert_eq!(api.metadata.draft.as_ref().unwrap().album_cell("genres").now,"Jazz");
}

#[test]
fn cancellation_clears_completed_and_late_response_slots() {
    for before in [true,false] {
        let mut state = BeetsState::default();
        let task = state.task(Request::probe()).unwrap();
        let slot = task.slot.clone();
        assert!(state.task(Request::probe()).is_none(), "one queued or running job per editor");
        if before { slot.finish(Ok(response())); }
        state.cancel();
        if !before { slot.finish(Ok(response())); }
        assert!(slot.take().is_none(), "closed sessions cannot retain metadata responses");
        drop(task);
        assert!(!state.busy());
    }
}

#[test]
fn the_lookup_request_contains_current_metadata_and_duration_without_music_paths() {
    let mut draft = plain();
    draft.set_track(1,"title","Curated title");
    let request = request(&draft,&HashMap::from([(1,123456)]));
    let json = serde_json::to_string(&request).unwrap();
    assert!(!json.contains("/m/A record"));
    assert!(!json.contains("external_id"));
    assert_eq!(request.tracks[0].title,"Curated title");
    assert_eq!(request.tracks[0].duration_ms,123456);
    assert_eq!(request.tracks[1].duration_ms,0);
    assert_eq!(request.media,"","FLAC is no SACD");
}

#[test]
fn dsd_files_ask_for_the_sacd_editions_and_the_record_s_year_and_label_go_along() {
    let mut draft = plain();
    for row in &mut draft.rows { row.track.external_id = row.track.external_id.replace(".flac", ".dsf"); }
    draft.set_album("date","1999-04-01");
    draft.set_album("label","Label");
    let request = request(&draft,&HashMap::new());
    assert_eq!((request.media.as_str(), request.year, request.label.as_str()), ("SACD", 1999, "Label"));
    let json = serde_json::to_string(&request).unwrap();
    assert!(!json.contains(".dsf"), "the files' names stay home");
}

#[test]
fn a_hit_says_which_discs_its_score_speaks_of() {
    let hit = hit(&candidate());
    assert_eq!((hit.score, hit.format.as_str(), hit.discs.as_slice()), (93, "CD", &[1u16][..]));
}

#[test]
fn closing_the_editor_discards_late_proposals_without_touching_the_draft() {
    let mut editor = ready();
    let task = editor.beets.task(Request::probe()).unwrap();
    let slot = task.slot.clone();
    assert!(!editor.draft.as_ref().unwrap().touched);
    editor.forget();
    slot.finish(Ok(response()));
    assert!(slot.take().is_none());
    assert!(editor.draft.is_none());
    assert!(editor.release.is_none());
    assert!(editor.changes.is_empty());
    assert!(editor.beets.candidates.is_empty());
    drop(task);
    assert!(!editor.beets.busy());
}

#[test]
fn saving_the_form_cancels_a_pending_proposal_without_applying_it() {
    let mut api = Chilpa::with_listed(Vec::new(),Vec::new());
    api.metadata = ready();
    api.metadata.mode = super::super::Mode::Sidecar;
    let task = api.metadata.beets.task(Request::probe()).unwrap();
    let slot = task.slot.clone();
    // No manual changes: saving is refused and must not apply the proposal.
    assert!(!api.metadata_save());
    assert!(slot.cancelled.load(Ordering::Acquire));
    assert_eq!(api.metadata.draft.as_ref().unwrap().album_cell("genres").now,"Rock");
    assert!(!api.metadata.draft.as_ref().unwrap().touched);
    assert!(api.metadata.changes.is_empty());
    drop(task);
    assert!(!api.metadata.beets.busy());
}

#[test]
fn disabling_network_cancels_an_active_lookup_but_keeps_form_values() {
    let mut api = Chilpa::with_listed(Vec::new(),Vec::new());
    api.metadata = ready();
    let old_policy = chilpa_core::network::current();
    let previous = api.preference("integrations.offline").unwrap_or_else(|| "false".into());
    api.remember_preference_checked("integrations.offline","false").unwrap();
    let task = api.metadata.beets.task(Request { tracks:vec![engine::Track { id:1, ..Default::default() }], ..Request::default() }).unwrap();
    let slot = task.slot.clone();
    api.remember_preference_checked("integrations.offline","true").unwrap();
    assert!(slot.cancelled.load(Ordering::Acquire));
    assert_eq!(api.metadata.draft.as_ref().unwrap().album_cell("genres").now,"Rock");
    assert!(!api.metadata.draft.as_ref().unwrap().touched);
    drop(task);
    api.remember_preference_checked("integrations.offline",&previous).unwrap();
    chilpa_core::network::configure(old_policy);
}

fn ready_with(candidate: Candidate, fill_empty_only: bool) -> Editor {
    let mut editor = Editor { state:EditorState::Ready, draft:Some(plain()), release:Some(release(&candidate)), fill_empty_only,
        beets:BeetsState { enabled:true, candidates:vec![candidate], selected:Some(0), ..BeetsState::default() }, ..Editor::default() };
    editor.rebuild_preview(); editor
}

#[test]
fn filling_empty_fields_keeps_the_record_identity_whole() {
    const IDENTITY: [&str; 6] = ["musicbrainz_release_id", "musicbrainz_release_group_id", "musicbrainz_recording_id",
        "musicbrainz_track_id", "disc_number", "track_number"];
    // Row 1 is mapped to track 2 while the record says 1.
    let editor = ready_with(candidate(), true);
    assert!(editor.changes.iter().any(|change| change.field == "musicbrainz_recording_id"));
    for change in editor.changes.iter().filter(|change| IDENTITY.contains(&change.field)) {
        assert!(!change.selected, "{} is left out: the record holds another position", change.key);
    }
    let mut straight = candidate();
    straight.mappings[0].index = 0;
    straight.mappings[1].index = 1;
    let editor = ready_with(straight, true);
    assert!(editor.changes.iter().any(|change| change.field == "musicbrainz_recording_id" && change.selected),
        "a record that agrees with the release fills its empty ids");
}

#[test]
fn a_beets_candidate_proposes_composers_and_work_unmarked() {
    let editor = ready_with(candidate(), false);
    for key in ["track:1:composers", "track:1:work"] {
        let change = editor.changes.iter().find(|change| change.key == key).unwrap_or_else(|| panic!("no change {key}"));
        assert!(!change.selected, "{key} is proposed unmarked");
    }
}

/// The candidate with credited tracks, a disc title and a label.
fn credited(straight: bool) -> Candidate {
    let mut candidate = candidate();
    candidate.release.label = "Found label".into();
    candidate.release.media_titles = vec!["Disc one".into()];
    for track in &mut candidate.release.tracks {
        track.credits = vec![engine::Credit { name:"Found artist".into(), id:"11111111-1111-4111-8111-111111111111".into(), join:String::new() }];
    }
    if straight {
        candidate.mappings[0].index = 0;
        candidate.mappings[1].index = 1;
    }
    candidate
}

fn filled(candidate: Candidate, edit: impl FnOnce(&mut super::super::draft::Draft)) -> Editor {
    let mut draft = plain();
    edit(&mut draft);
    let mut editor = Editor { state:EditorState::Ready, draft:Some(draft), release:Some(release(&candidate)), fill_empty_only:true,
        beets:BeetsState { enabled:true, candidates:vec![candidate], selected:Some(0), ..BeetsState::default() }, ..Editor::default() };
    editor.rebuild_preview(); editor
}

fn marked(editor: &Editor, key: &str) -> bool {
    editor.changes.iter().find(|change| change.key == key).unwrap_or_else(|| panic!("no change {key}")).selected
}

#[test]
fn filling_empty_fields_takes_nothing_from_a_track_the_row_contradicts() {
    let track_fields = ["artists", "musicbrainz_artist_ids", "disc_subtitle"];
    let swapped = filled(credited(false), |_| {});
    let straight = filled(credited(true), |_| {});
    for row in [1, 2] {
        for field in track_fields {
            let key = format!("track:{row}:{field}");
            assert!(!marked(&swapped, &key), "{key} comes from another track");
            assert!(marked(&straight, &key), "{key} fills an empty field of its own track");
        }
    }
    assert!(!marked(&swapped, "album:label"), "the record's fields reach the files that say they are other tracks");
    let other = filled(credited(true), |draft| { draft.set_album("musicbrainz_release_id", "c0ffee00-0000-4000-8000-000000000002"); });
    for key in ["album:label", "track:1:artists", "track:2:disc_subtitle"] {
        assert!(!marked(&other, key), "{key} comes from another release");
    }
}

#[test]
fn a_held_id_in_another_case_is_the_same_id() {
    let id = candidate().release.id.to_uppercase();
    // As a file may hold it: the form normalizes what is typed, not what is read.
    let editor = filled(credited(true), |draft| draft.album[fields::album("musicbrainz_release_id").unwrap()].set(id));
    assert!(!editor.changes.iter().any(|change| change.key == "album:musicbrainz_release_id"), "the same id is no change");
    assert!(marked(&editor, "track:1:musicbrainz_recording_id"), "the record names this release");
}

#[test]
fn a_row_that_says_it_is_another_track_takes_nothing_even_by_hand() {
    let mut api = Chilpa::with_listed(Vec::new(),Vec::new());
    // Row 1 is mapped to track 2 while the record says 1.
    api.metadata = ready_with(candidate(), true);
    for key in ["track:1:composers", "track:1:work", "track:1:title", "album:genres"] {
        assert!(api.metadata.changes.iter().any(|change| change.key == key), "no change {key}");
        assert!(!api.metadata_choose_change(key, true), "{key} is not this file's to take");
    }
}

fn loaded(editor: &Editor, release: Result<Release, chilpa_meta::Failure>) -> Done {
    Done::Loaded { session: editor.session, turn: editor.lookup_turn, account_epoch: 0, release }
}

#[test]
fn the_works_and_credits_of_a_candidate_come_from_the_whole_release() {
    let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
    api.metadata = ready();
    api.metadata.completing = true;
    let mut whole = api.metadata.release.clone().unwrap();
    whole.title = "Not taken".into();
    whole.tracks[1].work = "Whole suite".into();
    whole.tracks[1].conductors = vec!["Someone else".into()];
    // The candidate's own id is one for both tracks: their place decides.
    for (at, track) in whole.tracks.iter_mut().enumerate() { track.track_id = format!("t{at}"); }
    let shown = api.metadata.release.as_mut().unwrap();
    for (at, track) in shown.tracks.iter_mut().enumerate() { track.track_id = format!("t{at}"); }
    api.metadata_take(loaded(&api.metadata, Ok(whole)));

    let editor = &api.metadata;
    assert!(!editor.completing);
    assert_eq!(editor.release.as_ref().unwrap().title, "Found album");
    let proposed = |key: &str| editor.changes.iter().filter(|change| change.key == key).map(|change| change.value.clone()).collect::<Vec<_>>();
    assert_eq!(proposed("track:1:work"), ["Whole suite"], "the release's own word, once");
    assert_eq!(proposed("track:1:conductors"), ["Someone else"]);
    assert_eq!(proposed("track:1:composers"), ["Writer"], "what the release does not say stays beets'");
    assert!(!marked(editor, "track:1:conductors"));
}

#[test]
fn a_candidate_stays_when_the_rest_of_it_does_not_come() {
    let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
    api.metadata = ready();
    api.metadata.completing = true;
    let before = api.metadata.changes.len();
    api.metadata_take(loaded(&api.metadata, Err(chilpa_meta::Failure::BadId)));
    assert!(!api.metadata.completing && api.metadata.release.is_some());
    assert_eq!(api.metadata.changes.len(), before);
    assert!(api.metadata.error.is_empty() && !api.metadata.notice.is_empty());
}

#[test]
fn every_work_and_credit_is_marked_at_once_and_nothing_else_is() {
    let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
    api.metadata = ready();
    assert_eq!(api.metadata_mark_classical(), 2);
    let editor = &api.metadata;
    assert!(marked(editor, "track:1:composers") && marked(editor, "track:1:work"));
    assert!(!marked(editor, "album:genres"));
    assert_eq!(editor.view.lookup.changes.iter().filter(|change| change.classical).count(), 2);
    assert!(!editor.draft.as_ref().unwrap().touched, "marking is not applying");
    // Read again, as after an edit, they are still marked.
    api.metadata.rebuild_preview();
    assert!(marked(&api.metadata, "track:1:work"));
    assert_eq!(api.metadata_mark_classical(), 0);
}
