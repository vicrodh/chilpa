use super::*;
use crate::library_sources::{SourceIndex, Stars};
use std::sync::{atomic::{AtomicUsize, Ordering}, Mutex};

const RECORDING: &str = "00000000-0000-4000-8000-000000000001";
const WORK: &str = "00000000-0000-4000-8000-000000000002";
const ISRC: &str = "USABC1200001";

struct Fixture {
    calls: AtomicUsize,
    replies: Mutex<std::collections::VecDeque<Value>>,
}
impl Fixture {
    fn new(replies: Vec<Value>) -> Self { Self { calls: AtomicUsize::new(0), replies: Mutex::new(replies.into()) } }
}
impl Http for Fixture {
    fn get(&self, _: &str, _: &str, timeout: Duration, bytes: usize) -> Result<Reply, String> {
        assert_eq!(timeout, Duration::from_secs(6));
        assert_eq!(bytes, 4 * 1024 * 1024);
        self.calls.fetch_add(1, Ordering::Relaxed);
        Ok(Reply { status: 200, headers: Default::default(),
            body: serde_json::to_vec(&self.replies.lock().unwrap().pop_front().unwrap_or(json!({"recordings":[]}))).unwrap() })
    }
}

fn answers() -> Vec<Value> {
    vec![
        json!({"recordings":[{"id":RECORDING}]}),
        json!({"relations":[{"type":"performance","work":{"id":WORK}}]}),
        json!({"relations":[{"type":"composer","artist":{"name":"Composer"}}]}),
    ]
}

fn track(catalog: &Catalog, reference: &str, isrc: &str, composers: &[&str]) -> i64 {
    let mut inner = catalog.lock();
    let id = inner.store.track_id(&format!("plugin:fixture:{reference}"));
    let row = inner.store.tracks.get_mut(&id).unwrap();
    row.plugin = "fixture".into();
    row.title = reference.into();
    row.playable = true;
    row.metadata = json!({"kind":"track","ref":reference,"isrc":isrc,"composers":composers});
    id
}

fn pending(catalog: &Catalog) -> Vec<(String, String)> {
    pending_at(catalog, super::super::now())
}

fn pending_at(catalog: &Catalog, now: u64) -> Vec<(String, String)> {
    let inner = catalog.lock();
    inner.composers.pending(&inner.store, now)
}

#[test]
fn opt_out_hidden_windows_and_empty_queues_start_no_worker_or_io() {
    let mut app = crate::Chilpa::new();
    let catalog = app.catalog.clone();
    track(&catalog, "track:1", ISRC, &[]);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("composers.json");
    let http = Fixture::new(vec![]);
    let requested = [("fixture".into(), ISRC.into())];
    catalog.advance_composers();
    assert!(!catalog.lock().composers.running);
    assert!(pending(&catalog).is_empty());
    catalog.composer_pass(&requested, &http, &path, false);
    assert_eq!(http.calls.load(Ordering::Relaxed), 0);
    assert!(!path.exists());
    catalog.composer_source("fixture", true);
    app.set_window_state(false, false);
    catalog.advance_composers();
    catalog.composer_pass(&requested, &http, &path, false);
    assert!(!catalog.lock().composers.running);
    assert_eq!(http.calls.load(Ordering::Relaxed), 0);
    assert!(!path.exists());
    app.set_window_state(true, true);
    catalog.lock().store.tracks.retain(|_, _| false);
    for _ in 0..100 { catalog.advance_composers(); }
    assert!(!catalog.lock().composers.running);
}

#[test]
fn a_pass_has_sixty_tracks_and_skips_duplicates_invalid_isrcs_and_source_credits() {
    let catalog = Catalog::new();
    catalog.composer_source("fixture", true);
    for n in 0..65 { track(&catalog, &format!("track:{n}"), &format!("USABC{n:07}"), &[]); }
    track(&catalog, "track:duplicate", "usabc0000000", &[]);
    track(&catalog, "track:own", ISRC, &["Source composer"]);
    track(&catalog, "track:invalid", "invalid", &[]);
    let first = pending(&catalog);
    assert_eq!(first.len(), PASS);
    let http = Fixture::new(vec![]);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("composers.json");
    let oversized: Vec<_> = (0..65).map(|n| ("fixture".into(), format!("USABC{n:07}"))).collect();
    catalog.composer_pass(&oversized, &http, &path, false);
    assert_eq!(http.calls.load(Ordering::Relaxed), PASS);
    assert!(!catalog.lock().composers.running);
    catalog.composer_pass(&oversized, &http, &path, false);
    assert_eq!(http.calls.load(Ordering::Relaxed), PASS);
    let remaining = pending(&catalog);
    assert_eq!(remaining.len(), 5);
    catalog.composer_pass(&remaining, &http, &path, false);
    assert!(pending(&catalog).is_empty());
    let revision = catalog.revisions();
    for _ in 0..100 { catalog.advance_composers(); }
    assert_eq!(http.calls.load(Ordering::Relaxed), 65);
    assert!(!catalog.lock().composers.running);
    assert_eq!(catalog.revisions(), revision);
}

