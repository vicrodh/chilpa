//! The genre tree Chilpa navigates: a bundled vocabulary with its parents,
//! MusicBrainz's aliases, and the conservative recognition of a tag in it.
//! Nothing here reads a library or the network.
pub mod aliases;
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

/// Whether a genre tag is of the Classical family: it is recognized as a
/// genre of the tree that has "Classical" above it, or is "Classical". The
/// one rule for "classical" in Chilpa: what a record is, what its composer
/// credits name and what the Classical switch keeps all follow it. Answers
/// are kept, up to a few thousand tags, since recognizing one is not free.
pub fn is_classical(genre: &str) -> bool {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static FAMILY: OnceLock<Option<usize>> = OnceLock::new();
    static KNOWN: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
    const KEPT: usize = 4096;
    let Some(family) = *FAMILY.get_or_init(|| resolve("Classical").node) else { return false };
    let known = KNOWN.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(answer) = known.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).get(genre) {
        return *answer;
    }
    let answer = resolve(genre).node.is_some_and(|node| graph().walk(node, true).contains(&family));
    let mut known = known.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if known.len() >= KEPT {
        known.clear();
    }
    known.insert(genre.to_string(), answer);
    answer
}

/// Whether any of these genres is of the Classical family ([`is_classical`]).
pub fn any_classical<S: AsRef<str>>(genres: &[S]) -> bool {
    genres.iter().any(|genre| is_classical(genre.as_ref()))
}

/// Whether any of these genres places a track outside the Classical family:
/// one the tree recognizes elsewhere, or one of the screen (soundtracks,
/// scores, anime), which the tree does not have. A tag nobody recognizes
/// says nothing.
pub fn any_other_family<S: AsRef<str>>(genres: &[S]) -> bool {
    const SCREEN: &[&str] = &["soundtrack", "filmscore", "filmmusic", "originalscore", "stageandscreen", "anime", "videogame", "gamemusic"];
    genres.iter().map(AsRef::as_ref).any(|genre| {
        let key = genre_key(genre);
        !is_classical(genre) && (SCREEN.iter().any(|word| key.contains(word)) || resolve(genre).node.is_some())
    })
}

#[cfg(test)]
mod one_decider_tests;
