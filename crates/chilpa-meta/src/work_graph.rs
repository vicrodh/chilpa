//! Bounded MusicBrainz work-hierarchy traversal and ensemble role classification.
//!
//! Walks `Recording --(performance)--> Work1 --(parts, backward)--> ... WorkN`
//! up to 6 hops with cycle detection and a bounded cache (512 works / 2 MiB),
//! then projects the chain onto the standard 3-level model (`work`, `section`,
//! `movement`). One release spends at most [`RELEASE_WORK_REQUESTS`] work
//! requests in [`RELEASE_WORK_TIME`], and stops when its caller stops waiting.

use crate::http::{Failure, Net};
use crate::musicbrainz;
use crate::release::Release;
use crate::text::is_uuid;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

const MAX_HOPS: usize = 6;
const MAX_WORKS: usize = 512;
const MAX_CACHE_BYTES: usize = 2 * 1024 * 1024;

const SECONDARY_ATTRIBUTES: &[&str] = &[
    "additional", "assistant", "associate", "co", "executive", "medium", "pre", "re",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkNode {
    pub id: String,
    pub title: String,
    pub work_type: String,
    pub composers: Vec<(String, String, String)>, // (id, name, sort_name)
    pub lyricists: Vec<String>,
    pub arrangers: Vec<String>,
    pub parent_ids: Vec<(String, String, String)>, // (id, title, type)
    pub is_writer_fallback: bool,
}

/// Bounded in-memory cache of resolved MusicBrainz work nodes (512 works / 2 MiB).
#[derive(Default)]
pub struct GraphCache {
    /// The people and the works that were read, with their ids.
    pub heard: crate::names::Heard,
    nodes: BTreeMap<String, WorkNode>,
    bytes: usize,
}

impl GraphCache {
    fn node_bytes(node: &WorkNode) -> usize {
        128 + node.id.len()
            + node.title.len()
            + node.work_type.len()
            + node.composers.iter().map(|(a, b, c)| a.len() + b.len() + c.len() + 24).sum::<usize>()
            + node.lyricists.iter().map(|s| s.len() + 16).sum::<usize>()
            + node.arrangers.iter().map(|s| s.len() + 16).sum::<usize>()
            + node.parent_ids.iter().map(|(a, b, c)| a.len() + b.len() + c.len() + 24).sum::<usize>()
    }

    pub fn insert(&mut self, node: WorkNode) {
        let size = Self::node_bytes(&node);
        if self.nodes.len() >= MAX_WORKS || self.bytes + size > MAX_CACHE_BYTES {
            self.nodes.clear();
            self.bytes = 0;
        }
        self.bytes += size;
        self.nodes.insert(node.id.clone(), node);
    }

    pub fn get(&self, id: &str) -> Option<&WorkNode> {
        self.nodes.get(id)
    }
}

/// Work requests one release may make, retries not counted: a symphony or
/// an opera disc, not a whole box.
pub const RELEASE_WORK_REQUESTS: usize = 32;
/// The time one release may spend on its works. No request, wait or retry
/// runs past it: at MusicBrainz's pace of one request every 1.1 s, 32
/// requests take about 35 s, and the rest is room for a short wait.
pub const RELEASE_WORK_TIME: Duration = Duration::from_secs(40);

/// What one release may still spend on its work graph. Once it is spent,
/// what was resolved stays and the other tracks keep no work.
pub struct Budget<'a> {
    requests: usize,
    until: Instant,
    pub(crate) stopped: &'a dyn Fn() -> bool,
}

impl<'a> Budget<'a> {
    pub fn new(requests: usize, time: Duration, stopped: &'a dyn Fn() -> bool) -> Self {
        Self { requests, until: Instant::now() + time, stopped }
    }

    /// [`RELEASE_WORK_REQUESTS`] in [`RELEASE_WORK_TIME`]. `stopped` says
    /// when nobody waits for the release any more.
    pub fn per_release(stopped: &'a dyn Fn() -> bool) -> Self {
        Self::new(RELEASE_WORK_REQUESTS, RELEASE_WORK_TIME, stopped)
    }