#[test]
fn hiding_or_opting_out_stops_each_stage_and_discards_in_flight_results() {
    struct Stop<'a> { catalog: &'a Catalog, http: Fixture, after: usize, disable: bool }
    impl Http for Stop<'_> {
        fn get(&self, url: &str, accept: &str, timeout: Duration, bytes: usize) -> Result<Reply, String> {
            let reply = self.http.get(url, accept, timeout, bytes);
            if self.http.calls.load(Ordering::Relaxed) == self.after {
                if self.disable { self.catalog.composer_source("fixture", false); }
                else { self.catalog.composer_window(false); }
            }
            reply
        }
    }
    for disable in [false, true] {
        for after in 1..=3 {
            let catalog = Catalog::new();
            catalog.composer_source("fixture", true);
            let http = Stop { catalog: &catalog, http: Fixture::new(answers()), after, disable };
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("composers.json");
            catalog.composer_pass(&[("fixture".into(), ISRC.into())], &http, &path, false);
            assert_eq!(http.http.calls.load(Ordering::Relaxed), after);
            let inner = catalog.lock();
            assert!(!inner.composers.running);
            assert!(inner.composers.cache.as_ref().is_none_or(|c| c.get(ISRC, super::super::now()).is_none()));
            assert!(!path.exists());
        }
    }
}

#[test]
fn the_worker_shares_work_reads_persists_results_and_leaves_other_sources_alone() {
    let catalog = Catalog::new();
    let id = track(&catalog, "track:1", ISRC, &[]);
    catalog.composer_source("fixture", true);
    let mut replies = answers();
    replies.extend(answers().into_iter().take(2));
    let http = Fixture::new(replies);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("composers.json");
    let revision = catalog.revisions();
    catalog.composer_pass(&[("fixture".into(), ISRC.into()), ("fixture".into(), "USABC1200002".into())], &http, &path, false);
    assert_eq!(http.calls.load(Ordering::Relaxed), 5);
    assert_ne!(catalog.revisions(), revision);
    assert_eq!(catalog.tracks_by_ids(&[id])[0].0.metadata["composers"], json!(["Composer"]));
    assert_eq!(Cache::read(&path, super::super::now()).get(ISRC, super::super::now()).unwrap(), ["Composer"]);
    catalog.lock().store.tracks.get_mut(&id).unwrap().plugin = "other".into();
    assert_eq!(catalog.tracks_by_ids(&[id])[0].0.metadata["composers"], json!([]));
    let revision = catalog.revisions();
    catalog.composer_pass(&[("fixture".into(), "USABC1200003".into())], &http, &path, false);
    assert_eq!(catalog.revisions(), revision, "an absent credit does not redraw the library");
    catalog.composer_source("fixture", false);
    assert!(catalog.lock().composers.cache.is_none());
}

#[test]
fn server_errors_are_not_answers_and_back_off_before_retrying() {
    struct Failing;
    impl Http for Failing {
        fn get(&self, _: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            Ok(Reply { status: 502, headers: Default::default(), body: Vec::new() })
        }
    }
    let catalog = Catalog::new();
    catalog.composer_source("fixture", true);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("composers.json");
    catalog.composer_pass(&[("fixture".into(), ISRC.into())], &Failing, &path, false);
    let inner = catalog.lock();
    assert!(inner.composers.retry_at >= super::super::now() + RETRY - 1);
    assert!(inner.composers.cache.as_ref().unwrap().get(ISRC, super::super::now()).is_none());
    assert!(!inner.composers.running);
    let now = super::super::now();
    let saved = Cache::read(&path, now);
    assert!(saved.get(ISRC, now).is_none(), "the file keeps no answer");
    assert_eq!(saved.retry(ISRC, now).map(|(tries, _)| tries), Some(1), "only the count of tries");
}

