//! Label discovery across local, server and integrated plugin sources, plus
//! alphabetical jump indices shared by discovery and artist sidebar views.

use super::*;
use crate::browse::LabelCounts;
use crate::library_sources::{SourceIndex, Stamp};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Where each letter starts in a sorted list, as `[(index, letter)]`: the
/// letters of its rows, one after another. They come from the key the list is
/// ordered by; any other letter would open a group twice.
pub(crate) fn letter_groups(letters: impl IntoIterator<Item = String>) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for (index, letter) in letters.into_iter().enumerate() {
        if out.last().is_none_or(|(_, last)| *last != letter) {
            out.push((index, letter));
        }
    }
    out
}

pub(super) fn letter_index_json(letters: impl IntoIterator<Item = String>) -> Vec<Value> {
    letter_groups(letters)
        .into_iter()
        .map(|(index, letter)| json!([index, letter]))
        .collect()
}

/// What two spellings of one label share: "ÉDITIONS" and "Éditions" are one.
fn label_key(name: &str) -> String {
    name.trim().to_lowercase()
}

impl Reader {
    pub(super) fn labels_page_using(
        &self,
        text: &str,
        options: &options::Options,
        excluded: &[String],
        page: usize,
        source: (&Stamp, &SourceIndex),
    ) -> Value {
        let labels = match self.cached_labels(excluded, source, || self.count_labels(excluded, source.1)) {
            Ok(labels) => labels,
            Err(error) => return json!({"error": error, "items": [], "total": 0}),
        };
        let by_albums = options.order == "albums";
        let mut rows: Vec<&(String, usize)> = labels
            .iter()
            .filter(|(name, _)| chilpa_library::store::query::fold(name).contains(text))
            .collect();
        if by_albums {
            // Stable: labels with as many records stay in name order.
            rows.sort_by_key(|(_, albums)| std::cmp::Reverse(*albums));
        }
        if options.descending() {
            rows.reverse();
        }
        let letters = if page == 0 && !by_albums {
            letter_index_json(rows.iter().map(|(name, _)| chilpa_library::letter_of(name)))
        } else {
            Vec::new()
        };
        let items: Vec<_> = rows
            .iter()
            .skip(page.saturating_mul(PAGE))
            .take(PAGE)
            .map(|(name, albums)| json!({"kind": "label", "name": name, "albums": albums}))
            .collect();
        json!({"total": rows.len(), "letters": letters, "items": items})
    }

    /// Every label with a record, in natural order, each counted as its page
    /// shows it: editions and copies the grid keeps on one card are one.
    fn count_labels(&self, excluded: &[String], index: &SourceIndex) -> Result<LabelCounts, String> {
        let mut labels: BTreeMap<String, (String, BTreeSet<i64>)> = BTreeMap::new();
        let mut add = |label: &str, album: i64| {
            let label = label.trim();
            if label.is_empty() {
                return;
            }
            let entry = labels.entry(label_key(label)).or_insert_with(|| (label.to_string(), BTreeSet::new()));
            if label < entry.0.as_str() {
                entry.0 = label.to_string();
            }
            entry.1.insert(album);
        };
        self.lib.visit_label_albums_excluding(excluded, &mut add).map_err(|error| error.to_string())?;
        let through = sources::through(excluded);
        let stars = crate::library_sources::Stars::default();
        for item in index.items.iter().filter(|item| item.album != 0 && through.passes(item, &stars)) {
            add(&item.label, item.album);
        }
        let versions = if self.lib.group_album_versions() {
            Some(self.lib.version_catalog().map_err(|error| error.to_string())?)
        } else {
            None
        };
        let copies = (!index.items.is_empty()).then(|| self.copy_grouping()).flatten();
        let mut counted: Vec<(String, usize)> = labels
            .into_values()
            .map(|(name, albums)| {
                let (remote, local): (Vec<i64>, Vec<i64>) = albums.into_iter().partition(|id| *id < 0);
                let mut ids = versions.as_ref().map_or_else(|| local.clone(), |versions| versions.collapse(&local));
                ids.extend(remote);
                if let Some((library, versions, chosen)) = &copies {
                    let grouping = crate::library_sources::Grouping { library, versions: *versions, chosen };
                    let dropped = crate::library_sources::dropped_copies(&ids, grouping, &index.versions);
                    ids.retain(|id| !dropped.contains(id));
                }
                (name, ids.len())
            })
            .collect();
        counted.sort_by(|(a, _), (b, _)| chilpa_collate::natural(a, b));
        Ok(counted.into())
    }

