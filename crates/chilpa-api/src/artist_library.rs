//! I read artist collections off the window thread and retain recent visits.
use crate::library_sources::groups::{self, RecordFacts};
use crate::{Album, Chilpa, QueryWorker, Reader, TrackRow};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const CAPACITY: usize = 16;
const FRESH_FOR: Duration = Duration::from_secs(5);

#[derive(Clone, Default)]
pub(crate) struct Collection {
    pub records: Vec<Album>,
    pub appearances: Vec<Album>,
    pub popular: Vec<TrackRow>,
    pub labels: Vec<String>,
    pub art: String,
    pub genres: Vec<String>,
    pub compositions: usize,
    /// What the shelves order and group the records and appearances by.
    pub facts: HashMap<i64, RecordFacts>,
}
struct Entry {
    collection: Option<Collection>,
    ticket: u64,
    pending: bool,
    touched: Instant,
}
#[derive(Default)]
struct Cache {
    entries: HashMap<String, Entry>,
    next: u64,
}
impl Cache {
    fn ask(&mut self, name: &str, now: Instant) -> (Option<Collection>, Option<u64>) {
        if let Some(entry) = self.entries.get_mut(name) {
            if entry.pending || now.duration_since(entry.touched) < FRESH_FOR {
                return (entry.collection.clone(), None);
            }
        }
        if !self.entries.contains_key(name) && self.entries.len() >= CAPACITY {
            if let Some(oldest) = self.entries.iter().min_by_key(|(_, entry)| entry.touched).map(|(name, _)| name.clone()) {
                self.entries.remove(&oldest);
            }
        }
        self.next = self.next.wrapping_add(1);
        let entry = self.entries.entry(name.into()).or_insert(Entry { collection: None, ticket: 0, pending: false, touched: now });
        entry.ticket = self.next;
        entry.pending = true;
        (entry.collection.clone(), Some(entry.ticket))
    }
    fn finish(&mut self, name: &str, ticket: u64, collection: Collection, now: Instant) -> bool {
        let Some(entry) = self.entries.get_mut(name).filter(|entry| entry.ticket == ticket) else { return false };
        entry.collection = Some(collection);
        entry.pending = false;
        entry.touched = now;
        true
    }
}
#[derive(Default)]
pub(crate) struct ArtistLibrary {
    cache: Arc<Mutex<Cache>>,
    worker: Option<QueryWorker>,
}

pub(crate) fn releases(lib: &chilpa_library::Library, name: &str, appearances: bool) -> Vec<Album> {
    let records = if appearances { lib.albums_appearing(name) }
        else { lib.albums_filtered(chilpa_library::AlbumSort::Year, Some(name), 10_000, 0) }.unwrap_or_default();
    let Some(catalog) = lib.group_artist_versions().then(|| lib.version_catalog().ok()).flatten() else {
        return records.into_iter().map(crate::browse::album_of).collect();
    };
    let ids = catalog.collapse(&records.iter().map(|(album, _)| album.id).collect::<Vec<_>>());
    let mut by_id: HashMap<_, _> = records.into_iter().map(crate::browse::album_of).map(|album| (album.id, album)).collect();
    let missing: Vec<_> = ids.iter().copied().filter(|id| !by_id.contains_key(id)).collect();
    for chunk in missing.chunks(500) {
        by_id.extend(lib.albums_by_ids(chunk).unwrap_or_default().into_iter().map(crate::browse::album_of).map(|album| (album.id, album)));
    }
    ids.into_iter().filter_map(|id| by_id.remove(&id)).collect()
}

/// An artist's shelf of the library as the window draws it: its records in
/// the order and groups asked for, and what its controls offer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShelfRecords {
    pub albums: Vec<Album>,
    pub groups: Vec<(usize, String)>,
    /// `{"orders": [...], "groups": [...]}`; empty while the artist's
    /// records are still being read.
    pub choices: String,
}

/// The orders a shelf offers beside Default and Alphabetical, when its
/// records differ by them.
const ORDERS: [&str; 6] = ["added", "artist", "label", "genre", "release-date", "duration"];

