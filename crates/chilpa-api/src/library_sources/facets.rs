//! The Library columns with the integrated items counted in. Each column
//! counts the items the columns to its left leave, as the database's facets
//! do, and an item adds to the entry of the same name whatever its case.

use super::{Prepared, SourceIndex, SourceItem, Stars};
use crate::{FacetEntry, Facets, Filter};
use chilpa_collate::natural;
use std::collections::{HashMap, HashSet};

/// The filter a column is counted under: the choices to its left, with its
/// own and those to its right cleared, as `Library::facet_*` builds it.
fn left_of(f: &Filter, column: usize) -> Filter {
    let name = ["year", "genre", "label", "composer", "rating", "artist", "album"][column];
    let mut left = crate::library_query::facet_filter(f, name);
    left.choose(column, &[]);
    left.queries[column..7].fill(String::new());
    left
}

/// How many records each name holds among the items that pass, by its
/// folded form and named as first seen. `names` gives an item's names and
/// their folded forms, in step.
fn tally<'a>(items: impl Iterator<Item = &'a SourceItem>, names: impl Fn(&'a SourceItem) -> (&'a [String], &'a [String])) -> Vec<(String, usize)> {
    let mut records: HashMap<&'a str, (&'a str, HashSet<i64>)> = HashMap::new();
    for item in items {
        let (shown, folded) = names(item);
        for (name, key) in shown.iter().zip(folded) {
            if name.trim().is_empty() { continue; }
            records.entry(key.as_str()).or_insert_with(|| (name.as_str(), HashSet::new())).1.insert(item.record());
        }
    }
    records.into_values().map(|(name, set)| (name.to_string(), set.len())).collect()
}

/// Adds counts to the entries of the same name, and entries for the rest,
/// in the column's order by name.
fn add_named(entries: &mut Vec<FacetEntry>, found: Vec<(String, usize)>) {
    if found.is_empty() { return; }
    let mut at: HashMap<String, usize> = entries.iter().enumerate().map(|(i, entry)| (entry.label.to_lowercase(), i)).collect();
    let mut added = false;
    for (name, albums) in found {
        let key = name.to_lowercase();
        match at.get(&key) {
            Some(&i) => entries[i].albums += albums,
            None => {
                at.insert(key, entries.len());
                entries.push(FacetEntry { key: name.clone(), label: name, albums, year: None, icon: String::new() });
                added = true;
            }
        }
    }
    if added { entries.sort_by(|a, b| natural(&a.label, &b.label)); }
}