    /// What the library holds of one label: the records its row in the list
    /// counts, and the tracks its page lists with how long they last.
    pub(super) fn label_page_using(&self, selected: &Selection, (stamp, index): (&Stamp, &Arc<SourceIndex>)) -> Value {
        let excluded = &selected.excluded_sources;
        let labels = match self.cached_labels(excluded, (stamp, index), || self.count_labels(excluded, index)) {
            Ok(labels) => labels,
            Err(error) => return json!({"error": error, "items": [], "total": 0}),
        };
        let key = label_key(&selected.name);
        let albums = labels.iter().find(|(name, _)| label_key(name) == key).map_or(0, |(_, albums)| *albums);
        let totals = self
            .discovery_scope_using(selected, "", &Filter::default(), index)
            .and_then(|filter| self.refresh_using(&filter, TrackOrder::Album, || true, (stamp.clone(), index.clone())))
            .map(|(_, snapshot)| snapshot.totals)
            .unwrap_or_default();
        json!({"items": [], "total": 0, "albums": albums, "tracks": totals.tracks, "length": crate::format::span(totals.duration_ms)})
    }

    /// The spellings one label's row stands for. The library's filter only
    /// ignores the case of ASCII letters, and compares the spaces too.
    pub(super) fn spellings_of_label(&self, name: &str, index: &SourceIndex) -> Vec<String> {
        let key = label_key(name);
        let mut spellings = vec![name.to_string()];
        let library = self.lib.label_spellings().unwrap_or_else(|error| {
            eprintln!("chilpa-queries: label spellings failed: {error}");
            Vec::new()
        });
        let sources = index.items.iter().filter(|item| item.folded.label.trim() == key).map(|item| item.label.clone());
        for spelling in library.into_iter().filter(|spelling| label_key(spelling) == key).chain(sources) {
            if !spellings.contains(&spelling) {
                spellings.push(spelling);
            }
        }
        spellings
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library_sources::SourceItem;
    use chilpa_library::Library;

    fn page(reader: &Reader, index: &SourceIndex, options: &str, excluded: &[&str]) -> Value {
        let excluded: Vec<String> = excluded.iter().map(|key| key.to_string()).collect();
        reader.labels_page_using("", &options::Options::parse(options).unwrap(), &excluded, 0, (&Stamp::default(), index))
    }

    fn rows(page: &Value) -> Vec<(&str, u64)> {
        page["items"].as_array().unwrap().iter().map(|row| (row["name"].as_str().unwrap(), row["albums"].as_u64().unwrap())).collect()
    }

    /// The records a label's page shows, through the filter its route names.
    fn opened(reader: &Reader, index: &Arc<SourceIndex>, name: &str) -> usize {
        let selected = Selection { kind: "label".into(), name: name.into(), ..Default::default() };
        let filter = reader.discovery_scope_using(&selected, "", &Filter::default(), index).unwrap();
        let (_, snapshot) = reader.refresh_using(&filter, TrackOrder::Album, || true, (Stamp::default(), index.clone())).unwrap();
        let within: HashSet<i64> = snapshot.album_ids.into_iter().collect();
        reader.albums_view_within("title", "", &within, index).ids.len()
    }

    fn saved(id: i64, title: &str, artist: &str, label: &str) -> SourceItem {
        SourceItem {
            track: id,
            album: id,
            plugin: "fixture".into(),
            album_identity: format!("album:{id}"),
            album_artist: artist.into(),
            album_title: title.into(),
            title: format!("Track {id}"),
            artists: vec![artist.into()],
            label: label.into(),
            saved_album: true,
            ..Default::default()
        }
    }

    fn reader_with_labels() -> (Reader, Arc<SourceIndex>) {
        let lib = Library::in_memory().unwrap();
        lib.connection().execute_batch(
            "INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default');
             INSERT INTO albums(id, title, album_artist, year) VALUES (1, 'Record A', 'Artist A', 1965), (2, 'Record B', 'Artist B', 1972);
             INSERT INTO tracks(id, source_id, external_id, album_id, title, artist, label, added_at) VALUES
               (1, 1, '/a.flac', 1, 'One', 'Artist A', 'Blue Note', 1),
               (2, 1, '/b.flac', 2, 'Two', 'Artist B', 'ECM Records', 1);",
        ).unwrap();
        let items = vec![saved(-10, "Remote Blue", "Artist C", "blue note"), saved(-11, "Remote Warp", "Artist D", "Warp Records")];
        (Reader::of(lib), Arc::new(SourceIndex::new(items, Vec::new())))
    }

    #[test]
    fn labels_merge_across_sources_and_respect_source_exclusions() {
        let (reader, index) = reader_with_labels();
        let all = page(&reader, &index, "{}", &[]);
        assert_eq!(all["total"], 3);
        assert_eq!(rows(&all), [("Blue Note", 2), ("ECM Records", 1), ("Warp Records", 1)], "one label in the library and a source");
        assert_eq!(all["letters"], json!([[0, "B"], [1, "E"], [2, "W"]]));
        assert!(index.holds(1) && index.holds(-10) && !index.holds(-99), "only an integrated record is the library's to show");
        assert_eq!(rows(&page(&reader, &index, "{}", &["plugin:fixture"])), [("Blue Note", 1), ("ECM Records", 1)]);
        assert_eq!(rows(&page(&reader, &index, "{}", &["local:default"])), [("blue note", 1), ("Warp Records", 1)]);
    }

    #[test]
    fn a_label_counts_the_records_its_page_shows() {
        let lib = Library::in_memory().unwrap();
        // Two editions of one record, one of them also kept by a source; a
        // label only on loose tracks; one label in two cases SQLite tells apart.
        lib.connection().execute_batch(
            "INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default');
             INSERT INTO albums(id, title, album_artist) VALUES (1, 'Harbour', 'Band'), (2, 'Harbour (Deluxe Edition)', 'Band'),
               (3, 'North', 'Other'), (4, 'South', 'Other');
             INSERT INTO tracks(id, source_id, external_id, album_id, title, artist, label, added_at) VALUES
               (1, 1, '/1.flac', 1, 'One', 'Band', 'Blue Note', 1), (2, 1, '/2.flac', 2, 'Two', 'Band', 'Blue Note', 1),
               (3, 1, '/3.flac', 3, 'Three', 'Other', '\u{c9}ditions', 1), (4, 1, '/4.flac', 4, 'Four', 'Other', '\u{c9}DITIONS', 1),
               (5, 1, '/5.flac', NULL, 'Five', 'Solo', 'Blue Note', 1), (6, 1, '/6.flac', NULL, 'Six', 'Solo', 'Loose', 1);",
        ).unwrap();
        let reader = Reader::of(lib);
        let index = Arc::new(SourceIndex::new(vec![saved(-10, "Harbour", "Band", "Blue Note"), saved(-11, "East", "Third", "\u{c9}ditions")], Vec::new()));
        let listed = page(&reader, &index, "{}", &[]);
        let names: Vec<&str> = rows(&listed).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["Blue Note", "\u{c9}DITIONS"], "a label with no record is not listed");
        for (name, albums) in rows(&listed) {
            assert_eq!(albums as usize, opened(&reader, &index, name), "{name}: the number is what opening it shows");
        }
        assert_eq!(rows(&listed)[1].1, 3, "every spelling's records");
    }

