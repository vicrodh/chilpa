//! The Albums screen: every record, found by what is typed, in an order,
//! through the sources and qualities chosen, and grouped or not. And how
//! any list of records is laid out in rows, which groups break.

use crate::{Filter, Reader, TrackOrder};
use chilpa_library::AlbumSort;
use std::collections::HashSet;

mod scope;
pub(crate) mod artists;
pub use artists::{artist_cards, artist_cards_ordered, ListedArtist};

/// The records a question leaves, and where each group starts among them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AlbumsFound {
    pub ids: Vec<i64>,
    pub groups: Vec<(usize, String)>,
}

/// One row of a grid of records: which record it starts at, how many it
/// holds, and the group it opens, if it opens one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GridRow {
    pub first: usize,
    pub span: usize,
    pub label: String,
}

/// `len` records in rows of `columns`, a group starting a row of its own.
/// `max_rows` above zero keeps that many.
pub fn grid_rows(len: usize, columns: usize, max_rows: usize, groups: &[(usize, String)]) -> Vec<GridRow> {
    if columns == 0 {
        return Vec::new();
    }
    let mut starts: Vec<(usize, String)> = groups.iter().filter(|(at, _)| *at < len).cloned().collect();
    if starts.first().is_none_or(|(at, _)| *at > 0) {
        starts.insert(0, (0, String::new()));
    }
    let mut rows = Vec::new();
    for (i, (from, label)) in starts.iter().enumerate() {
        let to = starts.get(i + 1).map_or(len, |(next, _)| *next);
        let mut first = *from;
        while first < to {
            let span = columns.min(to - first);
            rows.push(GridRow { first, span, label: if first == *from { label.clone() } else { String::new() } });
            first += span;
        }
    }
    if max_rows > 0 {
        rows.truncate(max_rows);
    }
    rows
}

/// An order's name and whether it was asked the other way round from its
/// own direction: "year" comes newest first and "year-asc" oldest first,
/// "artist" from A and "artist-desc" from Z. The window's sort names the
/// other way with the suffix only.
pub fn turned_order(name: &str) -> (&str, bool) {
    match name.strip_suffix("-desc").or_else(|| name.strip_suffix("-asc")) {
        Some(base) => (base, true),
        None => (name, false),
    }
}

/// A grid that shows a source's records beside the library's own, a
/// server counting as the library: the library's records then wear the
/// player's badge where a source's wear their own. An artist, with no id,
/// is neither.
pub fn mixes_sources(ids: impl IntoIterator<Item = i64>) -> bool {
    let (mut own, mut source) = (false, false);
    for id in ids {
        own |= id > 0;
        source |= id < 0;
        if own && source {
            return true;
        }
    }
    false
}

#[derive(Default)]
struct Selection<'a> { favorites_only: bool, within: Option<&'a HashSet<i64>> }

impl Reader {
    /// The records of the Albums screen: the library's that hold every word
    /// of `text`, through the sources, qualities and formats `extras` leaves
    /// (the Library screen shares them), and the records represented by
    /// integrated albums or tracks, in the order and grouping asked for.
    pub fn albums_view(&self, order: &str, group: &str, text: &str, extras: &Filter) -> AlbumsFound {
        self.albums_view_using(order, group, text, extras, &self.source_index().1)
    }

    pub(crate) fn albums_view_using(&self, order: &str, group: &str, text: &str, extras: &Filter, index: &crate::library_sources::SourceIndex) -> AlbumsFound {
        self.albums_view_selected(order,group,text,extras,index,false)
    }

    pub(super) fn albums_view_selected(&self, order: &str, group: &str, text: &str, extras: &Filter, index: &crate::library_sources::SourceIndex, favorites_only: bool) -> AlbumsFound {
        self.albums_view_selection(order, group, text, extras, index, Selection { favorites_only, within: None })
    }

    /// A discovery snapshot already chose eligible editions and source copies.
    /// Keep that membership before ranking versions, including saved-track albums.
    pub(crate) fn albums_view_within(&self, order: &str, text: &str, within: &HashSet<i64>, index: &crate::library_sources::SourceIndex) -> AlbumsFound {
        if within.is_empty() { return AlbumsFound::default(); }
        self.albums_view_selection(order, "", text, &Filter::default(), index, Selection { within: Some(within), ..Default::default() })
    }

