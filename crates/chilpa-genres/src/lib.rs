//! The genre tree Chilpa navigates: a bundled vocabulary with its parents,
//! MusicBrainz's aliases, and the conservative recognition of a tag in it.
//! Nothing here reads a library or the network.
mod distance;
pub mod resolution;
pub mod taxonomy;

pub use resolution::{resolve, Resolution};
pub use taxonomy::{graph, Graph};

/// MusicBrainz's genres that go by other names: the name, then each alias,
/// a tab apart. Written by `tools/genres/musicbrainz-aliases`.
pub const GENRE_ALIASES: &str = include_str!("../data/genre-aliases.tsv");

/// A name folded to what is left of it: lower case, letters and digits, "&"
/// as "and".
pub fn genre_key(name: &str) -> String {
    name.to_lowercase().replace('&', "and").chars().filter(|c| c.is_alphanumeric()).collect()
}

/// How many letters apart two words are, past `most` counted as `most + 1`.
pub fn distance(a: &[char], b: &[char], most: usize) -> usize {
    if a.len().abs_diff(b.len()) > most { return most + 1; }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut row = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            row[j + 1] = (previous[j] + usize::from(ca != cb)).min(previous[j + 1] + 1).min(row[j] + 1);
        }
        if row.iter().min().is_some_and(|least| *least > most) { return most + 1; }
        previous = row;
    }
    previous[b.len()]
}

#[cfg(test)]
mod one_decider_tests;