    /// Spends what is left: told to wait or met with silence, the release
    /// asks for no more works.
    fn exhaust(&mut self) {
        self.requests = 0;
    }

    /// Takes one request, or says the budget is spent.
    fn spend(&mut self) -> bool {
        if self.requests == 0 || Instant::now() >= self.until || (self.stopped)() {
            self.requests = 0;
            return false;
        }
        self.requests -= 1;
        true
    }
}

/// Projected 3-level work metadata resolved from a MusicBrainz work chain.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolvedWork {
    pub work: String,
    pub section: String,
    pub movement: String,
    pub work_type: String,
    pub work_id: String,
    pub recording_work_id: String,
    pub composers: Vec<String>,
    pub composer_sort: Vec<String>,
    pub composer_ids: Vec<String>,
    pub lyricists: Vec<String>,
    pub arrangers: Vec<String>,
}

fn work_type_rank(work_type: &str) -> u8 {
    match work_type.trim().to_ascii_lowercase().as_str() {
        "opera" => 10,
        "operetta" => 9,
        "oratorio" => 9,
        "cantata" => 8,
        "ballet" => 8,
        "mass" => 8,
        "symphony" => 7,
        "concerto" => 7,
        "zarzuela" => 7,
        "song-cycle" | "song cycle" => 6,
        "suite" | "partita" => 5,
        "sonata" | "quartet" | "quintet" | "trio" => 4,
        _ => 1,
    }
}

fn has_secondary_attribute(relation: &Value) -> bool {
    relation["attributes"].as_array().into_iter().flatten().any(|attr| {
        attr.as_str()
            .is_some_and(|word| SECONDARY_ATTRIBUTES.contains(&word.trim().to_ascii_lowercase().as_str()))
    })
}

fn push_unique(out: &mut Vec<String>, value: &str) {
    let trimmed = value.trim();
    if !trimmed.is_empty() && !out.iter().any(|existing| existing.eq_ignore_ascii_case(trimmed)) {
        out.push(trimmed.to_string());
    }
}

pub fn parse_work_node(value: &Value) -> Option<WorkNode> {
    let id = value["id"].as_str()?.trim().to_string();
    if id.is_empty() {
        return None;
    }
    let title = value["title"].as_str().unwrap_or_default().trim().to_string();
    let work_type = value["type"].as_str().unwrap_or_default().trim().to_string();
    let relations = value["relations"].as_array();

    let mut composers = Vec::new();
    let mut writers = Vec::new();
    let mut lyricists = Vec::new();
    let mut arrangers = Vec::new();
    let mut parent_ids = Vec::new();
    let mut seen_composer_ids = HashSet::new();
    let mut seen_writer_ids = HashSet::new();

    for relation in relations.into_iter().flatten() {
        let rel_type = relation["type"].as_str().unwrap_or_default();
        if rel_type == "parts" && relation["direction"].as_str() == Some("backward") {
            let parent = &relation["work"];
            if let Some(pid) = parent["id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                let parent_title = parent["title"].as_str().unwrap_or_default().trim().to_string();
                let parent_type = parent["type"].as_str().unwrap_or_default().trim().to_string();
                if !parent_ids.iter().any(|(existing, _, _)| existing == pid) {
                    parent_ids.push((pid.to_string(), parent_title, parent_type));
                }
            }
            continue;
        }
        let artist = &relation["artist"];
        let name = relation["target-credit"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| artist["name"].as_str())
            .unwrap_or_default()
            .trim();
        if name.is_empty() {
            continue;
        }
        let aid = artist["id"].as_str().unwrap_or_default().trim().to_string();
        let sort_name = artist["sort-name"].as_str().unwrap_or_default().trim().to_string();

        match rel_type {
            "composer" if !has_secondary_attribute(relation) => {
                if aid.is_empty() || seen_composer_ids.insert(aid.clone()) {
                    composers.push((aid, name.to_string(), sort_name));
                }
            }
            "writer" if !has_secondary_attribute(relation) => {
                if aid.is_empty() || seen_writer_ids.insert(aid.clone()) {
                    writers.push((aid, name.to_string(), sort_name));
                }
            }
            "lyricist" => push_unique(&mut lyricists, name),
            "arranger" | "instrument arranger" | "vocal arranger" | "orchestrator" => {
                push_unique(&mut arrangers, name);
            }
            _ => {}
        }
    }

    let is_writer_fallback = composers.is_empty() && !writers.is_empty();
    let final_composers = if composers.is_empty() { writers } else { composers };
    Some(WorkNode {
        id,
        title,
        work_type,
        composers: final_composers,
        lyricists,
        arrangers,
        parent_ids,
        is_writer_fallback,
    })
}

