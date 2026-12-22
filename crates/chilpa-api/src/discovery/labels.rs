//! Label discovery across local, server and integrated plugin sources, plus
//! alphabetical jump indices shared by discovery and artist sidebar views.

use super::*;
use std::collections::BTreeMap;

/// Maps a display name to its A-Z jump bucket ("A".."Z", or "#" for digits
/// and symbols), folding diacritics so accented initials land under their base
/// ASCII letter.
pub(crate) fn initial_letter(name: &str) -> String {
    let folded = chilpa_library::store::query::fold(name.trim());
    let Some(first) = folded.chars().find(|ch| !ch.is_whitespace()) else {
        return "#".into();
    };
    let upper = first.to_ascii_uppercase();
    if upper.is_ascii_uppercase() {
        upper.to_string()
    } else {
        "#".into()
    }
}

/// First index of each alphabetical bucket in an already-sorted list of names,
/// as `[(index, letter)]`.
pub fn letter_groups<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for (index, name) in names.into_iter().enumerate() {
        let letter = initial_letter(name);
        if out.last().is_none_or(|(_, last)| *last != letter) {
            out.push((index, letter));
        }
    }
    out
}

pub(super) fn letter_index_json<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<Value> {
    letter_groups(names)
        .into_iter()
        .map(|(index, letter)| json!([index, letter]))
        .collect()
}

impl Reader {
    pub(super) fn labels_page_using(
        &self,
        selected: &Selection,
        text: &str,
        options: &options::Options,
        excluded: &[String],
        page: usize,
        index: &crate::library_sources::SourceIndex,
    ) -> Value {
        let rows = match self.label_inventory_checked(excluded, index) {
            Ok(rows) => rows,
            Err(error) => return json!({"error": error, "items": [], "total": 0}),
        };
        let mut names: Vec<_> = rows
            .into_iter()
            .filter(|(name, _)| chilpa_library::store::query::fold(name).contains(text))
            .collect();
        names.sort_by_cached_key(|(name, albums)| {
            (
                if options.order == "albums" {
                    std::cmp::Reverse(*albums)
                } else {
                    std::cmp::Reverse(0)
                },
                name.to_lowercase(),
                name.clone(),
            )
        });
        if options.descending() {
            names.reverse();
        }
        let letters = if page == 0 && options.order != "albums" {
            letter_index_json(names.iter().map(|(name, _)| name.as_str()))
        } else {
            Vec::new()
        };
        let total = names.len();
        let items: Vec<_> = names
            .into_iter()
            .skip(page.saturating_mul(PAGE))
            .take(PAGE)
            .map(|(name, albums)| {
                let key = json!({"kind": "label", "name": name, "excluded_sources": excluded}).to_string();
                json!({
                    "kind": "label",
                    "name": name,
                    "albums": albums,
                    "key": key,
                })
            })
            .collect();
        let mut document = json!({
            "total": total,
            "excluded_sources": excluded,
            "sources": self.discovery_sources_using(index),
            "letters": letters,
            "items": items,
        });
        if selected.kind == "label" && !selected.name.is_empty() {
            let count = self.discovery_snapshot(&json!({
                "kind": "label",
                "name": selected.name,
                "excluded_sources": excluded,
            }).to_string()).album_ids.len();
            document["summary"] = json!({"albums": count});
        }
        document
    }