#[test]
fn cached_composers_reach_rows_facets_queries_and_both_groupings_with_source_credits_first() {
    let catalog = Catalog::new();
    let missing = track(&catalog, "track:1", ISRC, &[]);
    let second = track(&catalog, "track:2", ISRC, &[]);
    let own = track(&catalog, "track:3", ISRC, &["Source composer"]);
    let minority = track(&catalog, "track:4", ISRC, &["Minority composer"]);
    let (album, own_album) = {
        let mut inner = catalog.lock();
        let album = inner.store.take_item("fixture", &json!({"kind":"album","ref":"album:1","title":"Record"}), 1).unwrap();
        let own_album = inner.store.take_item("fixture", &json!({"kind":"album","ref":"album:2","title":"Other"}), 1).unwrap();
        inner.store.cards.get_mut(&album).unwrap().tracks = Some(vec![minority, missing, second]);
        inner.store.cards.get_mut(&own_album).unwrap().tracks = Some(vec![own]);
        for id in [missing, second, minority] { inner.store.tracks.get_mut(&id).unwrap().album_id = album; }
        inner.store.tracks.get_mut(&own).unwrap().album_id = own_album;
        inner.store.shelves.insert("fixture section:albums".into(), super::super::store::Shelf {
            cards: vec![album, own_album], ..Default::default()
        });
        inner.store.shelves.insert("fixture section:tracks".into(), super::super::store::Shelf {
            tracks: vec![missing, second, own, minority], ..Default::default()
        });
        (album, own_album)
    };
    catalog.composer_source("fixture", true);
    let before = [album, own_album].map(|id| catalog.entity_revision(id));
    let signature = catalog.integrated_signature(&[("fixture".into(), true, true)]);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("composers.json");
    let mut cache = Cache::default();
    cache.insert(ISRC, vec!["Composer".into(), "Second composer".into()], super::super::now());
    cache.write(&path).unwrap();
    let http = Fixture::new(vec![]);
    catalog.composer_pass(&[("fixture".into(), ISRC.into())], &http, &path, false);
    assert_eq!(http.calls.load(Ordering::Relaxed), 0, "I reuse the disk cache before any request");
    assert_ne!(signature, catalog.integrated_signature(&[("fixture".into(), true, true)]));
    let after = [album, own_album].map(|id| catalog.entity_revision(id));
    assert_ne!(before[0], after[0]);
    assert_eq!(before[1], after[1], "a source credit keeps its page unchanged");
    let index = SourceIndex::new(catalog.integrated_items(&["fixture".into()], &["fixture".into()]), vec![]);
    let filter = crate::Filter { composers: vec!["Composer".into()], ..Default::default() };
    assert_eq!(index.items.iter().filter(|i| crate::library_sources::passes(i, &filter, &Stars::default())).count(), 2);
    let mut facets = crate::Facets::default();
    crate::library_sources::merge_facets(&mut facets, &crate::Filter::default(), &index, &Stars::default(), None);
    assert!(facets.composers.iter().any(|c| c.label == "Composer" && c.albums == 1));
    assert!(facets.composers.iter().any(|c| c.label == "Source composer" && c.albums == 1));
    use chilpa_library::store::query::{Field, Node, Values};
    let query = crate::Filter { query: Some(Node::Is(Field::Composer, Values::Any(vec!["Second composer".into()]))), ..Default::default() };
    assert_eq!(index.items.iter().filter(|i| crate::library_sources::passes(i, &query, &Stars::default())).count(), 2);
    let reader = crate::Reader::of(chilpa_library::Library::in_memory().unwrap());
    let grouped = reader.album_groups(vec![album, own_album], crate::library_sources::AlbumGroup::Composer, false, false, &index);
    assert_eq!(grouped.groups, [(0, "Composer".into()), (1, "Source composer".into())]);
    let tracks = reader.tracks_using("title\u{1f}composer\u{1f}", &crate::Filter::default(), &index);
    assert_eq!(tracks.snapshot.ids, [missing, second, minority, own]);
    assert_eq!(tracks.sections, [(0, "Composer".into()), (2, "Minority composer".into()), (3, "Source composer".into())]);
    for (item, key) in index.items.iter().zip(&index.keys) {
        assert_eq!(key.composer, if item.track == own { "Source composer" } else if item.track == minority { "Minority composer" } else { "Composer" });
    }
    let displayed = catalog.tracks_by_ids(&[missing, own]);
    assert_eq!(super::super::view::row_of(&displayed[0].0, String::new()).composer, "Composer, Second composer");
    assert_eq!(super::super::view::row_of(&displayed[1].0, String::new()).composer, "Source composer");
    assert_eq!(catalog.tracks(album).unwrap().iter().find(|t| t.id == missing).unwrap().metadata["composers"], json!(["Composer", "Second composer"]));
    assert_eq!(catalog.track_by_path(&displayed[0].0.path).unwrap().0.metadata["composers"], json!(["Composer", "Second composer"]));
    assert_eq!(catalog.lock().store.tracks[&missing].metadata["composers"], json!([]));
    for value in [json!({"isrc":ISRC,"composer":"Single"}), json!({"isrc":ISRC,"composer":"Single","composers":[]})] {
        catalog.lock().store.tracks.get_mut(&own).unwrap().metadata = value.clone();
        assert_eq!(catalog.tracks_by_ids(&[own])[0].0.metadata, value);
        assert_eq!(catalog.integrated_items(&[], &["fixture".into()]).iter().find(|i| i.track == own).unwrap().composers, ["Single"]);
    }
    catalog.composer_source("fixture", false);
    assert_ne!(catalog.entity_revision(album), after[0]);
    assert_eq!(catalog.tracks_by_ids(&[missing])[0].0.metadata["composers"], json!([]));
}