/// What `order` compares a record by, `None` when the record has nothing
/// to compare. Text goes whatever its case.
fn sort_key(order: &str, facts: &RecordFacts) -> Option<(i64, String)> {
    let text = |value: &str| Some(value.trim()).filter(|value| !value.is_empty()).map(|value| (0, value.to_lowercase()));
    let number = |value: i64| Some(value).filter(|value| *value > 0).map(|value| (value, String::new()));
    match order {
        "title" => Some((0, facts.title.to_lowercase())),
        // By the artist's key, then by name: "Band" and "The Band" stay
        // apart. Compared as bytes, as the key is (`by` below).
        "artist" => text(&facts.artist).map(|(_, name)| (0, format!("{}\0{name}", facts.sorted_as()))),
        "added" => number(facts.added_at),
        "label" => text(&facts.label),
        "genre" => text(&facts.genre),
        // The whole date when the files carry one, else the year: "1981"
        // comes before "1981-04-26", and "1981-4-26" before "1981-11-02".
        "release-date" => groups::release_day(&facts.release_date, facts.year).map(|day| (day, String::new())),
        "duration" => number(facts.duration_ms),
        _ => None,
    }
}

/// An artist's records as a shelf of the library asks for them. `order` is
/// "<order>:asc" or "<order>:desc": "default" is the reader's order, newest
/// first, and its other direction reads oldest first; the others sort by
/// what they name, from `known`. A record without the value stays last
/// both ways, as a source's shelf keeps a missing date. An order the shelf
/// does not know keeps the reader's. Only the records whose title holds
/// every word of `filter` stay. The choices are read before the search, so
/// typing does not change them.
pub(crate) fn ordered_artist_records(records: Vec<Album>, known: &HashMap<i64, RecordFacts>, order: &str, group: &str, filter: &str) -> ShelfRecords {
    let mut shelf: Vec<(Album, RecordFacts)> = records.into_iter().map(|album| {
        let facts = known.get(&album.id).cloned()
            .unwrap_or_else(|| RecordFacts { title: album.title.clone(), artist: album.artist.clone(), year: album.year, ..RecordFacts::default() });
        (album, facts)
    }).collect();
    let base = order.split(':').next().unwrap_or_default();
    let by_artist = base == "artist";
    let mut orders = vec!["default", "title"];
    orders.extend(ORDERS.into_iter().filter(|order| groups::differ(shelf.iter().filter_map(|(_, facts)| sort_key(order, facts)))));
    let choices = groups::shelf_choices(orders, shelf.iter().map(|(_, facts)| facts), by_artist);
    let words: Vec<String> = crate::settings_schema::folded(filter).split_whitespace().map(String::from).collect();
    shelf.retain(|(album, _)| { let title = crate::settings_schema::folded(&album.title); words.iter().all(|word| title.contains(word.as_str())) });
    let descending = order.ends_with(":desc");
    let by = |order: &str, a: &RecordFacts, b: &RecordFacts| match (sort_key(order, a), sort_key(order, b)) {
        (Some(x), Some(y)) => {
            let keyed = |x: &(i64, String), y: &(i64, String)| x.0.cmp(&y.0)
                .then_with(|| if order == "artist" { x.1.cmp(&y.1) } else { chilpa_collate::natural(&x.1, &y.1) });
            if descending { keyed(&y, &x) } else { keyed(&x, &y) }
        }
        (x, y) => x.is_none().cmp(&y.is_none()),
    };
    match base {
        "default" | "" => if descending { shelf.reverse(); shelf.sort_by_key(|(album, _)| album.year.is_none()); },
        "artist" => shelf.sort_by(|(_, a), (_, b)| by("artist", a, b).then_with(|| by("release-date", a, b)).then_with(|| by("title", a, b))),
        _ => shelf.sort_by(|(_, a), (_, b)| by(base, a, b)),
    }
    let (albums, groups) = groups::shelf_groups(shelf, group, order);
    ShelfRecords { albums, groups, choices }
}
/// The tracks of an artist: the ones under their name or, for somebody who
/// is only credited with a role, the ones that credit them.
pub(crate) fn performed(lib: &chilpa_library::Library, name: &str) -> crate::Filter {
    let filter = crate::Filter { performer: Some(name.into()), ..Default::default() };
    if lib.browse_tracks(&filter, crate::TrackOrder::Artist, 1).is_ok_and(|rows| !rows.is_empty()) { return filter; }
    crate::Filter { credited: Some(name.into()), ..Default::default() }
}
impl Reader {
    fn artist_collection(&self, name: &str) -> Collection {
        let records = releases(&self.lib, name, false);
        let appearances = releases(&self.lib, name, true);
        let facts = self.shelf_facts(records.iter().chain(&appearances).map(|album| album.id).collect());
        let ids = records.iter().map(|album| album.id).collect::<Vec<_>>();
        let labels = self.lib.albums_labels(&ids).unwrap_or_default();
        let art = self.lib.artist_artwork(name).ok().flatten().filter(|art| !art.is_empty())
            .or_else(|| records.first().or(appearances.first()).map(|album| album.artwork_path.clone())).unwrap_or_default();
        let filter = performed(&self.lib, name);
        let mut popular: Vec<_> = self.lib.browse_tracks(&filter, crate::TrackOrder::Plays, 10).unwrap_or_default().into_iter().map(crate::browse::row_of).collect();
        popular.retain(|track| track.plays > 0);
        if popular.is_empty() { popular = self.lib.browse_tracks(&filter, crate::TrackOrder::Artist, 10).unwrap_or_default().into_iter().map(crate::browse::row_of).collect(); }
        let genres = self.lib.facet_genres(&filter).unwrap_or_default().into_iter().map(|entry| entry.label).take(6).collect();
        let compositions = self.lib.composition_count(name, "").unwrap_or(0);
        Collection { records, appearances, labels, art, popular, genres, compositions, facts }
    }