/// Counts the index into every column the database already counted. With
/// `grouping`, the records column lists a record kept twice once.
pub(crate) fn merge(facets: &mut Facets, f: &Filter, index: &SourceIndex, stars: &Stars, grouping: Option<super::Grouping>) {
    if index.items.is_empty() { return; }
    facets.sources.extend(index.sources.iter().cloned());
    for (name, query, rows) in [("bits", 7, &mut facets.bits), ("rate", 8, &mut facets.rates)] {
        let mut filter = crate::library_query::facet_filter(f, name);
        filter.queries[query].clear();
        let prepared = Prepared::new(&filter);
        let mut values = std::collections::BTreeMap::<i64, HashSet<i64>>::new();
        for item in index.items.iter().filter(|item| prepared.passes(item, stars)) {
            if let Some(value) = (if name == "bits" { item.bits } else { item.rate }).filter(|value| *value > 0) {
                if values.len() < 4096 || values.contains_key(&value) { values.entry(value).or_default().insert(item.record()); }
            }
        }
        for (value, records) in values {
            let key = value.to_string();
            if let Some(row) = rows.iter_mut().find(|row| row.key == key) { row.albums += records.len(); }
            else if rows.len() < 4096 { rows.push(FacetEntry { label: key.clone(), key, albums: records.len(), year: None, icon: String::new() }); }
        }
        rows.sort_by_key(|row| row.key.parse::<i64>().unwrap_or(0));
    }
    tag_counts(&mut facets.tags, f, index, stars);
    let left = |column: usize| { let filter = Prepared::new(&left_of(f, column)); move |item: &&SourceItem| filter.passes(item, stars) };
    let mut years: HashMap<i32, HashSet<i64>> = HashMap::new();
    for item in index.items.iter().filter(left(0)) {
        if let Some(year) = item.year { years.entry(year).or_default().insert(item.record()); }
    }
    for (year, records) in years {
        match facets.years.iter_mut().find(|entry| entry.year == Some(year)) {
            Some(entry) => entry.albums += records.len(),
            None => facets.years.push(FacetEntry { key: year.to_string(), label: year.to_string(), albums: records.len(), year: Some(year), icon: String::new() }),
        }
    }
    facets.years.sort_by(|a, b| b.year.cmp(&a.year));
    add_named(&mut facets.genres, tally(index.items.iter().filter(left(1)), |item| (item.genres.as_slice(), item.folded.genres.as_slice())));
    add_named(&mut facets.labels, tally(index.items.iter().filter(left(2)), |item| (std::slice::from_ref(&item.label), std::slice::from_ref(&item.folded.label))));
    add_named(&mut facets.composers, tally(index.items.iter().filter(left(3)), |item| (item.composers.as_slice(), item.folded.composers.as_slice())));
    let mut ratings: HashMap<u8, HashSet<i64>> = HashMap::new();
    for item in index.items.iter().filter(left(4)) {
        ratings.entry(stars.albums.get(&item.album).copied().unwrap_or(0)).or_default().insert(item.record());
    }
    for (stars, records) in ratings {
        let key = stars.to_string();
        match facets.ratings.iter_mut().find(|entry| entry.key == key) {
            Some(entry) => entry.albums += records.len(),
            None => facets.ratings.push(crate::browse::named_stars(FacetEntry { key, label: String::new(), albums: records.len(), year: None, icon: String::new() })),
        }
    }
    facets.ratings.sort_by_key(|entry| std::cmp::Reverse(entry.key.parse::<u8>().unwrap_or(0)));
    add_named(&mut facets.artists, tally(index.items.iter().filter(left(5)), |item| (item.artists.as_slice(), item.folded.artists.as_slice())));
    let typed = f.queries[6].trim().to_lowercase();
    let mut albums: Vec<FacetEntry> = Vec::new();
    let mut listed = HashSet::new();
    for item in index.items.iter().filter(left(6)).filter(|item| item.album != 0) {
        if !typed.is_empty() && !item.folded.album_title.contains(&typed) { continue; }
        if listed.insert(item.album) {
            albums.push(FacetEntry { key: item.album.to_string(), label: item.album_title.clone(), albums: 1, year: item.year, icon: String::new() });
        }
    }
    if !albums.is_empty() {
        facets.albums.extend(albums);
        if let Some(grouping) = grouping {
            let ids: Vec<i64> = facets.albums.iter().filter_map(|entry| entry.key.parse().ok()).collect();
            let dropped = super::dropped_copies(&ids, grouping, &index.versions);
            facets.albums.retain(|entry| entry.key.parse().is_ok_and(|id: i64| !dropped.contains(&id)));
        }
        facets.albums.sort_by(|a, b| natural(&a.label, &b.label));
    }
}

/// The listener's tags on the items the filter leaves, its own tag choices
/// aside: each adds its records to the entry of the same name, ignoring
/// case, or to a new one named as the listener wrote it.
fn tag_counts(entries: &mut Vec<FacetEntry>, f: &Filter, index: &SourceIndex, stars: &Stars) {
    if stars.track_tags.is_empty() && stars.album_tags.is_empty() { return; }
    let filter = Prepared::new(&crate::library_query::facet_filter(f, "tag"));
    let none = Vec::new();
    let mut records: HashMap<&str, HashSet<i64>> = HashMap::new();
    for item in index.items.iter().filter(|item| filter.passes(item, stars)) {
        let own = stars.track_tags.get(&item.track).unwrap_or(&none);
        let record = stars.album_tags.get(&item.album).unwrap_or(&none);
        for name in own.iter().chain(record) { records.entry(name.as_str()).or_default().insert(item.record()); }
    }
    if records.is_empty() { return; }
    let mut at: HashMap<String, usize> = entries.iter().enumerate().map(|(i, entry)| (entry.key.to_lowercase(), i)).collect();
    for (folded, set) in records {
        match at.get(folded) {
            Some(&i) => entries[i].albums += set.len(),
            None => {
                let name = stars.tag_names.get(folded).cloned().unwrap_or_else(|| folded.to_string());
                at.insert(folded.to_string(), entries.len());
                entries.push(FacetEntry { key: name.clone(), label: name, albums: set.len(), year: None, icon: String::new() });
            }
        }
    }
    entries.sort_by(|a, b| natural(&a.label, &b.label));
}