#[test]
fn pending_prioritizes_multi_composer_albums_ahead_of_single_composer_ones() {
    let catalog = Catalog::new();
    catalog.composer_source("fixture", true);
    let make_album = |reference: &str, composers: &[&str]| {
        let mut inner = catalog.lock();
        let id = inner.store.take_item("fixture", &json!({"kind":"album","ref":reference,"title":reference,"composers":composers}), 1).unwrap();
        id
    };
    let single_album = make_album("album:single", &["Ludwig van Beethoven"]);
    let multi_album = make_album("album:multi", &["Sergei Rachmaninoff", "Pyotr Ilyich Tchaikovsky"]);

    let attach = |id: i64, album_id: i64, title: &str| {
        let mut inner = catalog.lock();
        let row = inner.store.tracks.get_mut(&id).unwrap();
        row.album_id = album_id;
        row.title = title.into();
    };
    let single = track(&catalog, "track:single", "USAAA0000001", &[]);
    attach(single, single_album, "Symphony No. 5");
    let _uncredited = track(&catalog, "track:uncredited", "USAAA0000002", &[]);
    let resolved_multi = track(&catalog, "track:resolved", "USAAA0000003", &[]);
    attach(resolved_multi, multi_album, "Tchaikovsky: Piano Concerto No. 1");
    let unresolved_multi = track(&catalog, "track:unresolved", "USAAA0000004", &[]);
    attach(unresolved_multi, multi_album, "Piano Concerto");

    let order: Vec<String> = pending(&catalog).into_iter().map(|(_, isrc)| isrc).collect();
    assert_eq!(order, ["USAAA0000004", "USAAA0000003", "USAAA0000002", "USAAA0000001"]);
}

#[test]
fn malformed_single_isrc_does_not_block_later_tracks_while_network_errors_stop_the_pass() {
    let catalog = Catalog::new();
    catalog.composer_source("fixture", true);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("composers.json");
    let mut replies = vec![json!({})];
    replies.extend(answers());
    let http = Fixture::new(replies);
    catalog.composer_pass(&[("fixture".into(), "USABC1200001".into()), ("fixture".into(), "USABC1200002".into())], &http, &path, false);
    assert_eq!(http.calls.load(Ordering::Relaxed), 4);
    {
        let inner = catalog.lock();
        assert_eq!(inner.composers.retry_at, 0, "a malformed answer does not delay the next pass");
        let cache = inner.composers.cache.as_ref().unwrap();
        assert!(cache.get("USABC1200001", super::super::now()).is_some_and(<[String]>::is_empty), "it is kept a day");
        assert_eq!(cache.get("USABC1200002", super::super::now()).unwrap(), ["Composer"]);
    }

    struct Silent(AtomicUsize);
    impl Http for Silent {
        fn get(&self, _: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Err("offline".into())
        }
    }
    let catalog = Catalog::new();
    catalog.composer_source("fixture", true);
    let silent = Silent(AtomicUsize::new(0));
    catalog.composer_pass(&[("fixture".into(), "USABC1200001".into()), ("fixture".into(), "USABC1200002".into())], &silent, &directory.path().join("other.json"), false);
    assert_eq!(silent.0.load(Ordering::Relaxed), 2, "two silences for the first ISRC stop before the second");
}

#[test]
fn a_malformed_answer_waits_a_day_and_a_server_error_retries_behind_the_queue() {
    struct Answers(Mutex<Vec<String>>);
    impl Http for Answers {
        fn get(&self, url: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            self.0.lock().unwrap().push(url.to_string());
            let (status, body) = if url.contains("/isrc/USABC1200001") { (200, json!({})) }
                else if url.contains("/isrc/USABC1200002") { (500, json!({})) }
                else { (200, json!({"recordings":[]})) };
            Ok(Reply { status, headers: Default::default(), body: serde_json::to_vec(&body).unwrap() })
        }
    }
    let catalog = Catalog::new();
    catalog.composer_source("fixture", true);
    track(&catalog, "track:later", "USABC1200004", &[]);
    for n in 1..=3 { track(&catalog, &format!("track:{n}"), &format!("USABC120000{n}"), &[]); }
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("composers.json");
    let http = Answers(Mutex::new(Vec::new()));
    let asked: Vec<(String, String)> = (1..=3).map(|n| ("fixture".to_string(), format!("USABC120000{n}"))).collect();
    catalog.composer_pass(&asked, &http, &path, false);
    assert_eq!(http.0.lock().unwrap().len(), 3, "a server error is not asked again in the same pass");
    let now = super::super::now();
    {
        let inner = catalog.lock();
        let cache = inner.composers.cache.as_ref().unwrap();
        assert!(cache.get("USABC1200001", now).is_some_and(<[String]>::is_empty), "a malformed answer is kept");
        assert!(cache.get("USABC1200001", now + 86_400).is_none(), "for a day");
        assert!(cache.get("USABC1200002", now).is_none(), "a server error is not kept");
        assert!(inner.composers.retry_at >= now + RETRY - 1, "a server error delays the next pass");
    }
    assert!(Cache::read(&path, now).get("USABC1200001", now).is_some(), "the day survives a restart");
    let order_now: Vec<String> = pending(&catalog).into_iter().map(|(_, isrc)| isrc).collect();
    assert_eq!(order_now, ["USABC1200004"], "the server error waits before its retry");
    let order_after: Vec<String> = pending_at(&catalog, now + RETRY).into_iter().map(|(_, isrc)| isrc).collect();
    assert_eq!(order_after, ["USABC1200004", "USABC1200002"], "the server error is retried, behind the rest");
}