    fn albums_view_selection(&self, order: &str, group: &str, text: &str, extras: &Filter, index: &crate::library_sources::SourceIndex, selection: Selection<'_>) -> AlbumsFound {
        let Selection { favorites_only, within } = selection;
        // Of records, the ones marked: a marked track does not mark its record.
        let favorites_only = favorites_only || extras.favorites;
        let (name, turned) = turned_order(order);
        let order = AlbumSort::from_name(name);
        let mut ids = self.lib.album_ids_matching(order, text).unwrap_or_default();
        if let Some(within) = within { ids.retain(|id| within.contains(id)); }
        if let Some(left) = self.passing_album_ids(extras) {
            ids.retain(|id| left.contains(id));
        }
        if favorites_only {
            let favorites=self.lib.favorites().unwrap_or_default().albums;
            ids.retain(|id|favorites.contains(id));
        }
        let mut ids = self.lib.grouped_album_ids(&ids).unwrap_or(ids);
        let mut remote = saved_records(index, text, extras, favorites_only, within);
        if !remote.is_empty() {
            // A source's record of an artist the library holds sorts where
            // the library files them.
            let artists = self.lib.artist_keys().unwrap_or_default();
            for (_, key) in &mut remote { key.artist_key = artists.key(&key.artist); }
            remote.sort_by(|a, b| order.compare(&a.1, &b.1));
            let keys = self.lib.album_keys(&ids).unwrap_or_default();
            let blank = chilpa_library::AlbumKey::default();
            let mut merged = Vec::with_capacity(ids.len() + remote.len());
            let mut local = ids.into_iter().peekable();
            let mut remote = remote.into_iter().peekable();
            while local.peek().is_some() || remote.peek().is_some() {
                let first = match (local.peek(), remote.peek()) {
                    (Some(id), Some((_, key))) => order.compare(keys.get(id).unwrap_or(&blank), key).is_le(),
                    (Some(_), None) => true,
                    _ => false,
                };
                if first { merged.extend(local.next()); } else { merged.extend(remote.next().map(|(id, _)| id)); }
            }
            ids = merged;
            if let Some((library, versions, chosen)) = self.copy_grouping() {
                let grouping = crate::library_sources::Grouping { library: &library, versions, chosen: &chosen };
                let dropped = crate::library_sources::dropped_copies(&ids, grouping, &index.versions);
                ids.retain(|id| !dropped.contains(id));
            }
        }
        if turned {
            ids.reverse();
        }
        let group = crate::library_sources::AlbumGroup::from_name(group);
        self.album_groups(ids, group, order == AlbumSort::Artist, turned, index)
    }

    /// The library's records the sources, qualities and formats of `extras`
    /// let through, or `None` when they let every record through.
    pub(crate) fn passing_album_ids(&self, extras: &Filter) -> Option<HashSet<i64>> {
        if extras.excluded_sources.is_empty() && extras.qualities.is_empty() && extras.formats.is_empty() {
            return None;
        }
        let through = Filter {
            excluded_sources: extras.excluded_sources.clone(),
            qualities: extras.qualities.clone(),
            formats: extras.formats.clone(),
            ..Filter::default()
        };
        Some(self.lib.browse_ids(&through, TrackOrder::Album).map(|s| s.album_ids).unwrap_or_default().into_iter().collect())
    }

    /// The Library grid's records grouped by `group`, in the order they came.
    pub fn library_album_groups(&self, ids: Vec<i64>, group: &str, order: TrackOrder) -> AlbumsFound {
        let (_, index) = self.source_index();
        let by_artist = matches!(order, TrackOrder::Artist | TrackOrder::ArtistDescending);
        let turned = matches!(order, TrackOrder::ArtistDescending | TrackOrder::AlbumDescending | TrackOrder::TitleDescending);
        self.album_groups(ids, crate::library_sources::AlbumGroup::from_name(group), by_artist, turned, &index)
    }
}