    #[test]
    fn a_label_s_page_says_what_the_list_counts_and_the_tracks_behind_it() {
        let (reader, index) = reader_with_labels();
        reader.lib.connection().execute_batch("UPDATE tracks SET duration_ms = 3900000 WHERE id = 1;
            INSERT INTO tracks(id, source_id, external_id, album_id, title, artist, label, duration_ms, added_at) VALUES (3, 1, '/c.flac', NULL, 'Loose', 'Artist A', 'BLUE NOTE', 60000, 1);").unwrap();
        let held = |name: &str, excluded: &[&str]| {
            let selected = Selection { kind: "label".into(), name: name.into(), excluded_sources: excluded.iter().map(|key| key.to_string()).collect(), ..Default::default() };
            let page = reader.label_page_using(&selected, (&Stamp::default(), &index));
            assert_eq!((&page["items"], &page["total"]), (&json!([]), &json!(0)));
            (page["albums"].as_u64().unwrap(), page["tracks"].as_u64().unwrap(), page["length"].as_str().unwrap().to_string())
        };
        assert_eq!(held("Blue Note", &[]), (2, 3, "1 h 6 min".into()), "a source's record too");
        assert_eq!(held("blue note", &["plugin:fixture"]), (1, 2, "1 h 6 min".into()));
        assert_eq!(held("Nobody", &[]).0, 0);
        let key = json!({"kind": "label", "name": "ECM Records"}).to_string();
        let page = reader.discovery_page_options("label", &key, "", "{}", 0);
        assert_eq!((&page["albums"], &page["tracks"]), (&json!(1), &json!(1)), "{page}");
        assert!(reader.discovery_page_options("label", "", "", "{}", 0)["error"].is_string(), "which label has to be said");
    }

    #[test]
    fn labels_are_filed_by_the_order_they_are_listed_in() {
        let lib = Library::in_memory().unwrap();
        lib.connection().execute_batch("INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default');").unwrap();
        for (id, label) in [(1, "Zebra"), (2, "\u{d8}resund"), (3, "B10"), (4, "\u{c9}dition"), (5, "4AD"), (6, "B2"), (7, "Fania"), (8, "ECM"), (9, "Polydor")] {
            lib.connection().execute("INSERT INTO albums(id, title, album_artist) VALUES (?1, ?2, 'Band')", rusqlite::params![id, format!("Record {label}")]).unwrap();
            lib.connection().execute("INSERT INTO tracks(id, source_id, external_id, album_id, title, artist, label, added_at) VALUES (?1, 1, ?2, ?1, 'T', 'Band', ?3, 1)",
                rusqlite::params![id, format!("/{id}.flac"), label]).unwrap();
        }
        let (reader, index) = (Reader::of(lib), SourceIndex::default());
        let listed = page(&reader, &index, "{}", &[]);
        let names: Vec<&str> = rows(&listed).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["4AD", "B2", "B10", "ECM", "\u{c9}dition", "Fania", "\u{d8}resund", "Polydor", "Zebra"]);
        assert_eq!(listed["letters"], json!([[0, "#"], [1, "B"], [3, "E"], [5, "F"], [6, "O"], [7, "P"], [8, "Z"]]));
        assert_eq!(page(&reader, &index, r#"{"order":"name-desc"}"#, &[])["letters"][0], json!([0, "Z"]));
        assert_eq!(page(&reader, &index, r#"{"order":"albums"}"#, &[])["letters"], json!([]));
    }

    #[test]
    fn labels_are_counted_once_per_revision() {
        let (reader, index) = reader_with_labels();
        let stamp = Stamp::default();
        let reads = std::cell::Cell::new(0);
        let read = |excluded: &[String]| reader.cached_labels(excluded, (&stamp, &index), || {
            reads.set(reads.get() + 1);
            reader.count_labels(excluded, &index)
        }).unwrap();
        assert_eq!(read(&[]), read(&[]));
        assert_eq!(reads.get(), 1, "the next page reads nothing again");
        read(&["local:default".into()]);
        assert_eq!(reads.get(), 2, "other sources are another count");
        reader.lib.connection().execute("UPDATE tracks SET label = 'Impulse' WHERE id = 2", []).unwrap();
        assert!(read(&["local:default".into()]).iter().all(|(name, _)| name != "Impulse"));
        assert!(read(&[]).iter().any(|(name, _)| name == "Impulse"), "a write is seen");
    }

    #[test]
    fn label_selection_filters_discovery_albums() {
        let (reader, _index) = reader_with_labels();
        let key = json!({"kind": "label", "name": "Blue Note"}).to_string();
        let albums = reader.discovery_albums(&key, "");
        assert_eq!(albums.ids, [1]);
        let excluded = json!({"kind": "label", "name": "Blue Note", "excluded_sources": ["local:default"]}).to_string();
        assert!(reader.discovery_albums(&excluded, "").ids.is_empty());
    }

    #[test]
    fn the_gathered_stand_in_opens_the_records_it_gathers() {
        let lib = Library::in_memory().unwrap();
        lib.connection().execute_batch(
            "INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default');
             INSERT INTO albums(id, title, album_artist) VALUES (1, 'Hits', 'VA'), (2, 'Tubes', 'Artistes Divers'), (3, 'Mix', 'Various Artists'), (4, 'Own', 'Singer');
             INSERT INTO tracks(id, source_id, external_id, album_id, title, artist, added_at) VALUES
               (1, 1, '/1.flac', 1, 'One', 'Singer', 1), (2, 1, '/2.flac', 2, 'Two', 'Band', 1),
               (3, 1, '/3.flac', 3, 'Three', 'Band', 1), (4, 1, '/4.flac', 4, 'Four', 'Various', 1);",
        ).unwrap();
        let reader = Reader::of(lib);
        for role in ["album", "all"] {
            let listed = reader.listed_artists(role, &Filter::default());
            let gathered = listed.iter().find(|listed| listed.artist.name == chilpa_library::VARIOUS_ARTISTS).unwrap();
            assert_eq!(gathered.artist.album_count, 3, "{role}");
            let key = json!({"kind": "artist", "name": gathered.artist.name, "role": role}).to_string();
            let opened: BTreeSet<i64> = reader.discovery_albums(&key, "").ids.into_iter().collect();
            assert_eq!(opened, BTreeSet::from([1, 2, 3]), "{role}: every spelling's, and not one that only names it on a track");
        }
    }

    #[test]
    fn an_album_artist_shows_the_records_credited_to_them() {
        let lib = Library::in_memory().unwrap();
        lib.connection().execute_batch(
            "INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default');
             INSERT INTO albums(id, title, album_artist) VALUES (1, 'Own', 'Singer'), (2, 'Guest spot', 'Band'), (3, 'Hits', 'VA');
             INSERT INTO tracks(id, source_id, external_id, album_id, title, artist, added_at) VALUES
               (1, 1, '/1.flac', 1, 'One', 'Singer', 1), (2, 1, '/2.flac', 2, 'Two', 'Singer', 1), (3, 1, '/3.flac', 2, 'Three', 'Band', 1),
               (4, 1, '/4.flac', 3, 'Four', 'Singer', 1);",
        ).unwrap();
        let reader = Reader::of(lib);
        let albums = |name: &str, role: &str| {
            let key = json!({"kind": "artist", "name": name, "role": role}).to_string();
            reader.discovery_albums(&key, "").ids.into_iter().collect::<BTreeSet<i64>>()
        };
        assert_eq!(albums("Singer", "album"), BTreeSet::from([1]));
        assert_eq!(albums("Singer", "all"), BTreeSet::from([1, 2, 3]));
        assert_eq!(albums("Various Artists", "album"), BTreeSet::from([3]), "under the name the list gives the stand-in");
        assert!(albums("Nobody", "album").is_empty(), "no record is not every record");
        for listed in reader.listed_artists("album", &Filter::default()) {
            assert_eq!(albums(&listed.artist.name, "album").len(), listed.artist.album_count, "{}", listed.artist.name);
        }
    }
}