#[test]
fn repeated_failures_of_any_kind_stop_the_pass_and_wait_before_retrying() {
    struct Constant { calls: AtomicUsize, status: u16, body: Vec<u8> }
    impl Http for Constant {
        fn get(&self, _: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            Ok(Reply { status: self.status, headers: Default::default(), body: self.body.clone() })
        }
    }
    for (label, status, body) in [
        ("400", 400u16, Vec::new()),
        ("captive portal html", 200u16, b"<html>login</html>".to_vec()),
        ("502", 502u16, Vec::new()),
        ("499 from the server", 499u16, Vec::new()),
    ] {
        let catalog = Catalog::new();
        catalog.composer_source("fixture", true);
        for n in 1..=10 { track(&catalog, &format!("track:{n}"), &format!("USABC12000{n:02}"), &[]); }
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("composers.json");
        let http = Constant { calls: AtomicUsize::new(0), status, body };
        let asked: Vec<(String, String)> = (1..=10).map(|n| ("fixture".into(), format!("USABC12000{n:02}"))).collect();
        let before = super::super::now();
        catalog.composer_pass(&asked, &http, &path, false);
        assert_eq!(http.calls.load(Ordering::Relaxed), 3, "{label}: stop after three consecutive failures");
        assert!(catalog.lock().composers.retry_at >= before + RETRY, "{label}: wait RETRY before the next pass");
        catalog.advance_composers();
        assert!(!catalog.lock().composers.running, "{label}: no next pass starts while waiting");
    }
}

#[test]
fn a_permanent_server_error_is_retried_with_growing_wait_and_dropped() {
    struct ServerError(AtomicUsize);
    impl Http for ServerError {
        fn get(&self, _: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(Reply { status: 500, headers: Default::default(), body: Vec::new() })
        }
    }
    let catalog = Catalog::new();
    catalog.composer_source("fixture", true);
    track(&catalog, "track:1", ISRC, &[]);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("composers.json");
    let http = ServerError(AtomicUsize::new(0));

    let batch = pending(&catalog);
    assert_eq!(batch.len(), 1);
    let before = super::super::now();
    catalog.composer_pass(&batch, &http, &path, false);
    let after = super::super::now();
    assert!(pending_at(&catalog, before + RETRY - 1).is_empty(), "first 5xx waits RETRY");
    let batch = pending_at(&catalog, after + RETRY);
    assert_eq!(batch.len(), 1, "first 5xx is retried once RETRY elapses");

    let before = super::super::now();
    catalog.composer_pass(&batch, &http, &path, false);
    let after = super::super::now();
    assert!(pending_at(&catalog, before + RETRY * 2 - 1).is_empty(), "second 5xx waits longer");
    let batch = pending_at(&catalog, after + RETRY * 2);
    assert_eq!(batch.len(), 1, "second 5xx is retried once the longer wait elapses");

    let mut t = after + RETRY * 2;
    for _ in 0..10 {
        let batch = pending_at(&catalog, t);
        if batch.is_empty() { break; }
        catalog.composer_pass(&batch, &http, &path, false);
        t = super::super::now() + RETRY * 8;
    }
    assert_eq!(http.0.load(Ordering::Relaxed), 3, "a permanent 5xx ISRC is asked a bounded number of times");
    {
        let now = super::super::now();
        let inner = catalog.lock();
        let cache = inner.composers.cache.as_ref().unwrap();
        assert!(cache.retry(ISRC, now).is_none(), "an exhausted 5xx is no longer retried");
        assert!(cache.get(ISRC, now).is_some_and(<[String]>::is_empty), "it is kept a day as failed");
    }
    assert!(pending_at(&catalog, super::super::now() + RETRY * 16).is_empty(), "exhausted 5xx is dropped");
}

