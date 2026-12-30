//! Records grouped by more than their letter or their artist: by year,
//! decade, genre, label, composer, quality, source or when they arrived, the
//! dimensions the library's columns and filters already have. A record goes
//! to one group only: the value most of its tracks carry. The groups come in
//! their own order (newest year first, the best quality first, the rest by
//! name, what is not known last); inside each, the order asked for.

use super::SourceIndex;
use crate::albums_view::AlbumsFound;
use std::collections::HashMap;
use chilpa_library::release_kind::release_kind;

/// What a grid of records is grouped by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlbumGroup {
    None,
    Letter,
    Artist,
    Year,
    Decade,
    Genre,
    Label,
    Composer,
    Quality,
    Source,
    Added,
    /// Album, EP, single, live, compilation or soundtrack.
    Kind,
    Plays,
}

impl AlbumGroup {
    pub fn from_name(name: &str) -> Self {
        match name {
            "letter" => Self::Letter,
            "artist" => Self::Artist,
            "year" => Self::Year,
            "decade" => Self::Decade,
            "genre" => Self::Genre,
            "label" => Self::Label,
            "composer" => Self::Composer,
            "quality" => Self::Quality,
            "source" => Self::Source,
            "added" => Self::Added,
            "type" => Self::Kind,
            "plays" => Self::Plays,
            _ => Self::None,
        }
    }
}

/// A group's place among the others, then its name: what is not known goes
/// last, a number in its own direction, a name by its letters.
type Rank = (u8, i64, String);

/// The group a record goes to, and where that group goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Filed {
    pub rank: Rank,
    pub label: String,
}

fn named(name: &str, missing: String) -> Filed {
    let name = name.trim();
    if name.is_empty() {
        Filed { rank: (1, 0, String::new()), label: missing }
    } else {
        Filed { rank: (0, 0, name.to_lowercase()), label: name.to_string() }
    }
}

fn year(year: Option<i32>, decade: bool) -> Filed {
    match year.filter(|y| *y > 0) {
        Some(y) if decade => { let d = y.div_euclid(10) * 10; Filed { rank: (0, -(d as i64), String::new()), label: format!("{d}s") } }
        Some(y) => Filed { rank: (0, -(y as i64), String::new()), label: y.to_string() },
        None => Filed { rank: (1, 0, String::new()), label: chilpa_i18n::t("Unknown year") },
    }
}

/// A tier as `quality::Tier::rank` numbers it: 4 DSD down to 1 lossy.
fn quality(rank: i32) -> Filed {
    let label = match rank {
        4 => "DSD".to_string(),
        3 => chilpa_i18n::t("Hi-Res"),
        2 => chilpa_i18n::t("Lossless"),
        1 => chilpa_i18n::t("Lossy"),
        _ => return Filed { rank: (1, 0, String::new()), label: chilpa_i18n::t("Unknown quality") },
    };
    Filed { rank: (0, -(rank as i64), String::new()), label }
}

const DAY: i64 = 86_400;

/// When a record arrived, in spans that grow with age, then by year.
fn added(at: i64, now: i64) -> Filed {
    if at <= 0 { return Filed { rank: (1, 0, String::new()), label: chilpa_i18n::t("Unknown date") }; }
    let age = now.saturating_sub(at);
    let span = |n: i64, label: String| Filed { rank: (0, n, String::new()), label };
    if age < 7 * DAY { return span(0, chilpa_i18n::t("This week")); }
    if age < 31 * DAY { return span(1, chilpa_i18n::t("This month")); }
    if age < 92 * DAY { return span(2, chilpa_i18n::t("Last 3 months")); }
    if age < 365 * DAY { return span(3, chilpa_i18n::t("Last 12 months")); }
    let (year, _, _) = chilpa_listening::period::civil_from_days(at.div_euclid(DAY));
    Filed { rank: (0, 10_000 - year, String::new()), label: year.to_string() }
}