fn choose_best_parent(parents: &[(String, String, String)]) -> Option<&str> {
    parents
        .iter()
        .max_by_key(|(_, _, parent_type)| work_type_rank(parent_type))
        .map(|(id, _, _)| id.as_str())
}

/// `None` when the work is not cached and the budget is spent.
fn fetch_work(net: &Net, id: &str, cache: &mut GraphCache, budget: &mut Budget<'_>) -> Result<Option<WorkNode>, Failure> {
    if let Some(cached) = cache.get(id) {
        return Ok(Some(cached.clone()));
    }
    if !is_uuid(id) {
        return Err(Failure::BadId);
    }
    if !budget.spend() {
        return Ok(None);
    }
    let url = format!("{}/work/{id}?inc=artist-rels+work-rels+aliases&fmt=json", musicbrainz::API);
    let value = musicbrainz::get_within(net, &url, Some(budget.until), budget.stopped).inspect_err(|failure| {
        if matches!(failure, Failure::Busy(_) | Failure::Unreachable(_)) {
            budget.exhaust();
        }
    })?;
    let node = parse_work_node(&value).ok_or_else(|| Failure::Unexpected("invalid work payload".into()))?;
    cache.heard.relations(&value);
    cache.heard.work_called(&node.title, &value);
    cache.insert(node.clone());
    Ok(Some(node))
}

/// Walks upward from a recording's performed work ID (at most `MAX_HOPS` hops
/// above it, so seven works in all; cycle-safe)
/// and projects the hierarchy onto `(work, section, movement)` with inherited
/// composers (preferring `composer` over `writer`). `None` when the budget
/// runs out before the top of the chain: half a chain would name a movement
/// as the work.
pub fn resolve_work_hierarchy(
    net: &Net,
    work_id: &str,
    cache: &mut GraphCache,
    budget: &mut Budget<'_>,
) -> Result<Option<ResolvedWork>, Failure> {
    let mut chain: Vec<WorkNode> = Vec::new();
    let mut visited = HashSet::new();
    let mut current_id = work_id.trim().to_string();

    while !current_id.is_empty() && chain.len() <= MAX_HOPS && visited.insert(current_id.clone()) {
        let Some(node) = fetch_work(net, &current_id, cache, budget)? else {
            return Ok(None);
        };
        let next = choose_best_parent(&node.parent_ids).map(str::to_string);
        chain.push(node);
        match next {
            Some(parent_id) => current_id = parent_id,
            None => break,
        }
    }

    Ok(Some(project_chain(&chain)))
}