#[test]
fn the_cache_file_is_written_once_per_pass() {
    struct Observe {
        path: std::path::PathBuf,
        calls: AtomicUsize,
        mid_pass_writes: AtomicUsize,
        baseline: Option<Vec<u8>>,
        all_bad_request: bool,
    }
    impl Http for Observe {
        fn get(&self, _: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            let changed = match &self.baseline {
                None => self.path.exists(),
                Some(before) => std::fs::read(&self.path).ok().as_ref() != Some(before),
            };
            if changed { self.mid_pass_writes.fetch_add(1, Ordering::Relaxed); }
            let n = self.calls.fetch_add(1, Ordering::Relaxed);
            if self.all_bad_request {
                return Ok(Reply { status: 400, headers: Default::default(), body: Vec::new() });
            }
            let body = if n % 2 == 0 { json!({}) } else { json!({"recordings":[]}) };
            Ok(Reply { status: 200, headers: Default::default(), body: serde_json::to_vec(&body).unwrap() })
        }
    }
    let catalog = Catalog::new();
    catalog.composer_source("fixture", true);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("composers.json");

    let first: Vec<(String, String)> = (1..=5).map(|n| ("fixture".into(), format!("USABC12000{n:02}"))).collect();
    let http = Observe { path: path.clone(), calls: AtomicUsize::new(0), mid_pass_writes: AtomicUsize::new(0), baseline: None, all_bad_request: false };
    catalog.composer_pass(&first, &http, &path, false);
    assert_eq!(http.calls.load(Ordering::Relaxed), 5);
    assert_eq!(http.mid_pass_writes.load(Ordering::Relaxed), 0, "do not write the cache file mid-pass");
    assert!(path.exists(), "write the cache file once at the end of the pass");
    let now = super::super::now();
    let saved = Cache::read(&path, now);
    for (_, isrc) in &first { assert!(saved.get(isrc, now).is_some(), "{isrc} was saved"); }

    let baseline = std::fs::read(&path).unwrap();
    let second: Vec<(String, String)> = (11..=15).map(|n| ("fixture".into(), format!("USABC12000{n:02}"))).collect();
    let http = Observe { path: path.clone(), calls: AtomicUsize::new(0), mid_pass_writes: AtomicUsize::new(0), baseline: Some(baseline.clone()), all_bad_request: true };
    catalog.composer_pass(&second, &http, &path, false);
    assert_eq!(http.mid_pass_writes.load(Ordering::Relaxed), 0, "do not rewrite the cache file on each failure");
    assert_ne!(std::fs::read(&path).unwrap(), baseline, "cache file is written once after the pass");
    let saved = Cache::read(&path, now);
    for n in 11..=13 { assert!(saved.get(&format!("USABC12000{n:02}"), now).is_some()); }
    assert!(saved.get("USABC1200014", now).is_none());
}

#[test]
fn a_read_the_guard_stops_is_not_asked_even_when_the_window_comes_back() {
    /// Each reply, and whether the window hides as it is read.
    struct Script<'a> { catalog: &'a Catalog, calls: AtomicUsize, replies: Mutex<std::collections::VecDeque<(u16, Value, bool)>> }
    impl Http for Script<'_> {
        fn get(&self, _: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            let (status, body, hide) = self.replies.lock().unwrap().pop_front().unwrap_or((200, json!({"recordings":[]}), false));
            if hide { self.catalog.composer_window(false); }
            Ok(Reply { status, headers: Default::default(), body: serde_json::to_vec(&body).unwrap() })
        }
    }
    fn show(catalog: &Catalog) { catalog.composer_window(true); }

    // Two refused ISRCs; a third whose window hides while its recording is
    // read and is shown again as the guard stops the next read; a fourth.
    let catalog = Catalog::new();
    catalog.composer_source("fixture", true);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("composers.json");
    let mut replies: std::collections::VecDeque<(u16, Value, bool)> = [
        (400, json!({}), false),
        (400, json!({}), false),
        (200, json!({"recordings":[{"id":RECORDING}]}), true),
    ].into_iter().collect();
    replies.extend(answers().into_iter().map(|value| (200, value, false)));
    let http = Script { catalog: &catalog, calls: AtomicUsize::new(0), replies: Mutex::new(replies) };
    let asked: Vec<(String, String)> = (1..=4).map(|n| ("fixture".into(), format!("USABC120000{n}"))).collect();
    ON_CANCEL.set(Some(show as fn(&Catalog)));
    catalog.composer_pass(&asked, &http, &path, false);
    ON_CANCEL.set(None);
    assert_eq!(http.calls.load(Ordering::Relaxed), 6, "the stopped read is not the third failure");
    let now = super::super::now();
    {
        let inner = catalog.lock();
        assert!(inner.composers.shown);
        assert_eq!(inner.composers.retry_at, 0, "two failures and a stopped read do not delay the next pass");
        let cache = inner.composers.cache.as_ref().unwrap();
        assert!(cache.get("USABC1200001", now).is_some_and(<[String]>::is_empty));
        assert!(cache.get("USABC1200002", now).is_some_and(<[String]>::is_empty));
        assert!(cache.get("USABC1200003", now).is_none(), "a stopped read is not kept");
        assert_eq!(cache.get("USABC1200004", now).unwrap(), ["Composer"]);
    }
    assert!(Cache::read(&path, now).get("USABC1200003", now).is_none(), "nor written");
}