/// I keep two bucket keys per item for the index's lifetime. The temporary
/// map has one entry per record or standalone track and is dropped here.
pub(super) fn classify(items: &mut [super::SourceItem]) {
    let key = |item: &super::SourceItem| (item.album, if item.album == 0 { item.track } else { 0 });
    let mut records: HashMap<(i64, i64), (usize, i64, usize, usize, i32)> = HashMap::new();
    for (at, item) in items.iter().enumerate() {
        let rank = match item.tier { "dsd" => 4, "hires" => 3, "lossless" => 2, "lossy" => 1, _ => 0 };
        let record = records.entry(key(item)).or_insert((0, 0, at, at, 0));
        record.0 += item.tracks;
        record.1 += item.duration_ms as i64;
        if !item.release_type.is_empty() { record.3 = at; }
        record.4 = record.4.max(rank);
    }
    let kinds: HashMap<(i64, i64), (&'static str, i32)> = records.into_iter().map(|(id, (tracks, duration, first, stated, rank))| {
        let item = &items[first];
        let stated = &items[stated].release_type;
        let kind = if stated.is_empty() && item.album_title.is_empty() && (item.album == 0 || tracks == 0) { "" }
            else { release_kind(stated, &item.album_title, &item.album_artist, tracks, duration) };
        (id, (kind, rank))
    }).collect();
    for item in items {
        let (kind, rank) = kinds[&key(item)];
        item.folded.release_kind = kind;
        item.folded.quality = rank;
    }
}

fn kind(kind: &str) -> Filed {
    let (rank, label) = match kind {
        "album" => (0, chilpa_i18n::t("Albums")),
        "ep" => (1, chilpa_i18n::t("EPs")),
        "single" => (2, chilpa_i18n::t("Singles")),
        "live" => (3, chilpa_i18n::t("Live")),
        "compilation" => (4, chilpa_i18n::t("Compilations")),
        "soundtrack" => (5, chilpa_i18n::t("Soundtracks")),
        _ => return Filed { rank: (1, 0, String::new()), label: chilpa_i18n::t("Unknown release type") },
    };
    Filed { rank: (0, rank, String::new()), label }
}

/// What each record is known by, for the groupings that read the records
/// and the orders of a shelf.
#[derive(Clone, Default)]
pub(crate) struct RecordFacts {
    pub title: String,
    pub artist: String,
    /// Where the artist sorts: the library's key for them, empty when
    /// nobody looked it up (`sorted_as`).
    pub artist_key: String,
    pub year: Option<i32>,
    pub genre: String,
    pub label: String,
    pub composer: String,
    pub quality: i32,
    pub source: String,
    pub added_at: i64,
    pub plays: i64,
    /// I use the shared release kind, or an empty key without record data.
    pub kind: &'static str,
    /// The whole date its files say it came out ("1981-04-26"), if any.
    pub release_date: String,
    pub duration_ms: i64,
}

impl RecordFacts {
    /// Where the artist sorts: the library's key, or the rule for a name
    /// with no sort tag.
    pub(crate) fn sorted_as(&self) -> String {
        if self.artist_key.is_empty() { chilpa_library::default_key(self.artist.trim()) } else { self.artist_key.clone() }
    }
}

/// The integrated records' facts, from their items: the most common value
/// among a record's items, its best quality and its newest arrival.
pub(crate) fn source_facts(index: &SourceIndex, names: &HashMap<String, String>) -> HashMap<i64, RecordFacts> {
    fn most(counts: HashMap<String, usize>) -> String {
        let mut counts: Vec<(String, usize)> = counts.into_iter().collect();
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| chilpa_collate::natural(&a.0, &b.0)));
        counts.into_iter().next().map(|(name, _)| name).unwrap_or_default()
    }
    let mut votes: HashMap<i64, [HashMap<String, usize>; 3]> = HashMap::new();

    let mut facts: HashMap<i64, RecordFacts> = HashMap::new();
    for item in index.items.iter().filter(|item| item.album != 0) {
        let fact = facts.entry(item.album).or_insert_with(|| RecordFacts {
            title: item.album_title.clone(), artist: item.album_artist.clone(), year: item.year,
            source: names.get(&item.source_key()).cloned().unwrap_or_else(|| item.plugin.clone()), ..RecordFacts::default()
        });
        fact.kind = item.folded.release_kind;
        fact.quality = item.folded.quality;
        fact.added_at = fact.added_at.max(item.added_at);
        let vote = votes.entry(item.album).or_default();
        for (at, value) in [item.genres.first(), Some(&item.label), item.composers.first()].into_iter().enumerate() {
            if let Some(value) = value.filter(|v| !v.trim().is_empty()) { *vote[at].entry(value.clone()).or_default() += 1; }
        }
    }
    for (album, [genres, labels, composers]) in votes {
        if let Some(fact) = facts.get_mut(&album) {
            fact.genre = most(genres);
            fact.label = most(labels);
            fact.composer = most(composers);
        }
    }
    facts
}