/// Projects an upward chain `[leaf, ..., root]` onto the 3-level model.
pub fn project_chain(chain: &[WorkNode]) -> ResolvedWork {
    let Some(leaf) = chain.first() else {
        return ResolvedWork::default();
    };
    let root = chain.last().unwrap_or(leaf);
    let (work, section, movement) = match chain.len() {
        1 => (leaf.title.clone(), String::new(), String::new()),
        2 => (root.title.clone(), String::new(), leaf.title.clone()),
        _ => {
            let section_node = &chain[chain.len() - 2];
            (root.title.clone(), section_node.title.clone(), leaf.title.clone())
        }
    };

    // Inherit composers from first node declaring true composers, else first writer fallback.
    let composer_source = chain
        .iter()
        .find(|n| !n.composers.is_empty() && !n.is_writer_fallback)
        .or_else(|| chain.iter().find(|n| !n.composers.is_empty()));

    let mut composers = Vec::new();
    let mut composer_sort = Vec::new();
    let mut composer_ids = Vec::new();
    if let Some(source) = composer_source {
        for (id, name, sort) in &source.composers {
            composers.push(name.clone());
            composer_sort.push(sort.clone());
            composer_ids.push(id.clone());
        }
    }

    let mut lyricists = Vec::new();
    let mut arrangers = Vec::new();
    for node in chain {
        for name in &node.lyricists {
            push_unique(&mut lyricists, name);
        }
        for name in &node.arrangers {
            push_unique(&mut arrangers, name);
        }
    }

    ResolvedWork {
        work,
        section,
        movement,
        work_type: root.work_type.clone(),
        work_id: root.id.clone(),
        recording_work_id: leaf.id.clone(),
        composers,
        composer_sort,
        composer_ids,
        lyricists,
        arrangers,
    }
}

/// Classifies a MusicBrainz performance relation into `conductor`,
/// `orchestra`, `ensemble`, `choir`, or `performer`, using `artist.type` and
/// choir attributes when present.
pub fn classify_ensemble_role(
    relation: &str,
    artist_type: &str,
    name: &str,
    attributes: &[&str],
) -> &'static str {
    let lower_rel = relation.trim().to_ascii_lowercase();
    let lower_type = artist_type.trim().to_ascii_lowercase();
    let lower_name = name.trim().to_ascii_lowercase();
    let has_choir_attr = attributes.iter().any(|attr| {
        let a = attr.trim().to_ascii_lowercase();
        a.contains("choir") || a.contains("chorus")
    });
    match lower_rel.as_str() {
        "conductor" | "chief conductor" => "conductor",
        "orchestra" | "performing orchestra" => {
            if lower_type == "choir" || lower_name.contains("choir") || lower_name.contains("chorus") || lower_name.contains("chor ") {
                "choir"
            } else if lower_type == "group" {
                "ensemble"
            } else {
                "orchestra"
            }
        }
        "ensemble" => {
            if lower_type == "choir" { "choir" } else { "ensemble" }
        }
        "choir" | "choir vocals" => "choir",
        "vocal" if has_choir_attr || lower_type == "choir" => "choir",
        _ => "performer",
    }
}