#[test]
fn an_isrc_that_cannot_be_read_waits_behind_the_rest() {
    struct Unreadable(AtomicUsize);
    impl Http for Unreadable {
        fn get(&self, url: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            self.0.fetch_add(1, Ordering::Relaxed);
            if url.contains("/isrc/USABC1200001") { return Err("the body is over its limit".into()); }
            Ok(Reply { status: 200, headers: Default::default(), body: serde_json::to_vec(&json!({"recordings":[]})).unwrap() })
        }
    }
    let catalog = Catalog::new();
    catalog.composer_source("fixture", true);
    for n in (1..=2).rev() { track(&catalog, &format!("track:{n}"), &format!("USABC120000{n}"), &[]); }
    let order: Vec<String> = pending(&catalog).into_iter().map(|(_, isrc)| isrc).collect();
    assert_eq!(order, ["USABC1200001", "USABC1200002"], "the unreadable ISRC heads the queue");
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("composers.json");
    let http = Unreadable(AtomicUsize::new(0));
    catalog.composer_pass(&[("fixture".into(), "USABC1200001".into()), ("fixture".into(), "USABC1200002".into())], &http, &path, false);
    assert_eq!(http.0.load(Ordering::Relaxed), 2, "two tries, and the network may be down: the pass stops");
    let now = super::super::now();
    assert!(catalog.lock().composers.retry_at >= now + RETRY - 1);
    let order: Vec<String> = pending_at(&catalog, now + RETRY).into_iter().map(|(_, isrc)| isrc).collect();
    assert_eq!(order, ["USABC1200002", "USABC1200001"], "it waits behind the rest");
}

#[test]
fn the_count_of_tries_survives_a_restart() {
    struct ServerError(AtomicUsize);
    impl Http for ServerError {
        fn get(&self, _: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(Reply { status: 500, headers: Default::default(), body: Vec::new() })
        }
    }
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("composers.json");
    let http = ServerError(AtomicUsize::new(0));
    for _ in 0..4 {
        // Each catalog is a new start that knows only the file.
        let catalog = Catalog::new();
        catalog.composer_source("fixture", true);
        catalog.composer_pass(&[("fixture".into(), ISRC.into())], &http, &path, false);
    }
    assert_eq!(http.0.load(Ordering::Relaxed), 3, "three tries across restarts, then a day");
    let now = super::super::now();
    assert!(Cache::read(&path, now).get(ISRC, now).is_some(), "the third failure is kept a day");
}

#[test]
fn a_restart_does_not_ask_an_isrc_before_its_wait_ends() {
    struct Counted { waiting: AtomicUsize, others: AtomicUsize }
    impl Http for Counted {
        fn get(&self, url: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            let counter = if url.contains(&format!("/isrc/{ISRC}")) { &self.waiting } else { &self.others };
            counter.fetch_add(1, Ordering::Relaxed);
            Ok(Reply { status: 200, headers: Default::default(), body: serde_json::to_vec(&json!({"recordings":[]})).unwrap() })
        }
    }
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("composers.json");
    let now = super::super::now();
    // The last run left one ISRC waiting after a server error.
    let mut saved = Cache::default();
    saved.insert_retry(ISRC, now);
    saved.write(&path).unwrap();
    // A new start: the window thread builds the queue before the file is read.
    let catalog = Catalog::new();
    catalog.composer_source("fixture", true);
    track(&catalog, "track:1", ISRC, &[]);
    track(&catalog, "track:2", "USABC1200002", &[]);
    let queued = pending(&catalog);
    assert!(queued.iter().any(|(_, isrc)| isrc == ISRC), "an unread cache knows no wait");
    let http = Counted { waiting: AtomicUsize::new(0), others: AtomicUsize::new(0) };
    catalog.composer_worker(queued, &http, &path, false);
    assert_eq!(http.waiting.load(Ordering::Relaxed), 0, "the first pass does not ask it before its wait ends");
    assert!(http.others.load(Ordering::Relaxed) > 0, "the rest is asked");
    let inner = catalog.lock();
    assert_eq!(inner.composers.cache.as_ref().unwrap().retry(ISRC, now), Some((1, now + RETRY)), "its count and wait stand");
    assert_eq!(inner.composers.deferred_at, now + RETRY, "the catalog wakes when the wait ends");
}