/// Integrated records, or the records selected by discovery, that hold every word
/// of `text` in their title or artist and pass the extras, each once as order keys.
fn saved_records(index: &crate::library_sources::SourceIndex, text: &str, extras: &Filter, favorites_only: bool, within: Option<&HashSet<i64>>) -> Vec<(i64, chilpa_library::AlbumKey)> {
    let words: Vec<String> = text.to_lowercase().split_whitespace().map(String::from).collect();
    let through = crate::library_sources::Prepared::new(&Filter {
        excluded_sources: extras.excluded_sources.clone(), qualities: extras.qualities.clone(), formats: extras.formats.clone(), ..Filter::default()
    });
    let stars = crate::library_sources::Stars::default();
    let mut records: std::collections::HashMap<i64, chilpa_library::AlbumKey> = std::collections::HashMap::new();
    let mut order = Vec::new();
    for item in index.items.iter().filter(|item| item.album != 0 && within.map_or_else(
        || !favorites_only || item.favorite_album,
        |within| within.contains(&item.album) && (!favorites_only || item.favorite_album))) {
        let named = |word: &String| item.folded.album_title.contains(word.as_str()) || item.folded.artists.iter().any(|a| a.contains(word.as_str()));
        if !words.iter().all(named) || !through.passes(item, &stars) { continue; }
        let key = records.entry(item.album).or_insert_with(|| {
            order.push(item.album);
            chilpa_library::AlbumKey { title: item.album_title.clone(), artist: item.album_artist.clone(), year: item.year, ..Default::default() }
        });
        key.added_at = key.added_at.max(item.added_at);
    }
    order.into_iter().filter_map(|id| records.remove(&id).map(|key| (id, key))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(len: usize, columns: usize, max_rows: usize, groups: &[(usize, &str)]) -> Vec<(usize, usize, String)> {
        let groups: Vec<(usize, String)> = groups.iter().map(|(at, label)| (*at, label.to_string())).collect();
        grid_rows(len, columns, max_rows, &groups).into_iter().map(|r| (r.first, r.span, r.label)).collect()
    }

    #[test]
    fn records_of_the_library_beside_a_sources_mix_the_grid() {
        assert!(mixes_sources([3, -1, 7]));
        assert!(!mixes_sources([3, 7]), "the library and its servers are one");
        assert!(!mixes_sources([-1, -2]), "a source alone");
        assert!(!mixes_sources([0, 0, -1]), "an artist is no record");
        assert!(!mixes_sources([]));
    }

    #[test]
    fn an_order_the_other_way_round_names_its_own_direction() {
        assert_eq!(turned_order("year-asc"), ("year", true));
        assert_eq!(turned_order("artist-desc"), ("artist", true));
        assert_eq!(turned_order("added"), ("added", false));
    }

    #[test]
    fn records_fill_rows_and_the_last_takes_what_is_left() {
        assert_eq!(rows(7, 3, 0, &[]), [(0, 3, String::new()), (3, 3, String::new()), (6, 1, String::new())]);
        assert_eq!(rows(7, 3, 1, &[]), [(0, 3, String::new())], "a shelf keeps one row");
        assert!(rows(7, 0, 0, &[]).is_empty(), "no width, nothing laid out");
        assert_eq!(rows(3, 1, 0, &[]).len(), 3, "a list is a grid of one column");
    }

    #[test]
    fn a_group_starts_a_row_of_its_own_and_names_it_once() {
        let laid = rows(7, 3, 0, &[(0, "A"), (4, "B")]);
        assert_eq!(laid, [(0, 3, "A".to_string()), (3, 1, String::new()), (4, 3, "B".to_string())]);
        assert_eq!(rows(2, 3, 0, &[(1, "B")]), [(0, 1, String::new()), (1, 1, "B".to_string())], "what comes before the first group has no name");
    }

    /// A library of one record a track each, the track's id the record's.
    fn shelf(records: &[(i64, &str, &str, i32)]) -> Reader {
        let lib = chilpa_library::Library::in_memory().unwrap();
        let source = lib.source_id("local", "default").unwrap();
        for (id, title, artist, year) in records {
            lib.connection().execute("INSERT INTO albums(id, title, album_artist, year) VALUES (?1, ?2, ?3, ?4)", rusqlite::params![id, title, artist, year]).unwrap();
            lib.connection().execute("INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?1, 1)",
                rusqlite::params![id, source, format!("/{id}.flac"), title, artist]).unwrap();
        }
        Reader::of(lib)
    }

    /// The names each view lists, in order: the records' groups, the
    /// artists, the cards and the tracks' sections.
    fn artist_views(reader: &Reader) -> [Vec<String>; 4] {
        let none = Filter::default();
        let artists = reader.listed_artists("album", &none);
        [
            reader.albums_view("artist", "artist", "", &none).groups.into_iter().map(|(_, name)| name).collect(),
            artists.iter().map(|listed| listed.artist.name.clone()).collect(),
            artist_cards_ordered(&artists, "", "name").0.into_iter().map(|card| card.title).collect(),
            reader.tracks("artist\u{1f}artist\u{1f}", &none).sections.into_iter().map(|(_, name)| name).collect(),
        ]
    }

    #[test]
    fn artists_sort_and_file_without_a_leading_article() {
        let reader = shelf(&[(1, "Get Rich", "50 Cent", 2003), (2, "Abbey Road", "The Beatles", 1969), (3, "Rubber Soul", "The Beatles", 1965),
            (4, "Highway 61", "Bob Dylan", 1965), (5, "Low End Theory", "A Tribe Called Quest", 1991)]);
        let none = Filter::default();
        let by_letter = reader.albums_view("artist", "letter", "", &none);
        assert_eq!(by_letter.ids, [1, 3, 2, 4, 5], "an artist's records go oldest first");
        assert_eq!(by_letter.groups, [(0, "#".to_string()), (1, "B".to_string()), (4, "T".to_string())], "a number stays under #");
        let names = ["50 Cent", "The Beatles", "Bob Dylan", "A Tribe Called Quest"].map(String::from).to_vec();
        for (view, listed) in ["record groups", "artists", "cards", "track sections"].iter().zip(artist_views(&reader)) {
            assert_eq!(listed, names, "{view}: in artist order, under the names they have");
        }
        assert_eq!(reader.tracks("artist\u{1f}artist\u{1f}", &none).letters, r##"[["#",0],["B",1],["T",4]]"##);
    }

    #[test]
    fn a_sort_tag_in_the_files_wins() {
        let reader = shelf(&[(1, "Heroes", "David Bowie", 1977), (2, "Disintegration", "The Cure", 1989), (3, "Highway 61", "Bob Dylan", 1965),
            (4, "Abbey Road", "The Beatles", 1969)]);
        // As a scan that read them leaves them: the tags, and the artists
        // whose key they change.
        reader.lib.connection().execute_batch("UPDATE tracks SET artist_sort = 'Bowie, David', album_artist_sort = 'Bowie, David' WHERE id = 1;
            UPDATE tracks SET artist_sort = 'Zebra', album_artist_sort = 'Zebra' WHERE id = 2;
            INSERT INTO artist_sort_stale(name) VALUES ('David Bowie'), ('The Cure');").unwrap();
        reader.lib.settle_sort_keys().unwrap();
        let none = Filter::default();
        let by_letter = reader.albums_view("artist", "letter", "", &none);
        assert_eq!(by_letter.ids, [4, 3, 1, 2]);
        assert_eq!(by_letter.groups, [(0, "B".to_string()), (3, "Z".to_string())]);
        let names = ["The Beatles", "Bob Dylan", "David Bowie", "The Cure"].map(String::from).to_vec();
        for (view, listed) in ["record groups", "artists", "cards", "track sections"].iter().zip(artist_views(&reader)) {
            assert_eq!(listed, names, "{view}: by the tag, under the names they have");
        }
        assert_eq!(reader.tracks("artist\u{1f}artist\u{1f}", &none).letters, r##"[["B",0],["Z",3]]"##);
    }
}