    /// What an artist's shelves order and group its records by, read for
    /// those records only: when each arrived, how long its present tracks
    /// last, the genre and label most of them carry and its whole release
    /// date, as the Albums screen files a record.
    fn shelf_facts(&self, mut ids: Vec<i64>) -> HashMap<i64, RecordFacts> {
        ids.sort_unstable();
        ids.dedup();
        let lib = &self.lib;
        let (mut genres, mut labels) = (lib.album_primaries_of("genre", &ids).unwrap_or_default(), lib.album_primaries_of("label", &ids).unwrap_or_default());
        let (mut dates, sizes) = (lib.album_release_dates(&ids).unwrap_or_default(), lib.album_sizes_of(&ids).unwrap_or_default());
        lib.album_keys(&ids).unwrap_or_default().into_iter().map(|(id, key)| (id, RecordFacts {
            genre: genres.remove(&id).unwrap_or_default(),
            label: labels.remove(&id).unwrap_or_default(),
            // A year alone is what the record's year already says.
            release_date: dates.remove(&id).filter(|date| date.len() > 4).unwrap_or_default(),
            duration_ms: sizes.get(&id).map_or(0, |(_, duration)| *duration),
            title: key.title, artist: key.artist, artist_key: key.artist_key, year: key.year, added_at: key.added_at,
            ..RecordFacts::default()
        })).collect()
    }
}
impl Chilpa {
    pub fn invalidate_artist_collections(&mut self) { self.artist_library.cache.lock().unwrap().entries.clear(); }