    fn label_inventory_checked(
        &self,
        excluded: &[String],
        index: &crate::library_sources::SourceIndex,
    ) -> Result<Vec<(String, usize)>, String> {
        let filter = Filter {
            excluded_sources: excluded.to_vec(),
            ..Filter::default()
        };
        let local = self.lib.facet_labels(&filter).map_err(|error| error.to_string())?;
        let mut names: BTreeMap<String, (String, usize)> = BTreeMap::new();
        for row in local {
            let trimmed = row.label.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.to_lowercase();
            let entry = names.entry(key).or_insert_with(|| (trimmed.to_string(), 0));
            if trimmed < entry.0.as_str() {
                entry.0 = trimmed.to_string();
            }
            entry.1 += row.albums;
        }
        let through = sources::through(excluded);
        let stars = crate::library_sources::Stars::default();
        let mut counted: HashSet<(String, i64)> = HashSet::new();
        for item in index.items.iter().filter(|item| through.passes(item, &stars)) {
            let trimmed = item.label.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.to_lowercase();
            let record = if item.album != 0 { item.album } else { item.track };
            if counted.insert((key.clone(), record)) {
                let entry = names.entry(key).or_insert_with(|| (trimmed.to_string(), 0));
                if trimmed < entry.0.as_str() {
                    entry.0 = trimmed.to_string();
                }
                entry.1 += 1;
            }
        }
        Ok(names.into_values().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library_sources::{SourceIndex, SourceItem};
    use crate::FacetEntry;
    use chilpa_library::Library;

    fn reader_with_labels() -> (Reader, SourceIndex) {
        let lib = Library::in_memory().unwrap();
        lib.connection().execute_batch(
            "INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default');
             INSERT INTO albums(id, title, album_artist, year) VALUES (1, 'Record A', 'Artist A', 1965), (2, 'Record B', 'Artist B', 1972);
             INSERT INTO tracks(id, source_id, external_id, album_id, title, artist, label, added_at) VALUES
               (1, 1, '/a.flac', 1, 'One', 'Artist A', 'Blue Note', 1),
               (2, 1, '/b.flac', 2, 'Two', 'Artist B', 'ECM Records', 1);",
        ).unwrap();
        let index = SourceIndex::new(
            vec![
                SourceItem {
                    track: -10,
                    album: -10,
                    plugin: "fixture".into(),
                    album_artist: "Artist C".into(),
                    album_title: "Remote Blue".into(),
                    title: "Track C".into(),
                    artists: vec!["Artist C".into()],
                    label: "blue note".into(),
                    saved_album: true,
                    ..Default::default()
                },
                SourceItem {
                    track: -11,
                    album: -11,
                    plugin: "fixture".into(),
                    album_artist: "Artist D".into(),
                    album_title: "Remote Warp".into(),
                    title: "Track D".into(),
                    artists: vec!["Artist D".into()],
                    label: "Warp Records".into(),
                    saved_album: true,
                    ..Default::default()
                },
            ],
            vec![FacetEntry {
                key: "plugin:fixture".into(),
                label: "Fixture Source".into(),
                icon: String::new(),
                albums: 2,
                year: None,
            }],
        );
        (Reader::of(lib), index)
    }

    #[test]
    fn labels_merge_across_sources_and_respect_source_exclusions() {
        let (reader, index) = reader_with_labels();
        let all = reader.labels_page_using(&Selection::default(), "", &options::Options::default(), &[], 0, &index);
        assert_eq!(all["total"], 3);
        let items = all["items"].as_array().unwrap();
        assert_eq!(items[0]["name"], "Blue Note");
        assert_eq!(items[0]["albums"], 2, "case-insensitive merge across local and plugin");
        assert_eq!(items[1]["name"], "ECM Records");
        assert_eq!(items[2]["name"], "Warp Records");
        assert_eq!(all["letters"], json!([[0, "B"], [1, "E"], [2, "W"]]));

        let only_local = reader.labels_page_using(
            &Selection::default(),
            "",
            &options::Options::default(),
            &["plugin:fixture".into()],
            0,
            &index,
        );
        assert_eq!(only_local["total"], 2);
        assert_eq!(only_local["items"][0]["albums"], 1);

        let only_plugin = reader.labels_page_using(
            &Selection::default(),
            "",
            &options::Options::default(),
            &["local:default".into()],
            0,
            &index,
        );
        assert_eq!(only_plugin["total"], 2);
        assert_eq!(only_plugin["items"][0]["name"], "blue note");
        assert_eq!(only_plugin["items"][1]["name"], "Warp Records");
    }

    #[test]
    fn letter_groups_fold_diacritics_and_group_symbols_under_hash() {
        let names = ["4AD", "Ángel", "Blue Note", "Björk", "ECM"];
        assert_eq!(
            letter_groups(names),
            vec![(0, "#".into()), (1, "A".into()), (2, "B".into()), (4, "E".into())]
        );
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
}