/// The group of one record.
pub(crate) fn file(group: AlbumGroup, facts: &RecordFacts, by_artist: bool, now: i64) -> Filed {
    match group {
        AlbumGroup::Letter => {
            let letter = if by_artist { chilpa_library::letter_of_key(&facts.sorted_as()) } else { chilpa_library::letter_of(&facts.title) };
            Filed { rank: (0, 0, letter.clone()), label: letter }
        }
        AlbumGroup::Artist => {
            let mut filed = named(&facts.artist, chilpa_i18n::t("Unknown artist"));
            // Ranked by the artist's sort key, then by name, under the name.
            if filed.rank.0 == 0 {
                filed.rank.2 = format!("{}\0{}", facts.sorted_as(), filed.rank.2);
            }
            filed
        }
        AlbumGroup::Year => year(facts.year, false),
        AlbumGroup::Decade => year(facts.year, true),
        AlbumGroup::Genre => named(&facts.genre, chilpa_i18n::t("No genre")),
        AlbumGroup::Label => named(&facts.label, chilpa_i18n::t("No label")),
        AlbumGroup::Composer => named(&facts.composer, chilpa_i18n::t("No composer")),
        AlbumGroup::Quality => quality(facts.quality),
        AlbumGroup::Source => named(&facts.source, chilpa_i18n::t("Unknown source")),
        AlbumGroup::Added => added(facts.added_at, now),
        AlbumGroup::Kind => kind(facts.kind),
        AlbumGroup::Plays => super::plays::file(facts.plays),
        AlbumGroup::None => Filed { rank: (0, 0, String::new()), label: String::new() },
    }
}

/// Records in the order they came, put in their groups. `turned` reverses
/// the groups of an order about names (from Z), as the letter and artist
/// groups always did.
pub(crate) fn arrange(filed: Vec<(Filed, i64)>, group: AlbumGroup, turned: bool) -> AlbumsFound {
    let mut filed = filed;
    let by_name = matches!(group, AlbumGroup::Letter | AlbumGroup::Artist);
    // Stable: what shares a group stays in the order it came in.
    if by_name && turned {
        filed.sort_by(|a, b| b.0.rank.cmp(&a.0.rank));
    } else {
        filed.sort_by(|a, b| a.0.rank.cmp(&b.0.rank));
    }
    runs(filed)
}

/// A shelf's records in the order they came, in groups that run as the
/// records do. Under Default the records keep the source's or the
/// reader's own order, whatever its direction, so a year or a decade comes
/// where its first record does. Any other order runs its groups along its
/// arrow: from A and from the oldest year going up, the other way going
/// down. What is not known stays last under its own name, as on the Albums
/// screen.
pub(crate) fn arrange_toward(mut filed: Vec<(Filed, i64)>, group: AlbumGroup, order: &str) -> AlbumsFound {
    let dated = matches!(group, AlbumGroup::Year | AlbumGroup::Decade);
    if dated && matches!(order.split(':').next(), Some("default" | "") | None) {
        let mut first: HashMap<Rank, usize> = HashMap::new();
        for (at, (named, _)) in filed.iter().enumerate() { first.entry(named.rank.clone()).or_insert(at); }
        filed.sort_by_key(|(named, _)| (named.rank.0, first[&named.rank]));
        return runs(filed);
    }
    // A year's rank counts down from the newest, so going up turns it.
    let turned = order.ends_with(":desc") != dated;
    filed.sort_by(|(a, _), (b, _)| a.rank.0.cmp(&b.rank.0).then_with(|| {
        let known = (a.rank.1, &a.rank.2).cmp(&(b.rank.1, &b.rank.2));
        if turned { known.reverse() } else { known }
    }));
    runs(filed)
}

/// The groupings a shelf of records offers, by the names its controls keep.
const SHELF_GROUPS: [(&str, AlbumGroup); 4] = [("letter", AlbumGroup::Letter), ("artist", AlbumGroup::Artist), ("year", AlbumGroup::Year), ("decade", AlbumGroup::Decade)];

/// Whether two of the values at least differ.
pub(crate) fn differ<T: PartialEq>(mut values: impl Iterator<Item = T>) -> bool {
    values.next().is_some_and(|first| values.any(|value| value != first))
}

