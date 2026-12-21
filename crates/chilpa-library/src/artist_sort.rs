//! Where an artist sorts and which letter files it: one key per artist,
//! stored, and the same in every view.
//!
//! The key comes from the artist's sort tag when its files carry one
//! (`ARTISTSORT` / `ALBUMARTISTSORT`, `TSOP` / `TSO2`, `soar` / `soaa`); when
//! they disagree, the one most of them carry, and on a tie the lowest. An
//! artist none of whose files carry one sorts by its name without a leading
//! "The ", "A " or "An ". Either is written with `chilpa_collate::natural_key`,
//! so SQLite's plain `BINARY` order is the natural order: "2 Unlimited"
//! before "10cc", "Ñu" with the N. The name shown never changes.
//!
//! `artist_keys` keeps the key by name, the way `NOCASE` matches names; a
//! record carries its album artist's in `albums.artist_key` and a track its
//! artist's in `tracks.artist_key` (`crate::sort_keys` keeps them filled).

mod pass;

pub use pass::{RootProbe, SortTagPass, SORT_TAG_ROUND};

use std::collections::HashMap;
use std::sync::LazyLock;

/// The leading words an artist is not sorted by.
const IGNORED_ARTICLES: [&str; 3] = ["the", "a", "an"];

/// The name without one leading article and the spaces after it, ASCII case
/// ignored. A name that is only the article keeps it.
pub fn strip_leading_article(name: &str) -> &str {
    let bytes = name.as_bytes();
    for article in IGNORED_ARTICLES {
        let len = article.len();
        if bytes.len() > len && bytes[len] == b' ' && bytes[..len].eq_ignore_ascii_case(article.as_bytes()) {
            // `len` is a char boundary: the byte there is a space.
            let rest = name[len..].trim_start_matches(' ');
            if !rest.is_empty() {
                return rest;
            }
        }
    }
    name
}

/// The key of an artist none of whose files carry a sort tag. Spellings
/// of one name as NOCASE sees it ("Band", "band") have one key.
pub fn default_key(name: &str) -> String {
    chilpa_collate::natural_key(&strip_leading_article(name.trim()).to_ascii_lowercase())
}

/// The key of an artist whose files carry these sort tags, each with how
/// many rows carry it: the most common, the lowest on a tie. Tags that only
/// differ in case or accent are one. Without any, `default_key`.
pub fn key_of(name: &str, tags: &[(String, usize)]) -> String {
    let mut counted: HashMap<String, usize> = HashMap::new();
    for (tag, count) in tags {
        let tag = tag.trim();
        if !tag.is_empty() {
            *counted.entry(folded(tag)).or_default() += count;
        }
    }
    let best = counted.iter().max_by(|(key_a, count_a), (key_b, count_b)| count_a.cmp(count_b).then_with(|| key_b.cmp(key_a)));
    let Some((best, _)) = best else { return default_key(name) };
    // The lowest spelling of the tag that won is the key.
    tags.iter()
        .map(|(tag, _)| tag.trim())
        .filter(|tag| !tag.is_empty() && folded(tag) == *best)
        .map(chilpa_collate::natural_key)
        .min()
        .unwrap_or_else(|| default_key(name))
}

/// A tag's key without the text that breaks its ties, so two spellings of
/// one sort tag count together. The key holds U+0001 only where its tie
/// begins: the text's own low characters are written escaped.
fn folded(tag: &str) -> String {
    let key = chilpa_collate::natural_key(tag);
    key[..key.find('\u{1}').unwrap_or(key.len())].to_string()
}

/// The A-Z letter a key files its artist or title under, "#" for anything
/// else: a key starts with the first letter in lower case and without its
/// accent, or with a digit for a number.
pub fn letter_of_key(key: &str) -> String {
    match key.chars().next() {
        Some(c @ 'a'..='z') => c.to_ascii_uppercase().to_string(),
        _ => "#".to_string(),
    }
}

/// The same letter, worked out by the database from a key column.
pub(crate) fn letter_of_key_in_sql(column: &str) -> String {
    format!("CASE WHEN substr({column}, 1, 1) BETWEEN 'a' AND 'z' THEN upper(substr({column}, 1, 1)) ELSE '#' END")
}

