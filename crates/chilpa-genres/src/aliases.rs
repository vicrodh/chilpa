//! The other names a genre goes by, as `genre_key` folds them.

use crate::{genre_key, GENRE_ALIASES};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// The names each genre goes by, as keys, and which genre a key is.
pub struct Aliases {
    genre_of: HashMap<String, usize>,
    names: Vec<Vec<String>>,
}

impl Aliases {
    /// Reads a table: a genre a line, its names a tab apart.
    pub fn read(text: &str) -> Self {
        let mut aliases = Self { genre_of: HashMap::new(), names: Vec::new() };
        for line in text.lines() {
            let mut keys: Vec<String> = line.split('\t').map(genre_key).filter(|key| !key.is_empty()).collect();
            // "hip hop" and "hip-hop" are one key already.
            let mut seen = HashSet::new();
            keys.retain(|key| seen.insert(key.clone()));
            if keys.len() < 2 { continue; }
            let at = aliases.names.len();
            for key in &keys { aliases.genre_of.entry(key.clone()).or_insert(at); }
            aliases.names.push(keys);
        }
        aliases
    }

    /// Every name the genre of `key` goes by, `key` among them.
    pub fn names_of<'a>(&'a self, key: &'a str) -> Vec<&'a str> {
        match self.genre_of.get(key) {
            Some(at) => self.names[*at].iter().map(String::as_str).collect(),
            None => vec![key],
        }
    }
}

/// The table Chilpa ships with, read once.
pub fn bundled() -> &'static Aliases {
    static BUNDLED: OnceLock<Aliases> = OnceLock::new();
    BUNDLED.get_or_init(|| Aliases::read(GENRE_ALIASES))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_fold_alike_are_one() {
        assert_eq!(Aliases::read("2 tone\t2-tone\ttwo-tone\n").names, [["2tone", "twotone"]]);
        assert!(Aliases::read("ska\tSKA\n").names.is_empty(), "a genre whose aliases fold to its name adds nothing");
        assert!(!bundled().names.is_empty() && bundled().names.iter().all(|names| names.len() >= 2), "the bundled table reads");
        assert_eq!(bundled().names_of("nosuchgenre"), ["nosuchgenre"]);
    }
}