    pub(crate) fn artist_collection(&mut self, name: &str) -> Option<Collection> {
        let name = name.trim();
        if name.is_empty() { return None; }
        let (cached, ticket) = self.artist_library.cache.lock().unwrap().ask(name, Instant::now());
        if let Some(ticket) = ticket {
            if self.artist_library.worker.is_none() { self.artist_library.worker = self.query_worker(); }
            let (cache, catalog, requested_name) = (self.artist_library.cache.clone(), self.catalog.clone(), name.to_string());
            let submitted = self.artist_library.worker.as_ref().is_some_and(|worker| worker.submit(move |reader| {
                let collection = reader.artist_collection(&requested_name);
                if cache.lock().unwrap().finish(&requested_name, ticket, collection, Instant::now()) { catalog.changed(); }
            }));
            if !submitted {
                self.artist_library.worker = None;
                self.artist_library.cache.lock().unwrap().entries.remove(name);
            }
        }
        cached
    }
    #[cfg(test)]
    pub(crate) fn hold_artist_collection(&mut self, name: &str, collection: Collection) {
        let mut cache = self.artist_library.cache.lock().unwrap();
        let (_, ticket) = cache.ask(name, Instant::now());
        assert!(cache.finish(name, ticket.unwrap(), collection, Instant::now()));
    }
    pub fn cached_artist_releases(&mut self, name: &str, appearances: bool) -> Vec<Album> {
        self.artist_collection(name).map(|collection| if appearances { collection.appearances } else { collection.records }).unwrap_or_default()
    }
    /// An artist's Albums or Appears On shelf, in the order and groups asked
    /// for, from the collection read off the window thread.
    pub fn artist_shelf(&mut self, name: &str, appearances: bool, order: &str, group: &str, filter: &str) -> ShelfRecords {
        let Some(collection) = self.artist_collection(name) else { return ShelfRecords::default() };
        let records = if appearances { collection.appearances } else { collection.records };
        ordered_artist_records(records, &collection.facts, order, group, filter)
    }
    pub fn cached_artist_top_tracks(&mut self, name: &str) -> Vec<TrackRow> {
        self.artist_collection(name).map(|collection| collection.popular).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pending_queries_are_shared_and_old_tickets_cannot_replace_a_new_visit() {
        let mut cache = Cache::default();
        let now = Instant::now();
        let (_, ticket) = cache.ask("Band", now);
        assert!(cache.ask("Band", now).1.is_none());
        cache.entries.clear();
        let (_, current) = cache.ask("Band", now);
        assert!(!cache.finish("Band", ticket.unwrap(), Collection::default(), now));
        assert!(cache.finish("Band", current.unwrap(), Collection::default(), now));
        assert!(cache.ask("Band", now).0.is_some());
        assert!(cache.ask("Band", now + FRESH_FOR).1.is_some());
    }
    #[test]
    fn recent_artist_collections_have_a_fixed_capacity() {
        let mut cache = Cache::default();
        let now = Instant::now();
        for index in 0..CAPACITY + 5 { cache.ask(&index.to_string(), now + Duration::from_millis(index as u64)); }
        assert_eq!(cache.entries.len(), CAPACITY);
        assert!(!cache.entries.contains_key("0"));
    }
    fn record(id: i64, title: &str, year: Option<i32>) -> Album {
        Album { id, title: title.into(), artist: "Band".into(), year, track_count: 0, artwork_path: String::new(), play_count: 0, explicit: None, ai_generated: None }
    }
    fn ids(records: Vec<Album>) -> Vec<i64> { records.into_iter().map(|album| album.id).collect() }
    /// The shelf's records in `order`, with what the library knows of them.
    fn shelf(records: &[Album], known: &HashMap<i64, RecordFacts>, order: &str) -> Vec<i64> {
        ids(ordered_artist_records(records.to_vec(), known, order, "", "").albums)
    }
    fn facts(album: &Album, added_at: i64, label: &str, genre: &str, release_date: &str, duration_ms: i64) -> (i64, RecordFacts) {
        (album.id, RecordFacts { title: album.title.clone(), artist: album.artist.clone(), year: album.year, added_at, label: label.into(),
            genre: genre.into(), release_date: release_date.into(), duration_ms, ..RecordFacts::default() })
    }
    #[test]
    fn an_artist_shelf_follows_the_order_and_direction_it_is_given() {
        // As the reader gives them: newest first.
        let records = vec![record(2020, "Crest", Some(2020)), record(2010, "Arrival", Some(2010)), record(1999, "bloom", Some(1999))];
        let none = HashMap::new();
        assert_eq!(shelf(&records, &none, "default:asc"), [2020, 2010, 1999]);
        assert_eq!(shelf(&records, &none, "default:desc"), [1999, 2010, 2020]);
        assert_eq!(shelf(&records, &none, "release-date:asc"), [1999, 2010, 2020]);
        assert_eq!(shelf(&records, &none, "release-date:desc"), [2020, 2010, 1999]);
        assert_eq!(shelf(&records, &none, "title:asc"), [2010, 1999, 2020], "alphabetical, whatever the case");
        assert_eq!(shelf(&records, &none, "title:desc"), [2020, 1999, 2010]);
    }
    #[test]
    fn every_order_of_a_library_shelf_reorders_by_what_the_library_knows() {
        // As the reader gives them: newest first. Bloom and Arrival came out the same year.
        let mut records = vec![record(1, "Crest", Some(1990)), record(2, "Bloom", Some(1981)), record(3, "Arrival", Some(1981)), record(4, "Demos", None)];
        records[3].artist = "Band and Guest".into();
        let known: HashMap<i64, RecordFacts> = [
            facts(&records[0], 300, "Zebra", "rock", "", 2_400_000),
            facts(&records[1], 100, "acme", "Jazz", "1981-11-02", 3_000_000),
            facts(&records[2], 200, "", "", "1981-04-26", 1_800_000),
            facts(&records[3], 0, "Acme", "", "", 0),
        ].into_iter().collect();
        for (order, up, down) in [
            ("added", [2, 3, 1, 4], [1, 3, 2, 4]),
            ("label", [2, 4, 1, 3], [1, 2, 4, 3]),
            ("genre", [2, 1, 3, 4], [1, 2, 3, 4]),
            ("release-date", [3, 2, 1, 4], [1, 2, 3, 4]),
            ("duration", [3, 1, 2, 4], [2, 1, 3, 4]),
            // One artist and a guest: inside the artist, by release date.
            ("artist", [3, 2, 1, 4], [4, 1, 2, 3]),
        ] {
            assert_eq!(shelf(&records, &known, &format!("{order}:asc")), up, "{order} going up, the unknown last");
            assert_eq!(shelf(&records, &known, &format!("{order}:desc")), down, "{order} going down, the unknown still last");
        }
    }
    #[test]
    fn an_order_the_shelf_does_not_know_keeps_the_reader_s() {
        let records = vec![record(2020, "Crest", Some(2020)), record(2010, "Arrival", Some(2010)), record(1999, "bloom", Some(1999))];
        for order in ["updated:desc", "track-count:asc", "added:desc", "label:asc", "duration:desc"] {
            assert_eq!(shelf(&records, &HashMap::new(), order), [2020, 2010, 1999], "{order}: nothing known to order by");
        }
    }
    #[test]
    fn a_record_without_a_year_stays_last_in_both_directions() {
        let none = HashMap::new();
        let reader = vec![record(2020, "Crest", Some(2020)), record(1999, "Bloom", Some(1999)), record(0, "Demos", None)];
        assert_eq!(shelf(&reader, &none, "default:desc"), [1999, 2020, 0]);
        let unordered = vec![record(0, "Demos", None), record(2020, "Crest", Some(2020)), record(1999, "Bloom", Some(1999))];
        assert_eq!(shelf(&unordered, &none, "release-date:asc"), [1999, 2020, 0]);
        assert_eq!(shelf(&unordered, &none, "release-date:desc"), [2020, 1999, 0]);
    }
    #[test]
    fn a_library_shelf_offers_the_orders_and_groupings_its_records_differ_by() {
        let records = vec![record(1, "Crest", Some(1989)), record(2, "Bloom", Some(1981)), record(3, "Arrival", Some(1984))];
        let known: HashMap<i64, RecordFacts> = [facts(&records[0], 300, "Acme", "", "", 2_400_000), facts(&records[1], 100, "acme", "", "", 0),
            facts(&records[2], 200, "", "", "", 0)].into_iter().collect();
        let offered: serde_json::Value = serde_json::from_str(&ordered_artist_records(records.clone(), &known, "default:asc", "", "").choices).unwrap();
        // One artist, one label, no genre, one duration: the arrow would do nothing.
        assert_eq!(offered["orders"], serde_json::json!(["default", "title", "added", "release-date"]));
        assert_eq!(offered["groups"], serde_json::json!(["letter", "year"]), "one artist, one decade");
        let searched = ordered_artist_records(records, &known, "default:asc", "", "crest");
        assert_eq!((ids(searched.albums), searched.choices.contains("added")), (vec![1], true), "the search does not change what is offered");
    }
    #[test]
    fn a_read_shelf_without_records_still_offers_its_orders() {
        let empty: serde_json::Value = serde_json::from_str(&ordered_artist_records(Vec::new(), &HashMap::new(), "label:asc", "decade", "").choices).unwrap();
        assert_eq!(empty, serde_json::json!({"orders": ["default", "title"], "groups": []}), "no records, still a known shelf");
        assert!(ShelfRecords::default().choices.is_empty(), "one not read yet says nothing: `artist_shelf` gives it while the collection is on its way");
    }
    #[test]
    fn the_search_keeps_the_records_whose_title_holds_every_word() {
        let records = vec![record(1, "Live at Wembley", Some(1986)), record(2, "Wembley Demos", None), record(3, "Naïve Live", Some(2001))];
        let found = |filter: &str| ids(ordered_artist_records(records.clone(), &HashMap::new(), "default:asc", "", filter).albums);
        assert_eq!(found("live WEMBLEY"), [1], "every word, whatever its case");
        assert_eq!(found("naive"), [3], "accents do not count");
        assert_eq!(found("Naïve"), [3]);
        assert_eq!(found(" "), [1, 2, 3], "only spaces keep every record");
    }
    #[test]
    fn release_dates_compare_by_their_parts_and_a_year_alone_goes_with_its_year() {
        let records = vec![record(1, "Late", Some(1981)), record(2, "Early", Some(1981)), record(3, "Plain", Some(1981)), record(4, "Before", Some(1980))];
        let known: HashMap<i64, RecordFacts> = [facts(&records[0], 0, "", "", "1981-11-02", 0), facts(&records[1], 0, "", "", "1981-4-26", 0),
            facts(&records[2], 0, "", "", "", 0), facts(&records[3], 0, "", "", "1980-12-31", 0)].into_iter().collect();
        assert_eq!(shelf(&records, &known, "release-date:asc"), [4, 3, 2, 1], "April before November, the year alone before its days");
        assert_eq!(shelf(&records, &known, "release-date:desc"), [1, 2, 3, 4]);
    }
    #[test]
    fn a_library_shelf_s_groups_run_as_its_records_do_and_the_unknown_go_last() {
        // As the reader gives them: newest first, the yearless last.
        let records = vec![record(4, "Dusk", Some(2019)), record(1, "Crest", Some(2012)), record(3, "Bloom", Some(1994)), record(2, "Arrival", None)];
        let grouped = |order: &str| {
            let shelf = ordered_artist_records(records.clone(), &HashMap::new(), order, "decade", "");
            (ids(shelf.albums), shelf.groups.into_iter().map(|(at, label)| format!("{at} {label}")).collect::<Vec<_>>())
        };
        let labels = |labels: [&str; 3]| labels.map(String::from).to_vec();
        assert_eq!(grouped("default:asc"), (vec![4, 1, 3, 2], labels(["0 2010s", "2 1990s", "3 Unknown year"])), "newest first, as the records come");
        assert_eq!(grouped("default:desc"), (vec![3, 1, 4, 2], labels(["0 1990s", "1 2010s", "3 Unknown year"])), "oldest first, as the records turned");
        assert_eq!(grouped("release-date:asc"), (vec![3, 1, 4, 2], labels(["0 1990s", "1 2010s", "3 Unknown year"])), "any other order along its arrow");
        assert_eq!(grouped("title:desc"), (vec![4, 1, 3, 2], labels(["0 2010s", "2 1990s", "3 Unknown year"])));
    }
    #[test]
    fn an_artist_s_records_carry_what_the_library_knows_of_them() {
        let lib = chilpa_library::Library::in_memory().unwrap();
        let source = lib.source_id("local", "default").unwrap();
        lib.connection().execute_batch("INSERT INTO albums(id, title, album_artist, year) VALUES (1, 'Crest', 'Band', 1981), (2, 'Bloom', 'Band', 1990);").unwrap();
        for (id, album, label, date, duration, added) in [(1, 1, "Acme", Some("1981-04-26"), 1000, 50), (2, 1, "Acme", Some("1981-04-26"), 2000, 60), (3, 2, "Zebra", None, 4000, 70)] {
            lib.connection().execute("INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, label, release_date, duration_ms, added_at)
                VALUES (?1, ?2, ?3, 'Track', 'Band', ?4, ?5, ?6, ?7, ?8)", rusqlite::params![id, source, format!("/{id}.flac"), album, label, date, duration, added]).unwrap();
        }
        lib.set_track_genres(3, &["Jazz".into()]).unwrap();
        let collection = Reader::of(lib).artist_collection("Band");
        assert_eq!(ids(collection.records.clone()), [2, 1], "newest first");
        let read = |id: i64| collection.facts.get(&id).map(|facts| (facts.added_at, facts.label.clone(), facts.genre.clone(), facts.release_date.clone(), facts.duration_ms));
        assert_eq!(read(1), Some((60, "Acme".to_string(), String::new(), "1981-04-26".to_string(), 3000)));
        assert_eq!(read(2), Some((70, "Zebra".to_string(), "Jazz".to_string(), String::new(), 4000)), "a year alone is the record's year");
        assert_eq!(ids(ordered_artist_records(collection.records.clone(), &collection.facts, "label:asc", "", "").albums), [1, 2]);
    }
}
