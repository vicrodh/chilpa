//! Source library ordering uses the metadata supplied with each entity.
use super::store::{Card, Track};
use crate::library_sources::groups::{differ, release_day};
use crate::TrackRow;
use serde_json::Value;
use std::borrow::Borrow;
use std::cmp::Ordering;

pub(super) fn matches(card: &Card, words: &[String]) -> bool {
    let text = format!("{} {} {}", card.title, card.artist, card.genre).to_lowercase();
    words.iter().all(|word| text.contains(word))
}

fn missing(value: &Value) -> bool {
    value.is_null() || value.as_str().is_some_and(|text| text.trim().is_empty())
}
fn compare(a: &Value, b: &Value, field: &str, descending: bool) -> Ordering {
    compare_values(&a[field], &b[field], descending)
}
/// What is missing goes last both ways; the rest in the direction asked.
fn compare_values(a: &Value, b: &Value, descending: bool) -> Ordering {
    match (missing(a), missing(b)) {
        (true, false) => return Ordering::Greater,
        (false, true) => return Ordering::Less,
        _ => {},
    }
    let value = compare_present(a, b);
    if descending { value.reverse() } else { value }
}
fn compare_present(a: &Value, b: &Value) -> Ordering {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        _ => chilpa_collate::natural(a.as_str().unwrap_or_default(), b.as_str().unwrap_or_default()),
    }
}
/// Whether two of the values that are there at least compare apart: two
/// spellings of one name ("Acme", "acme") are one value.
fn values_differ<V: Borrow<Value>>(values: impl Iterator<Item = V>) -> bool {
    let apart = |a: &Value, b: &Value| match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => a.total_cmp(&b).is_ne(),
        _ => chilpa_collate::natural_folded(a.as_str().unwrap_or_default(), b.as_str().unwrap_or_default()).is_ne(),
    };
    let mut present = values.filter(|value| !missing(value.borrow()));
    present.next().is_some_and(|first| present.any(|value| apart(first.borrow(), value.borrow())))
}
fn field(order: &str) -> &str {
    match order { "added" => "added_at", "updated" => "updated_at", "duration" => "duration_ms", "track-count" => "tracks", "release-date" => "release_date", "release" => "album", _ => order }
}
/// A record's release date, else its year, as one number: "1981" goes
/// with its year, "1981-4-26" before "1981-11-02".
fn released(card: &Card) -> Option<i64> {
    release_day(card.metadata["release_date"].as_str().unwrap_or_default(), card.year)
}
/// An artist or a genre as it is ordered, `None` when the card names none.
fn named(name: &str) -> Option<String> {
    Some(name.trim().to_lowercase()).filter(|name| !name.is_empty())
}
/// The orders `cards` differ by: two of them at least carry different
/// values, so each direction is an order of its own. Default and
/// Alphabetical always are. A field no card carries, or one they all
/// share, is not: the stable sort would keep the source's order both ways.
/// An artist's own shelf is one artist, whatever its years.
pub(super) fn offered_orders(cards: &[Card]) -> Vec<&'static str> {
    const ORDERS: [&str; 9] = ["added", "updated", "track-count", "release", "artist", "label", "genre", "release-date", "duration"];
    let mut offered = vec!["default", "title"];
    offered.extend(ORDERS.into_iter().filter(|order| match *order {
        "artist" => differ(cards.iter().filter_map(|card| named(&card.artist))),
        "genre" => differ(cards.iter().filter_map(|card| named(&card.genre))),
        "release-date" => differ(cards.iter().filter_map(released)),
        _ => values_differ(cards.iter().map(|card| &card.metadata[field(order)])),
    }));
    offered
}
pub(super) fn sort_cards(cards: &mut [Card], order: &str) {
    let descending = order.ends_with(":desc");
    let order = order.split(':').next().unwrap_or_default();
    if order.is_empty() || order == "default" { if descending { cards.reverse(); } return; }
    cards.sort_by(|a, b| {
        let compared = match order {
            // A card that names no artist or genre goes last both ways.
            "artist" | "genre" => {
                let by_artist = order == "artist";
                let (x, y) = if by_artist {
                    let key = |name: &str| {
                        let name = name.trim();
                        (!name.is_empty()).then(|| (chilpa_library::strip_leading_article(name).to_lowercase(), name.to_lowercase()))
                    };
                    (key(&a.artist), key(&b.artist))
                } else {
                    (named(&a.genre).map(|g| (g, String::new())), named(&b.genre).map(|g| (g, String::new())))
                };
                let (Some(x), Some(y)) = (&x, &y) else { return x.is_none().cmp(&y.is_none()) };
                chilpa_collate::natural(&x.0, &y.0).then_with(|| chilpa_collate::natural(&x.1, &y.1)).then_with(|| if by_artist { a.year.cmp(&b.year).then_with(|| chilpa_collate::natural(&a.title, &b.title)) } else { Ordering::Equal })
            }
            "title" => chilpa_collate::natural(&a.title, &b.title),
            "year" => a.year.cmp(&b.year),
            "release-date" => return match (released(a), released(b)) {
                (Some(x), Some(y)) => if descending { y.cmp(&x) } else { x.cmp(&y) },
                (x, y) => x.is_none().cmp(&y.is_none()),
            },
            _ => return compare(&a.metadata, &b.metadata, field(order), descending),
        };
        if descending { compared.reverse() } else { compared }
    });
}
/// What a track says for `order`, as its listing orders it: its own title,
/// artist, record and length, else what its metadata says. Its release
/// date is a number that falls back to its year, as a record's does.
fn track_value(track: &Track, order: &str) -> Value {
    let own = |text: &str| Some(text.trim()).filter(|text| !text.is_empty()).map(Value::from);
    let metadata = &track.metadata;
    match order {
        "title" => own(&track.title),
        // Without a leading article, then by name: "Band" and "The Band" stay apart.
        "artist" => own(&track.artist).map(|_| Value::from(format!("{}\0{}", chilpa_library::strip_leading_article(track.artist.trim()), track.artist.trim()))),
        "release" => own(&track.album),
        "duration" => (track.duration_ms > 0).then(|| Value::from(track.duration_ms)),
        "genre" if missing(&metadata["genre"]) => metadata["genres"].get(0).cloned(),
        "release-date" => return release_day(metadata["release_date"].as_str().unwrap_or_default(), metadata["year"].as_i64().and_then(|year| i32::try_from(year).ok()))
            .map_or(Value::Null, Value::from),
        _ => None,
    }.unwrap_or_else(|| metadata[field(order)].clone())
}
/// What a listing of tracks offers, as `groups::shelf_choices` says of a
/// shelf of records: the orders its tracks differ by, and the groupings
/// that split them in two at least. They name their `listing`: a track
/// list keeps them while it moves to another, and the controls read them
/// only for the listing they show.
fn track_choices(listing: &str, tracks: &[(Track, String)]) -> String {
    const ORDERS: [&str; 7] = ["added", "release", "artist", "label", "genre", "release-date", "duration"];
    let mut orders = vec!["default", "title"];
    orders.extend(ORDERS.into_iter().filter(|order| values_differ(tracks.iter().map(|(track, _)| track_value(track, order)))));
    let rows: Vec<TrackRow> = tracks.iter().map(|(track, art)| super::view::row_of(track, art.clone())).collect();
    let groups: Vec<&str> = ["album", "artist", "name"].into_iter().filter(|group| differ(rows.iter().map(|row| crate::group_of(group, row).to_lowercase()))).collect();
    serde_json::json!({"listing": listing, "orders": orders, "groups": groups}).to_string()
}
/// Listings whose choices are kept at once: a new one past it takes the
/// place of the one asked for longest ago that is not loading.
const KEPT_CHOICES: usize = 64;
/// What listings' controls offer, by listing, and how many times any was
/// asked for.
#[derive(Default)]
pub(crate) struct KeptChoices(std::collections::HashMap<String, Kept>, u64);
/// Choices with the catalog revision they were worked out at, the catalog
/// shelf whose rows they come from and the ask that last read them.
struct Kept { revision: i32, choices: String, shelf: String, asked: u64 }
impl KeptChoices {
    /// What `listing`'s controls offer: `read` works it out from all the
    /// rows of `shelf` once per catalog `revision`, read before the rows,
    /// and typing in its search reads it back. While the listing loads, the
    /// last worked out stands, so neither the menu nor the order moves: its
    /// own, else those of its `other` order variant; one that still holds
    /// what an earlier run read whole is worked out from that. Empty only
    /// when nothing was ever worked out for it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn read(&mut self, catalog: &super::Catalog, listing: &str, other: Option<&str>, shelf: &str, revision: i32, (loading, read_before): (bool, bool), read: impl FnOnce() -> String) -> String {
        self.1 += 1;
        let asked = self.1;
        if let Some(kept) = self.0.get_mut(listing).filter(|kept| loading || kept.revision == revision) {
            kept.asked = asked;
            return kept.choices.clone();
        }
        if loading && !self.0.contains_key(listing) {
            // The same rows under another order offer the same but for the
            // letter a record is filed by.
            if let Some(kept) = other.and_then(|other| self.0.get(other)) { return kept.choices.clone(); }
            if !read_before { return String::new(); }
        }
        if !self.0.contains_key(listing) && self.0.len() >= KEPT_CHOICES {
            let oldest = self.0.iter().filter(|(_, kept)| !catalog.loading(&kept.shelf)).min_by_key(|(_, kept)| kept.asked).map(|(key, _)| key.clone());
            if let Some(oldest) = oldest { self.0.remove(&oldest); }
        }
        let choices = read();
        self.0.insert(listing.to_string(), Kept { revision, choices: choices.clone(), shelf: shelf.to_string(), asked });
        choices
    }
    /// A plugin that goes takes what its listings offered with it.
    pub(crate) fn forget(&mut self, plugin: &str) {
        let prefix = format!("{plugin} ");
        self.0.retain(|_, kept| !kept.shelf.starts_with(&prefix));
    }
}
impl crate::Chilpa {
    /// Route, order, grouping and filter travel together, separated by
    /// U+001F. The rows, and what the listing's controls offer, which the
    /// filter does not change. Only the tracks that hold every word typed
    /// become rows.
    pub fn source_track_entries(&mut self, query: &str) -> (Vec<crate::TrackEntry>, String) {
        let mut parts = query.splitn(4, '\u{1f}');
        let key = parts.next().unwrap_or_default();
        let order = parts.next().unwrap_or_default();
        let group = parts.next().unwrap_or_default();
        let text = parts.next().unwrap_or_default().to_lowercase();
        self.catalog.shelf(key);
        let (revision, loading, read_before) = (self.catalog.revisions().0, self.catalog.loading(key), self.catalog.read_before(key));
        let tracks = self.catalog.shelf_tracks(key);
        let choices = self.sources.choices.read(&self.catalog, key, None, key, revision, (loading, read_before), || track_choices(key, &tracks));
        let base = order.split(':').next().unwrap_or_default();
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut listed: Vec<(Value, TrackRow)> = tracks.iter()
            .filter(|(t, _)| { let line = format!("{} {} {}", t.title, t.artist, t.album).to_lowercase(); words.iter().all(|word| line.contains(word)) })
            .map(|(track, art)| (track_value(track, base), super::view::row_of(track, art.clone()))).collect();
        let descending = order.ends_with(":desc");
        if !matches!(base, "" | "default") { listed.sort_by(|(a, _), (b, _)| compare_values(a, b, descending)); }
        if matches!(base, "" | "default") && descending { listed.reverse(); }
        let rows: Vec<_> = listed.into_iter().map(|(_, row)| row).collect();
        if !matches!(group, "album" | "artist" | "name") { return (rows.into_iter().map(crate::TrackEntry::Track).collect(), choices); }
        let mut keyed: Vec<(String, _)> = rows.into_iter().map(|row| (crate::group_of(group, &row), row)).collect();
        keyed.sort_by(|a, b| {
            let bare = |label: &str| if group == "artist" { chilpa_library::strip_leading_article(label).to_string() } else { label.to_string() };
            chilpa_collate::natural(&bare(&a.0), &bare(&b.0)).then_with(|| chilpa_collate::natural(&a.0, &b.0)).then_with(|| a.0.cmp(&b.0))
        });
        let rows: Vec<_> = keyed.into_iter().map(|(_, row)| row).collect();
        let mut result = Vec::new();
        let mut previous: Option<String> = None;
        for row in rows {
            let label = crate::group_of(group, &row);
            if previous.as_ref().is_none_or(|old| !old.eq_ignore_ascii_case(&label)) {
                result.push(crate::TrackEntry::header(label.clone(), String::new()));
                previous = Some(label);
            }
            result.push(crate::TrackEntry::Track(row));
        }
        (result, choices)
    }
}