/// How SQLite's `NOCASE` sees a name, to find it in a map.
pub(crate) fn identity(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

/// The stored keys by name, read once for a list ordered in Rust. A name the
/// library does not hold sorts by `default_key`.
#[derive(Clone, Debug, Default)]
pub struct ArtistKeys {
    by_name: HashMap<String, String>,
}

impl ArtistKeys {
    pub fn key(&self, name: &str) -> String {
        self.by_name.get(&identity(name)).cloned().unwrap_or_else(|| default_key(name))
    }

    /// Facet entries in artist order: by key, then by name.
    pub fn sort_facets(&self, entries: &mut [crate::FacetEntry]) {
        entries.sort_by_cached_key(|entry| (self.key(&entry.label), entry.label.to_ascii_lowercase(), entry.label.clone()));
    }

    #[cfg(test)]
    pub(crate) fn of(pairs: &[(&str, &str)]) -> Self {
        Self { by_name: pairs.iter().map(|(name, key)| (identity(name), key.to_string())).collect() }
    }
}

impl crate::Library {
    /// Every stored artist key, for ordering a list in Rust: one row per
    /// artist the library names.
    pub fn artist_keys(&self) -> rusqlite::Result<ArtistKeys> {
        self.settle_keys_for_reading();
        let mut stmt = self.db.prepare_cached("SELECT name, sort_key FROM artist_keys")?;
        let by_name = stmt
            .query_map([], |r| Ok((identity(&r.get::<_, String>(0)?), r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(ArtistKeys { by_name })
    }
}

/// `AlbumSort::Artist` over `albums AS a`, in the order of
/// `albums_artist_key_year_title`.
pub(crate) const ALBUM_ARTIST_ORDER: &str = "a.artist_key, a.album_artist COLLATE NOCASE, a.year, a.title_key";

/// `TrackOrder::Artist` and `ArtistDescending` over `tracks t` and their
/// `albums a`: the record's artist, or the track's when it has no record.
pub(crate) fn track_order(descending: bool) -> &'static str {
    static ORDERS: LazyLock<[String; 2]> = LazyLock::new(|| {
        [false, true].map(|descending| {
            let turned = if descending { " DESC" } else { "" };
            format!(
                "coalesce(a.artist_key, t.artist_key){turned}, coalesce(a.album_artist, t.artist) COLLATE NOCASE{turned}, \
                 CASE WHEN t.album_id IS NULL THEN t.release_year ELSE a.year END, \
                 a.title_key, coalesce(t.release_disc, t.disc_number), t.track_number"
            )
        })
    });
    &ORDERS[usize::from(descending)]
}

/// `TrackOrder::Performer`: the track's own artist.
pub(crate) const PERFORMER_ORDER: &str =
    "t.artist_key, t.artist COLLATE NOCASE, a.title_key, coalesce(t.release_disc, t.disc_number), t.track_number, t.title_key";

/// The leading keys of a list grouped by the track's artist.
pub(crate) fn performer_group(descending: bool) -> &'static str {
    if descending { "t.artist_key DESC, t.artist COLLATE NOCASE DESC, " } else { "t.artist_key, t.artist COLLATE NOCASE, " }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Names and what each sorts by, before it is written as a key.
    const CASES: &[(&str, &str)] = &[
        ("The Beatles", "Beatles"),
        ("THE CURE", "CURE"),
        ("the  who", "who"),
        ("A Tribe Called Quest", "Tribe Called Quest"),
        ("a perfect circle", "perfect circle"),
        ("An Horse", "Horse"),
        ("The The", "The"),
        ("The", "The"),
        ("A", "A"),
        ("An", "An"),
        ("A-ha", "A-ha"),
        ("Them", "Them"),
        ("Anberlin", "Anberlin"),
        ("Theatre of Tragedy", "Theatre of Tragedy"),
        ("50 Cent", "50 Cent"),
        ("The Árbol", "Árbol"),
        ("Árbol", "Árbol"),
        ("", ""),
    ];

    #[test]
    fn a_leading_article_is_ignored() {
        for (name, bare) in CASES {
            assert_eq!(strip_leading_article(name), *bare, "name={name:?}");
            assert_eq!(default_key(name), chilpa_collate::natural_key(&bare.to_ascii_lowercase()), "name={name:?}");
        }
    }

    fn tags(pairs: &[(&str, usize)]) -> Vec<(String, usize)> {
        pairs.iter().map(|(tag, count)| (tag.to_string(), *count)).collect()
    }

    #[test]
    fn the_most_common_tag_wins_and_a_tie_takes_the_lowest() {
        let key = chilpa_collate::natural_key;
        assert_eq!(key_of("David Bowie", &tags(&[("Bowie, David", 3), ("David Bowie", 1)])), key("Bowie, David"));
        assert_eq!(key_of("The Beatles", &tags(&[("Beatles, The", 1), ("beatles, the", 1), ("Zebra", 1)])), key("Beatles, The"), "spellings of one tag count together");
        assert_eq!(key_of("X", &tags(&[("Zebra", 2), ("Ant", 2)])), key("Ant"));
        assert_eq!(key_of("The Beatles", &[]), default_key("The Beatles"));
        assert_eq!(key_of("The Beatles", &tags(&[("  ", 4)])), default_key("The Beatles"), "a blank tag is none");
    }

    #[test]
    fn the_letter_follows_the_key_and_numbers_stay_under_the_hash() {
        assert_eq!(letter_of_key(&default_key("The Beatles")), "B");
        assert_eq!(letter_of_key(&default_key("A Tribe Called Quest")), "T");
        assert_eq!(letter_of_key(&chilpa_collate::natural_key("Bowie, David")), "B");
        assert_eq!(letter_of_key(&default_key("50 Cent")), "#");
        assert_eq!(letter_of_key(&default_key("2 Unlimited")), "#");
        assert_eq!(letter_of_key(&default_key("The Árbol")), "A");
        assert_eq!(letter_of_key(&default_key("Ñu")), "N");
        assert_eq!(letter_of_key(&default_key("Ωmega")), "#");
        assert_eq!(letter_of_key(""), "#");
    }

    #[test]
    fn digits_count_up() {
        let mut names = vec!["10cc", "2 Unlimited", "The 1975", "B10", "B2"];
        names.sort_by_key(|name| default_key(name));
        assert_eq!(names, ["2 Unlimited", "10cc", "The 1975", "B2", "B10"]);
    }

    #[test]
    fn a_name_the_library_does_not_hold_sorts_by_its_default_key() {
        let keys = ArtistKeys::of(&[("David Bowie", "bowie, david")]);
        assert_eq!(keys.key("DAVID BOWIE "), "bowie, david");
        assert_eq!(keys.key("The Cure"), default_key("The Cure"));
    }
}