#[test]
fn turning_every_source_off_during_a_pass_still_writes_what_it_found() {
    struct OffAt<'a> { catalog: &'a Catalog, http: Fixture }
    impl Http for OffAt<'_> {
        fn get(&self, url: &str, accept: &str, timeout: Duration, bytes: usize) -> Result<Reply, String> {
            let reply = self.http.get(url, accept, timeout, bytes);
            // The second ISRC's first read.
            if self.http.calls.load(Ordering::Relaxed) == 4 { self.catalog.composer_source("fixture", false); }
            reply
        }
    }
    let catalog = Catalog::new();
    catalog.composer_source("fixture", true);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("composers.json");
    let http = OffAt { catalog: &catalog, http: Fixture::new(answers()) };
    // As advance_composers marks it before it starts the worker.
    catalog.lock().composers.running = true;
    catalog.composer_pass(&[("fixture".into(), ISRC.into()), ("fixture".into(), "USABC1200002".into())], &http, &path, false);
    assert_eq!(http.http.calls.load(Ordering::Relaxed), 4);
    let now = super::super::now();
    let saved = Cache::read(&path, now);
    assert_eq!(saved.get(ISRC, now).map(<[String]>::to_vec), Some(vec!["Composer".to_string()]), "the first answer is written");
    assert!(saved.get("USABC1200002", now).is_none(), "the read in flight is not");
    assert!(catalog.lock().composers.cache.is_none(), "then the cache leaves memory");
}

#[test]
fn closing_the_app_during_a_pass_writes_what_it_found_once() {
    struct Closing { http: Fixture, reached: std::sync::Barrier, release: std::sync::Barrier }
    impl Http for Closing {
        fn get(&self, url: &str, accept: &str, timeout: Duration, bytes: usize) -> Result<Reply, String> {
            // The second ISRC's first read is in flight while the app closes.
            if self.http.calls.load(Ordering::Relaxed) == 3 {
                self.reached.wait();
                self.release.wait();
            }
            self.http.get(url, accept, timeout, bytes)
        }
    }
    let app = crate::Chilpa::new();
    let catalog = app.catalog.clone();
    catalog.composer_source("fixture", true);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("composers.json");
    let http = Closing { http: Fixture::new(answers()), reached: std::sync::Barrier::new(2), release: std::sync::Barrier::new(2) };
    let asked: Vec<(String, String)> = vec![("fixture".into(), ISRC.into()), ("fixture".into(), "USABC1200002".into())];
    let saved_on_close = std::thread::scope(|scope| {
        let pass = scope.spawn(|| catalog.composer_pass(&asked, &http, &path, false));
        http.reached.wait();
        drop(app);
        let now = super::super::now();
        let saved = Cache::read(&path, now).get(ISRC, now).map(<[String]>::to_vec);
        // Whatever the pass writes from here on shows up again.
        let _ = std::fs::remove_file(&path);
        http.release.wait();
        pass.join().unwrap();
        saved
    });
    assert_eq!(saved_on_close, Some(vec!["Composer".to_string()]), "closing writes what the pass found");
    assert!(!path.exists(), "the pass does not write the same answers again");
}

/// The cost of choosing a pass on the window thread, over 10,000 source
/// tracks on 1,000 albums. Run with `--ignored --nocapture`.
#[test]
#[ignore]
fn pending_cost_over_ten_thousand_source_tracks() {
    for (scenario, named_every) in [("most titles name no composer", 10), ("every title names its composer", 1)] {
        let catalog = Catalog::new();
        catalog.composer_source("fixture", true);
        {
            let mut inner = catalog.lock();
            for album in 0..1_000 {
                let shared = album % 4 != 0;
                let composers = if shared { json!(["Wolfgang Amadeus Mozart", "Franz Xaver Süssmayr"]) } else { json!(["Ludwig van Beethoven"]) };
                let title = if shared { format!("Mozart: Requiem in D Minor, K. {} / Süssmayr: Completion {}", 1_000 + album, 1_000 + album) } else { format!("Symphonies {album}") };
                let card = inner.store.take_item("fixture", &json!({"kind":"album","ref":format!("album:{album}"),"title":title,"composers":composers}), 1).unwrap();
                let ids: Vec<i64> = (0..10).map(|n| {
                    let id = inner.store.track_id(&format!("plugin:fixture:track:{album}:{n}"));
                    let row = inner.store.tracks.get_mut(&id).unwrap();
                    row.plugin = "fixture".into();
                    row.album_id = card;
                    row.title = if n % named_every == 0 { format!("Mozart: Requiem in D Minor: Part {n}") } else { format!("Requiem in D Minor: Part {n}") };
                    row.metadata = json!({"kind":"track","ref":format!("track:{album}:{n}"),"isrc":format!("USABC{:07}", album * 10 + n)});
                    id
                }).collect();
                inner.store.cards.get_mut(&card).unwrap().tracks = Some(ids);
            }
        }
        assert_eq!(pending(&catalog).len(), PASS);
        let rounds = 10;
        let started = std::time::Instant::now();
        for _ in 0..rounds { assert_eq!(pending(&catalog).len(), PASS); }
        eprintln!("pending ({scenario}): {:.2} ms per call", started.elapsed().as_secs_f64() * 1000.0 / f64::from(rounds));
    }
}