/// A read listing of four tracks by one artist, with dates and lengths.
#[cfg(test)]
pub(crate) fn track_listing(key: &str) -> crate::Chilpa {
    use serde_json::json;
    let app = crate::Chilpa::new();
    {
        let mut inner = app.catalog.lock();
        inner.loaded = true;
        let tracks = [
            (-1, "Bravo", 300_000, json!({"release_date": "1981-11-02"})),
            (-2, "alpha", 200_000, json!({"year": 1981})),
            (-3, "Charlie", 0, json!({"release_date": "1981-4-26"})),
            (-4, "Delta", 100_000, json!({"release_date": "1980"})),
        ];
        let ids = tracks.iter().map(|track| track.0).collect();
        for (id, title, duration_ms, metadata) in tracks {
            inner.store.tracks.insert(id, Track { id, path: format!("fixture/track:{id}"), plugin: "fixture".into(), title: title.into(), artist: "Band".into(), duration_ms, metadata, ..Default::default() });
        }
        inner.store.shelves.insert(key.into(), super::store::Shelf { tracks: ids, epoch: 1, read_at: super::now(), ..Default::default() });
    }
    app
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn every_genre_remains_searchable_when_only_the_first_is_displayed() {
        let card = Card { title: "Record".into(), genre: "Rock, Alternative, Pop".into(), ..Default::default() };
        assert!(matches(&card, &["alternative".into()]));
        assert!(matches(&card, &["record".into(), "pop".into()]));
        assert!(!matches(&card, &["jazz".into()]));
    }
    #[test]
    fn sorting_keeps_missing_dates_last_and_reverses_the_source_order() {
        let mut cards = vec![Card { id: -1, metadata: json!({"added_at":20}), ..Default::default() },
            Card { id: -2, ..Default::default() }, Card { id: -3, metadata: json!({"added_at":10}), ..Default::default() }];
        sort_cards(&mut cards, "added:asc");
        assert_eq!(cards.iter().map(|c| c.id).collect::<Vec<_>>(), [-3,-1,-2]);
        sort_cards(&mut cards, "added:desc");
        assert_eq!(cards.iter().map(|c| c.id).collect::<Vec<_>>(), [-1,-3,-2]);
        sort_cards(&mut cards, "default:desc");
        assert_eq!(cards.iter().map(|c| c.id).collect::<Vec<_>>(), [-2,-3,-1]);
    }
    #[test]
    fn a_shelf_offers_only_the_orders_its_cards_differ_by() {
        let card = |id: i64, artist: &str, year: Option<i32>, metadata: serde_json::Value| Card { id, title: format!("Record {id}"), artist: artist.into(), year, metadata, ..Default::default() };
        let artist_page = [card(-1, "Band", Some(1999), json!({"label": "Acme", "duration_ms": 100})), card(-2, "band", None, json!({"label": "acme", "duration_ms": 200})),
            card(-3, "Band", Some(2004), json!({"duration_ms": null}))];
        assert_eq!(offered_orders(&artist_page), ["default", "title", "release-date", "duration"], "one artist, one label, no dates added");
        let favorites = [card(-1, "Band", None, json!({"added_at": 20, "release_date": "2001-02-03"})), card(-2, "Other", None, json!({"added_at": 10, "genre": "rock"}))];
        assert_eq!(offered_orders(&favorites), ["default", "title", "added", "artist"], "one release date is no order");
        assert_eq!(offered_orders(&[]), ["default", "title"]);
    }
    #[test]
    fn a_release_date_falls_back_to_the_year_and_the_unknown_stay_last() {
        let card = |id: i64, year: Option<i32>, date: &str| Card { id, year, metadata: json!({"release_date": date}), ..Default::default() };
        let mut cards = vec![card(-1, Some(1990), ""), card(-2, None, ""), card(-3, Some(1981), "1981-11-02"), card(-4, Some(1981), "1981-04-26")];
        sort_cards(&mut cards, "release-date:asc");
        assert_eq!(cards.iter().map(|c| c.id).collect::<Vec<_>>(), [-4, -3, -1, -2]);
        sort_cards(&mut cards, "release-date:desc");
        assert_eq!(cards.iter().map(|c| c.id).collect::<Vec<_>>(), [-1, -3, -4, -2]);
    }
    #[test]
    fn a_card_without_an_artist_or_a_genre_goes_last_both_ways() {
        let card = |id: i64, artist: &str, genre: &str| Card { id, title: format!("Record {id}"), artist: artist.into(), genre: genre.into(), ..Default::default() };
        let mut cards = vec![card(-1, "", "Rock"), card(-2, "Band", " "), card(-3, "another", "jazz")];
        let mut sorted = |order: &str| { sort_cards(&mut cards, order); cards.iter().map(|c| c.id).collect::<Vec<_>>() };
        assert_eq!(sorted("artist:asc"), [-3, -2, -1]);
        assert_eq!(sorted("artist:desc"), [-2, -3, -1]);
        assert_eq!(sorted("genre:asc"), [-3, -1, -2]);
        assert_eq!(sorted("genre:desc"), [-1, -3, -2]);
    }
    #[test]
    fn a_track_listing_orders_by_what_its_tracks_say_and_offers_only_that() {
        let key = "fixture section:tracks";
        let mut app = track_listing(key);
        let mut listed = |order: &str| {
            let (entries, choices) = app.source_track_entries(&format!("{key}\u{1f}{order}"));
            (entries.into_iter().filter_map(|entry| if let crate::TrackEntry::Track(track) = entry { Some(track.id) } else { None }).collect::<Vec<_>>(), choices)
        };
        let (ids, choices) = listed("title:asc");
        assert_eq!(ids, [-2, -1, -3, -4], "by the track's own title");
        assert_eq!(listed("release-date:asc").0, [-4, -2, -3, -1], "a year alone goes with its year, April before November");
        assert_eq!(listed("duration:desc").0, [-1, -2, -4, -3], "the unknown last");
        let offered: Value = serde_json::from_str(&choices).unwrap();
        assert_eq!(offered, json!({"listing": key, "orders": ["default", "title", "release-date", "duration"], "groups": ["name"]}), "one artist, no record, no date added: nothing that does nothing; and the listing they are of");
        assert!(app.source_track_entries("fixture section:unread").1.is_empty(), "nothing said while the first tracks are on their way");
    }
    #[test]
    fn a_listing_still_loading_says_nothing_of_what_its_first_tracks_differ_by() {
        let key = "fixture section:tracks";
        let mut app = track_listing(key);
        app.catalog.lock().running.insert(super::super::Job::Append(key.into()));
        assert!(app.source_track_entries(key).1.is_empty(), "first tracks on their way: the order kept for it stands");
        app.catalog.lock().running.clear();
        let known = app.source_track_entries(key).1;
        assert!(!known.is_empty(), "once read, known");
        app.catalog.lock().running.insert(super::super::Job::Append(key.into()));
        app.catalog.changed();
        assert_eq!(app.source_track_entries(key).1, known, "loading more keeps what it offered, so its order does not move");
    }
    #[test]
    fn a_listing_an_earlier_run_read_offers_its_choices_while_it_is_read_again() {
        let key = "fixture section:tracks";
        let mut app = track_listing(key);
        {
            let mut inner = app.catalog.lock();
            inner.store.shelves.get_mut(key).unwrap().epoch = 0;
            inner.running.insert(super::super::Job::Shelf(key.into()));
        }
        let offered: Value = serde_json::from_str(&app.source_track_entries(key).1).unwrap();
        assert_eq!(offered["orders"], json!(["default", "title", "release-date", "duration"]), "worked out from what it kept");
    }
    #[test]
    fn typing_in_a_listing_reads_its_choices_back_until_the_catalog_changes() {
        let key = "fixture section:tracks";
        let mut app = track_listing(key);
        let labels = |app: &mut crate::Chilpa, typed: &str| app.source_track_entries(&format!("{key}\u{1f}default:asc\u{1f}\u{1f}{typed}")).1.contains("\"label\"");
        assert!(!labels(&mut app, ""));
        for (id, label) in [(-1, "Acme"), (-2, "Other")] {
            app.catalog.lock().store.tracks.get_mut(&id).unwrap().metadata["label"] = json!(label);
        }
        let (found, choices) = app.source_track_entries(&format!("{key}\u{1f}default:asc\u{1f}\u{1f}brav"));
        assert_eq!((found.len(), choices.contains("\"label\""), labels(&mut app, "bra")), (1, false, false), "a keystroke filters and reads the choices back, unchanged");
        app.catalog.changed();
        assert!(labels(&mut app, "b"), "a new revision reads them again, from every track");
    }
    #[test]
    fn a_full_keep_makes_room_from_the_listing_asked_for_longest_ago_and_never_from_one_that_loads() {
        let key = "fixture section:tracks";
        let mut app = track_listing(key);
        let known = app.source_track_entries(key).1;
        app.catalog.lock().running.insert(super::super::Job::Append(key.into()));
        let others: Vec<String> = (0..KEPT_CHOICES).map(|at| format!("fixture section:other{at}")).collect();
        {
            let mut inner = app.catalog.lock();
            let shelf = inner.store.shelves.get(key).cloned().unwrap();
            for other in &others { inner.store.shelves.insert(other.clone(), shelf.clone()); }
        }
        for other in &others { assert!(!app.source_track_entries(other).1.is_empty(), "{other} is read"); }
        for (id, label) in [(-1, "Acme"), (-2, "Other")] {
            app.catalog.lock().store.tracks.get_mut(&id).unwrap().metadata["label"] = json!(label);
        }
        let labels = |app: &mut crate::Chilpa, listing: &str| app.source_track_entries(listing).1.contains("\"label\"");
        assert_eq!(app.source_track_entries(key).1, known, "past the cap, the listing loading more keeps what it offered, so its menu and order hold");
        assert!(!labels(&mut app, others[KEPT_CHOICES - 2].as_str()), "a new listing past the cap makes room for itself alone, not by dropping every one");
        assert!(labels(&mut app, others[0].as_str()), "the one asked for longest ago made the room: read again, it offers what its tracks differ by now");
    }
    #[test]
    fn numeric_and_text_metadata_have_distinct_ordering() {
        assert_eq!(compare(&json!({"duration_ms":9}), &json!({"duration_ms":100}), "duration_ms", false), Ordering::Less);
        assert_eq!(compare(&json!({"label":"alpha"}), &json!({"label":"Beta"}), "label", false), Ordering::Less);
        assert_eq!(compare(&json!({"release_date":"2020-01-01"}), &json!({"release_date":"2021-01-01"}), "release_date", true), Ordering::Greater);
    }
}