/// When a record or a track came out, as one number that sorts it
/// (19810426): its date when it is one, else its year alone (19810000),
/// which goes with that year and before its days.
pub(crate) fn release_day(date: &str, year: Option<i32>) -> Option<i64> {
    chilpa_library::release_date_parts(date).map(|(y, m, d)| (i64::from(y), i64::from(m), i64::from(d)))
        .or_else(|| year.filter(|year| *year > 0).map(|year| (i64::from(year), 0, 0)))
        .map(|(y, m, d)| y * 10_000 + m * 100 + d)
}

/// What a shelf's controls offer, as JSON: the `orders` its records
/// differ by, as the shelf worked them out, and the `groups` that split
/// them in two at least. A shelf without records offers its orders and no
/// group. A shelf whose records are still to come says nothing instead (an
/// empty string, from its caller): its controls keep the order and
/// grouping kept for it until they are known.
pub(crate) fn shelf_choices<I>(orders: Vec<&str>, facts: I, by_artist: bool) -> String
where I: Iterator + Clone, I::Item: std::borrow::Borrow<RecordFacts> {
    use std::borrow::Borrow;
    let groups: Vec<&str> = SHELF_GROUPS.into_iter()
        .filter(|(_, group)| differ(facts.clone().map(|record| file(*group, Borrow::<RecordFacts>::borrow(&record), by_artist, 0).rank)))
        .map(|(name, _)| name).collect();
    serde_json::json!({"orders": orders, "groups": groups}).to_string()
}

/// A shelf's records, already in `order`, in the groups `group` names (a
/// letter, an artist, a year or a decade) as `arrange_toward` lays them;
/// any other name leaves them as they are. The letter of an order by
/// artist is the artist's, as on the Albums screen.
pub(crate) fn shelf_groups(shelf: Vec<(crate::Album, RecordFacts)>, group: &str, order: &str) -> (Vec<crate::Album>, Vec<(usize, String)>) {
    let Some((_, kind)) = SHELF_GROUPS.into_iter().find(|(name, _)| *name == group) else {
        return (shelf.into_iter().map(|(album, _)| album).collect(), Vec::new());
    };
    let by_artist = order.split(':').next() == Some("artist");
    let filed = shelf.iter().enumerate().map(|(at, (_, facts))| (file(kind, facts, by_artist, 0), at as i64)).collect();
    let found = arrange_toward(filed, kind, order);
    let mut slots: Vec<Option<crate::Album>> = shelf.into_iter().map(|(album, _)| Some(album)).collect();
    (found.ids.iter().filter_map(|at| slots.get_mut(*at as usize).and_then(Option::take)).collect(), found.groups)
}

/// Records already in their groups' order, each group named where it starts.
fn runs(filed: Vec<(Filed, i64)>) -> AlbumsFound {
    let mut found = AlbumsFound::default();
    let mut last: Option<Rank> = None;
    for (at, (named, id)) in filed.into_iter().enumerate() {
        if last.as_ref() != Some(&named.rank) {
            last = Some(named.rank);
            found.groups.push((at, named.label));
        }
        found.ids.push(id);
    }
    found
}