/// Enriches a parsed MusicBrainz `Release` with 3-level work hierarchies and
/// classical performance roles from its recording/work relations, deduplicating
/// work IDs across the album before fetching. Work requests come out of
/// `budget`; the roles need none and are read for every track.
pub fn enrich_release(
    net: &Net,
    release: &mut Release,
    raw: &Value,
    cache: &mut GraphCache,
    budget: &mut Budget<'_>,
) {
    let mut track_idx = 0usize;
    let mut work_results: BTreeMap<String, ResolvedWork> = BTreeMap::new();

    for medium in raw["media"].as_array().into_iter().flatten() {
        for raw_track in medium["tracks"].as_array().into_iter().flatten() {
            let Some(track) = release.tracks.get_mut(track_idx) else {
                break;
            };
            track_idx += 1;
            let recording = &raw_track["recording"];
            let relations = recording["relations"].as_array();
            cache.heard.relations(recording);

            for relation in relations.into_iter().flatten() {
                let rel_type = relation["type"].as_str().unwrap_or_default();
                if rel_type == "performance" {
                    if let Some(work_id) = relation["work"]["id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        let resolved = if let Some(existing) = work_results.get(work_id) {
                            Some(existing.clone())
                        } else if let Ok(Some(found)) = resolve_work_hierarchy(net, work_id, cache, budget) {
                            work_results.insert(work_id.to_string(), found.clone());
                            Some(found)
                        } else {
                            None
                        };
                        if let Some(found) = resolved {
                            if track.work.is_empty() {
                                track.work = found.work;
                                track.section = found.section;
                                track.movement = found.movement;
                                track.work_type = found.work_type;
                                track.work_id = found.work_id;
                                track.recording_work_id = found.recording_work_id;
                                track.composers = found.composers;
                                track.composer_sort = found.composer_sort;
                                track.composer_ids = found.composer_ids;
                                track.lyricists = found.lyricists;
                                track.arrangers = found.arrangers;
                            }
                        }
                    }
                    continue;
                }
                let artist = &relation["artist"];
                let name = relation["target-credit"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| artist["name"].as_str())
                    .unwrap_or_default()
                    .trim();
                if name.is_empty() {
                    continue;
                }
                let artist_type = artist["type"].as_str().unwrap_or_default();
                let attrs: Vec<&str> = relation["attributes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                match classify_ensemble_role(rel_type, artist_type, name, &attrs) {
                    "conductor" => push_unique(&mut track.conductors, name),
                    "orchestra" => push_unique(&mut track.orchestras, name),
                    "ensemble" => push_unique(&mut track.ensembles, name),
                    "choir" => push_unique(&mut track.choirs, name),
                    _ => push_unique(&mut track.performers, &format!("{name} ({rel_type})")),
                }
            }
        }
    }
    release.album_composers = crate::release::rollup_album_composers(&release.tracks);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{Http, Pace, Reply};
    use serde_json::json;
    use std::collections::HashMap;
    use std::time::Duration;

    struct FakeHttp(HashMap<String, Value>);
    impl Http for FakeHttp {
        fn get(&self, url: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            match self.0.get(url) {
                Some(body) => Ok(Reply { status: 200, body: serde_json::to_vec(body).unwrap(), headers: BTreeMap::new() }),
                None => Ok(Reply { status: 404, body: Vec::new(), headers: BTreeMap::new() }),
            }
        }
    }

    #[test]
    fn walks_three_level_work_graph_with_tie_break_composer_inheritance_and_cycle_safety() {
        let leaf_id = "00000000-0000-0000-0000-000000000001";
        let section_id = "00000000-0000-0000-0000-000000000002";
        let root_opera_id = "00000000-0000-0000-0000-000000000003";
        let weak_parent_id = "00000000-0000-0000-0000-000000000004";

        let mut map = HashMap::new();
        map.insert(
            format!("{}/work/{leaf_id}?inc=artist-rels+work-rels+aliases&fmt=json", musicbrainz::API),
            json!({
                "id": leaf_id,
                "title": "No. 1 Duettino",
                "type": "Aria",
                "relations": [
                    { "type": "parts", "direction": "backward", "work": { "id": section_id, "title": "Act I", "type": "" } }
                ]
            }),
        );
        map.insert(
            format!("{}/work/{section_id}?inc=artist-rels+work-rels+aliases&fmt=json", musicbrainz::API),
            json!({
                "id": section_id,
                "title": "Act I",
                "type": "",
                "relations": [
                    { "type": "parts", "direction": "backward", "work": { "id": weak_parent_id, "title": "Collection", "type": "Suite" } },
                    { "type": "parts", "direction": "backward", "work": { "id": root_opera_id, "title": "The Marriage of Figaro", "type": "Opera" } },
                    { "type": "lyricist", "artist": { "id": "l1", "name": "Example Librettist" } }
                ]
            }),
        );
        map.insert(
            format!("{}/work/{root_opera_id}?inc=artist-rels+work-rels+aliases&fmt=json", musicbrainz::API),
            json!({
                "id": root_opera_id,
                "title": "The Marriage of Figaro",
                "type": "Opera",
                "relations": [
                    // Cycle back to leaf must terminate cleanly.
                    { "type": "parts", "direction": "backward", "work": { "id": leaf_id, "title": "No. 1 Duettino", "type": "Aria" } },
                    { "type": "composer", "attributes": ["additional"], "artist": { "id": "c2", "name": "Ignored Additional", "sort-name": "Additional" } },
                    { "type": "composer", "attributes": [], "artist": { "id": "c1", "name": "Wolfgang Amadeus Mozart", "sort-name": "Mozart, Wolfgang Amadeus" } }
                ]
            }),
        );
        fn noop(_: Duration) {}
        let http = FakeHttp(map);
        let pace = Pace::new(Duration::ZERO);
        let net = Net { http: &http, pace: &pace, nap: noop };
        let mut cache = GraphCache::default();

        let never = || false;
        let resolved = resolve_work_hierarchy(&net, leaf_id, &mut cache, &mut Budget::per_release(&never)).unwrap().unwrap();
        assert_eq!(resolved.work, "The Marriage of Figaro");
        assert_eq!(resolved.section, "Act I");
        assert_eq!(resolved.movement, "No. 1 Duettino");
        assert_eq!(resolved.work_type, "Opera");
        assert_eq!(resolved.work_id, root_opera_id);
        assert_eq!(resolved.recording_work_id, leaf_id);
        assert_eq!(resolved.composers, ["Wolfgang Amadeus Mozart"]);
        assert_eq!(resolved.composer_sort, ["Mozart, Wolfgang Amadeus"]);
        assert_eq!(resolved.lyricists, ["Example Librettist"]);
    }

    /// A release of `tracks` tracks, each performing its own work, that
    /// counts the work requests it answers.
    struct BoxSet {
        tracks: usize,
        works: std::sync::atomic::AtomicUsize,
    }
    const BOX_ID: &str = "10000000-0000-0000-0000-000000000000";
    fn work_id(at: usize) -> String {
        format!("20000000-0000-0000-0000-{at:012}")
    }
    impl BoxSet {
        fn new(tracks: usize) -> Self {
            Self { tracks, works: Default::default() }
        }
        fn works(&self) -> usize {
            self.works.load(std::sync::atomic::Ordering::SeqCst)
        }
    }
    fn box_release(tracks: usize) -> Value {
        let tracks: Vec<Value> = (0..tracks)
            .map(|at| json!({"position": at + 1, "title": format!("Part {at}"), "recording": {"id": format!("30000000-0000-0000-0000-{at:012}"),
                "title": format!("Part {at}"), "relations": [{"type": "performance", "work": {"id": work_id(at)}}]}}))
            .collect();
        json!({"id": BOX_ID, "title": "A box", "media": [{"position": 1, "tracks": tracks}]})
    }
    impl Http for BoxSet {
        fn get(&self, url: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            let body = if url.contains("/release/") {
                box_release(self.tracks)
            } else {
                self.works.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let id = url.split("/work/").nth(1).and_then(|rest| rest.split('?').next()).unwrap_or_default();
                json!({"id": id, "title": format!("Work {id}"), "type": "Song", "relations": []})
            };
            Ok(Reply { status: 200, body: serde_json::to_vec(&body).unwrap(), headers: BTreeMap::new() })
        }
    }

    fn load(http: &BoxSet, budget: &mut Budget<'_>) -> Release {
        fn noop(_: Duration) {}
        let pace = Pace::new(Duration::ZERO);
        let net = Net { http, pace: &pace, nap: noop };
        musicbrainz::release_with_works(&net, BOX_ID, &mut GraphCache::default(), budget).unwrap()
    }

    #[test]
    fn a_large_release_spends_a_bounded_number_of_work_requests_and_still_loads() {
        let http = BoxSet::new(300);
        let never = || false;
        let release = load(&http, &mut Budget::per_release(&never));
        assert_eq!(http.works(), RELEASE_WORK_REQUESTS, "asked for {} works", http.works());
        assert_eq!(release.tracks.len(), 300, "the release loads whole");
        assert_eq!(release.tracks[0].work, format!("Work {}", work_id(0)));
        let last = RELEASE_WORK_REQUESTS - 1;
        assert_eq!(release.tracks[last].work, format!("Work {}", work_id(last)));
        assert!(release.tracks[last + 1].work.is_empty(), "what the budget did not reach stays empty");
        assert!(release.tracks[299].work.is_empty());
    }

    #[test]
    fn a_load_nobody_waits_for_stops_at_its_next_work_request() {
        let http = BoxSet::new(300);
        let stopped = || http.works() >= 3;
        let release = load(&http, &mut Budget::per_release(&stopped));
        assert_eq!(http.works(), 3);
        assert_eq!(release.tracks.len(), 300, "the release loads whole");
        assert!(!release.tracks[2].work.is_empty());
        assert!(release.tracks[3].work.is_empty());
    }

    #[test]
    fn a_spent_time_budget_asks_for_no_work_and_still_loads() {
        let http = BoxSet::new(12);
        let never = || false;
        let release = load(&http, &mut Budget::new(100, Duration::ZERO, &never));
        assert_eq!(http.works(), 0);
        assert_eq!(release.tracks.len(), 12);
        assert!(release.tracks.iter().all(|track| track.work.is_empty()));
    }

    /// A release whose every work request is refused with `retry-after`.
    struct Refusing {
        retry: &'static str,
        works: std::sync::atomic::AtomicUsize,
    }
    impl Http for Refusing {
        fn get(&self, url: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            if url.contains("/release/") {
                return Ok(Reply { status: 200, body: serde_json::to_vec(&box_release(3)).unwrap(), headers: BTreeMap::new() });
            }
            self.works.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let headers = BTreeMap::from([("retry-after".to_string(), self.retry.to_string())]);
            Ok(Reply { status: 429, body: Vec::new(), headers })
        }
    }
    static NAPPED_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    fn counted_nap(time: Duration) {
        NAPPED_MS.fetch_add(time.as_millis() as u64, std::sync::atomic::Ordering::SeqCst);
    }

    #[test]
    fn refusals_spend_the_budget_and_no_wait_runs_past_its_time() {
        use std::sync::atomic::Ordering::SeqCst;
        let pace = Pace::new(Duration::ZERO);
        let never = || false;
        let refused = |retry, time| {
            NAPPED_MS.store(0, SeqCst);
            let http = Refusing { retry, works: Default::default() };
            let net = Net { http: &http, pace: &pace, nap: counted_nap };
            let release = musicbrainz::release_with_works(&net, BOX_ID, &mut GraphCache::default(), &mut Budget::new(100, time, &never)).unwrap();
            assert_eq!(release.tracks.len(), 3, "the release loads whole");
            (http.works.load(SeqCst), NAPPED_MS.load(SeqCst))
        };
        assert_eq!(refused("8", Duration::from_secs(5)), (1, 0), "an 8 s wait with 5 s left is not waited, and nothing else is asked");
        assert_eq!(refused("1", Duration::from_secs(60)), (3, 2_000), "three tries for one work, then the budget is spent");
        let http = Refusing { retry: "1", works: Default::default() };
        let net = Net { http: &http, pace: &pace, nap: counted_nap };
        let left = || http.works.load(SeqCst) >= 1;
        let release = musicbrainz::release_with_works(&net, BOX_ID, &mut GraphCache::default(), &mut Budget::new(100, Duration::from_secs(60), &left)).unwrap();
        assert_eq!((release.tracks.len(), http.works.load(SeqCst)), (3, 1), "a load nobody waits for is not retried");
    }

    static STOP_AFTER_NAP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    static NAPPED_BEFORE_STOP_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    fn nap_then_stop(time: Duration) {
        NAPPED_BEFORE_STOP_MS.fetch_add(time.as_millis() as u64, std::sync::atomic::Ordering::SeqCst);
        STOP_AFTER_NAP.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    #[test]
    fn a_wait_told_by_the_server_ends_when_nobody_waits_any_more() {
        use std::sync::atomic::Ordering::SeqCst;
        let pace = Pace::new(Duration::ZERO);
        let http = Refusing { retry: "8", works: Default::default() };
        let net = Net { http: &http, pace: &pace, nap: nap_then_stop };
        let stopped = || STOP_AFTER_NAP.load(SeqCst);
        let release = musicbrainz::release_with_works(&net, BOX_ID, &mut GraphCache::default(), &mut Budget::new(100, Duration::from_secs(60), &stopped)).unwrap();
        assert_eq!(release.tracks.len(), 3);
        assert_eq!((http.works.load(SeqCst), NAPPED_BEFORE_STOP_MS.load(SeqCst)), (1, 100), "the 8 s wait wakes within 0.1 s of the stop");
    }

    /// Answers every request with a release, and counts them all.
    struct Counted(std::sync::atomic::AtomicUsize);
    impl Http for Counted {
        fn get(&self, _: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(Reply { status: 200, body: serde_json::to_vec(&box_release(3)).unwrap(), headers: BTreeMap::new() })
        }
    }

    #[test]
    fn a_release_nobody_waits_for_is_not_asked_for() {
        fn noop(_: Duration) {}
        let pace = Pace::new(Duration::ZERO);
        let http = Counted(Default::default());
        let net = Net { http: &http, pace: &pace, nap: noop };
        let stopped = || true;
        let loaded = musicbrainz::release_with_works(&net, BOX_ID, &mut GraphCache::default(), &mut Budget::per_release(&stopped));
        assert!(matches!(loaded, Err(Failure::Busy(_))), "{loaded:?}");
        assert_eq!(http.0.load(std::sync::atomic::Ordering::SeqCst), 0, "nothing is asked for a load nobody waits for");
    }

    #[test]
    fn walks_no_more_than_six_hops_up() {
        let id = |n: u32| format!("00000000-0000-0000-0000-{n:012}");
        let mut map = HashMap::new();
        for n in 1..=8 {
            map.insert(
                format!("{}/work/{}?inc=artist-rels+work-rels+aliases&fmt=json", musicbrainz::API, id(n)),
                json!({
                    "id": id(n),
                    "title": format!("Work {n}"),
                    "type": "",
                    "relations": [{ "type": "parts", "direction": "backward", "work": { "id": id(n + 1), "title": format!("Work {}", n + 1), "type": "" } }]
                }),
            );
        }
        fn noop(_: Duration) {}
        let http = FakeHttp(map);
        let pace = Pace::new(Duration::ZERO);
        let net = Net { http: &http, pace: &pace, nap: noop };
        let never = || false;
        let resolved = resolve_work_hierarchy(&net, &id(1), &mut GraphCache::default(), &mut Budget::per_release(&never)).unwrap().unwrap();
        assert_eq!(resolved.work, "Work 7", "the performed work and six above it");
    }

    #[test]
    fn classifies_orchestra_ensemble_and_choir_from_artist_type_and_attributes() {
        assert_eq!(classify_ensemble_role("conductor", "Person", "Solti", &[]), "conductor");
        assert_eq!(classify_ensemble_role("orchestra", "Orchestra", "Wiener Philharmoniker", &[]), "orchestra");
        assert_eq!(classify_ensemble_role("orchestra", "Choir", "Chorus", &[]), "choir");
        assert_eq!(classify_ensemble_role("orchestra", "Group", "Quartet", &[]), "ensemble");
        assert_eq!(classify_ensemble_role("vocal", "Person", "Singers", &["choir"]), "choir");
        assert_eq!(classify_ensemble_role("instrument", "Person", "Soloist", &["piano"]), "performer");
    }
}