impl crate::Reader {
    /// Records in the order they came, grouped. The library's own are read
    /// for what the grouping needs; the integrated ones come with the index.
    pub(crate) fn album_groups(&self, ids: Vec<i64>, group: AlbumGroup, by_artist: bool, turned: bool, index: &SourceIndex) -> AlbumsFound {
        if group == AlbumGroup::None { return AlbumsFound { ids, groups: Vec::new() }; }
        if group == AlbumGroup::Plays { return super::plays::albums(&self.lib, ids, index); }
        let mut names: HashMap<String, String> = self.lib.facet_sources().unwrap_or_default().into_iter().map(|s| (s.key, s.label)).collect();
        names.insert("local:default".into(), chilpa_i18n::t("Local library"));
        names.extend(index.sources.iter().map(|s| (s.key.clone(), s.label.clone())));
        let local: Vec<i64> = ids.iter().copied().filter(|id| *id > 0).collect();
        let mut facts = source_facts(index, &names);
        if matches!(group, AlbumGroup::Artist | AlbumGroup::Letter) && !facts.is_empty() {
            let artists = self.lib.artist_keys().unwrap_or_default();
            for fact in facts.values_mut() { fact.artist_key = artists.key(&fact.artist); }
        }
        let keys = self.lib.album_keys(&local).unwrap_or_default();
        let primaries = match group {
            AlbumGroup::Genre => self.lib.album_primaries("genre"),
            AlbumGroup::Label => self.lib.album_primaries("label"),
            AlbumGroup::Composer => self.lib.album_primaries("composer"),
            AlbumGroup::Source => self.lib.album_primaries("source"),
            _ => Ok(HashMap::new()),
        }.unwrap_or_default();
        let sizes = if group == AlbumGroup::Kind { self.lib.album_sizes().unwrap_or_default() } else { HashMap::new() };
        let mut best: HashMap<i64, i32> = HashMap::new();
        if group == AlbumGroup::Quality {
            for (album, path, codec, bits, rate) in self.lib.album_files().unwrap_or_default() {
                let rank = crate::quality::Quality::of_track(&path, codec.as_deref(), bits, rate).tier.rank();
                let held = best.entry(album).or_default();
                *held = (*held).max(rank);
            }
        }
        for (id, key) in keys {
            let value = primaries.get(&id).cloned().unwrap_or_default();
            let (tracks, duration) = sizes.get(&id).copied().unwrap_or((0, 0));
            facts.insert(id, RecordFacts {
                kind: release_kind("", &key.title, &key.artist, tracks, duration),
                title: key.title, artist: key.artist, artist_key: key.artist_key, year: key.year, added_at: key.added_at,
                quality: best.get(&id).copied().unwrap_or(0),
                plays: 0,
                genre: if group == AlbumGroup::Genre { value.clone() } else { String::new() },
                label: if group == AlbumGroup::Label { value.clone() } else { String::new() },
                composer: if group == AlbumGroup::Composer { value.clone() } else { String::new() },
                source: if group == AlbumGroup::Source { names.get(&value).cloned().unwrap_or(value) } else { String::new() },
                ..RecordFacts::default()
            });
        }
        let now = crate::now_unix();
        let blank = RecordFacts::default();
        let filed = ids.into_iter().map(|id| (file(group, facts.get(&id).unwrap_or(&blank), by_artist, now), id)).collect();
        arrange(filed, group, turned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(title: &str, year: Option<i32>, genre: &str, quality: i32, added_at: i64) -> RecordFacts {
        RecordFacts { title: title.into(), artist: "Band".into(), year, genre: genre.into(), quality, added_at, ..RecordFacts::default() }
    }

    #[test]
    fn years_and_decades_come_newest_first_and_the_unknown_last() {
        let records = [(1, facts("A", Some(1994), "", 0, 0)), (2, facts("B", None, "", 0, 0)), (3, facts("C", Some(2001), "", 0, 0)), (4, facts("D", Some(1999), "", 0, 0))];
        let decades = arrange(records.iter().map(|(id, f)| (file(AlbumGroup::Decade, f, false, 0), *id)).collect(), AlbumGroup::Decade, false);
        assert_eq!(decades.ids, [3, 1, 4, 2]);
        assert_eq!(decades.groups.iter().map(|(_, l)| l.as_str()).collect::<Vec<_>>(), ["2000s", "1990s", "Unknown year"]);
        let years = arrange(records.iter().map(|(id, f)| (file(AlbumGroup::Year, f, false, 0), *id)).collect(), AlbumGroup::Year, true);
        assert_eq!(years.ids, [3, 4, 1, 2], "an order turned around does not turn years");
    }

    #[test]
    fn a_shelf_s_artists_follow_its_arrow_in_one_group_whatever_their_case_and_the_unknown_last() {
        let came = [(30, "Band"), (25, "Another"), (20, "band"), (10, " "), (5, "Band")];
        let artists = |order: &str| {
            let found = arrange_toward(came.iter().map(|(id, artist)| (file(AlbumGroup::Artist, &RecordFacts { artist: artist.to_string(), ..RecordFacts::default() }, false, 0), *id)).collect(), AlbumGroup::Artist, order);
            (found.ids, found.groups.into_iter().map(|(_, label)| label).collect::<Vec<_>>())
        };
        assert_eq!(artists("title:asc"), (vec![25, 30, 20, 5, 10], vec!["Another".to_string(), "Band".into(), "Unknown artist".into()]), "each group's records as they came");
        assert_eq!(artists("title:desc"), (vec![30, 20, 5, 25, 10], vec!["Band".to_string(), "Another".into(), "Unknown artist".into()]));
        assert_eq!(artists("default:desc"), artists("title:desc"), "names follow the arrow under Default too");
    }

    #[test]
    fn genres_go_by_name_whatever_their_case_and_the_best_quality_goes_first() {
        let records = [(1, facts("A", None, "jazz", 2, 0)), (2, facts("B", None, "Blues", 4, 0)), (3, facts("C", None, "Jazz", 3, 0)), (4, facts("D", None, "", 0, 0))];
        let genres = arrange(records.iter().map(|(id, f)| (file(AlbumGroup::Genre, f, false, 0), *id)).collect(), AlbumGroup::Genre, false);
        assert_eq!(genres.ids, [2, 1, 3, 4]);
        assert_eq!(genres.groups.iter().map(|(_, l)| l.as_str()).collect::<Vec<_>>(), ["Blues", "jazz", "No genre"], "one group whatever its case");
        let tiers = arrange(records.iter().map(|(id, f)| (file(AlbumGroup::Quality, f, false, 0), *id)).collect(), AlbumGroup::Quality, false);
        assert_eq!(tiers.ids, [2, 3, 1, 4]);
        assert_eq!(tiers.groups.iter().map(|(_, l)| l.as_str()).collect::<Vec<_>>(), ["DSD", "Hi-Res", "Lossless", "Unknown quality"]);
    }

    #[test]
    fn a_release_is_what_its_source_says_else_what_its_title_and_size_say() {
        let minutes = |m: i64| m * 60 * 1000;
        assert_eq!(release_kind("live", "Anything", "Band", 12, minutes(60)), "live", "the source's word stands");
        assert_eq!(release_kind("", "Hits", "Various Artists", 20, minutes(70)), "compilation");
        assert_eq!(release_kind("", "Blue Room - EP", "Band", 4, minutes(18)), "ep");
        assert_eq!(release_kind("", "Hey Ya! - Single", "Band", 2, minutes(8)), "single");
        assert_eq!(release_kind("", "Alive (Live at Wembley)", "Band", 14, minutes(80)), "live");
        assert_eq!(release_kind("", "One More Time", "Band", 1, minutes(5)), "single", "three tracks or fewer");
        assert_eq!(release_kind("", "Five Songs", "Band", 5, minutes(21)), "ep");
        assert_eq!(release_kind("", "Five Long Songs", "Band", 5, minutes(48)), "album", "an EP is short");
        assert_eq!(release_kind("", "Steppenwolf", "Band", 11, minutes(45)), "album");
        assert_eq!(release_kind("", "Liveforever", "Band", 11, minutes(45)), "album", "a word that starts with live is not live");
        assert_eq!(release_kind("", "Live Through This", "Band", 12, minutes(38)), "album", "live in a title is not a live record");
        assert_eq!(release_kind("", "Live at Leeds", "Band", 6, minutes(37)), "live");
        assert_eq!(release_kind("", "Single Ladies", "Band", 9, minutes(40)), "album");
        assert_eq!(release_kind("", "Deep Purple in Rock", "Band", 7, minutes(43)), "album", "no EP inside a word");
        let records = [(1, RecordFacts { kind: "single", ..facts("A", None, "", 0, 0) }), (2, RecordFacts { kind: "album", ..facts("B", None, "", 0, 0) }),
            (3, RecordFacts { kind: "compilation", ..facts("C", None, "", 0, 0) }), (4, RecordFacts { kind: "ep", ..facts("D", None, "", 0, 0) })];
        let found = arrange(records.iter().map(|(id, f)| (file(AlbumGroup::Kind, f, false, 0), *id)).collect(), AlbumGroup::Kind, false);
        assert_eq!(found.ids, [2, 4, 1, 3], "albums, EPs, singles, live, compilations");
    }

    #[test]
    fn arrivals_go_in_spans_that_grow_with_age() {
        let now = 1_800_000_000;
        let records = [(1, facts("A", None, "", 0, now - 3 * DAY)), (2, facts("B", None, "", 0, now - 400 * DAY)), (3, facts("C", None, "", 0, now - 20 * DAY)), (4, facts("D", None, "", 0, 0))];
        let found = arrange(records.iter().map(|(id, f)| (file(AlbumGroup::Added, f, false, now), *id)).collect(), AlbumGroup::Added, false);
        assert_eq!(found.ids, [1, 3, 2, 4]);
        assert_eq!(found.groups[0].1, "This week");
        assert_eq!(found.groups[1].1, "This month");
        assert_eq!(found.groups[2].1, "2025");
    }
}

#[cfg(test)]
mod query_tests;
