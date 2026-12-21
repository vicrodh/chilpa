//! Where an artist sorts and which letter files it: under its sort tag
//! (`ARTISTSORT` / `ALBUMARTISTSORT`, `TSOP` / `TSO2`, `soar` / `soaa`) when
//! the files carry one, else under its name without a leading "The ", "A "
//! or "An ". The name shown never changes, and a name that starts with a
//! number stays under "#".
//!
//! The database orders by [`sql_expr`] and merged lists by [`artist_sort_key`]:
//! both read the same, on names and tags as the library stores them (trimmed).

use crate::store::order_keys::nocase;
use std::cmp::Ordering;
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

/// What an artist sorts by: its sort tag, empty when the files carry none,
/// or its name without a leading article.
pub fn artist_sort_key<'a>(name: &'a str, sort_tag: &'a str) -> &'a str {
    if sort_tag.is_empty() { strip_leading_article(name) } else { sort_tag }
}

/// The A-Z letter an artist is filed under, "#" for anything else.
pub fn artist_letter_of(name: &str, sort_tag: &str) -> String {
    crate::letter_of(artist_sort_key(name, sort_tag))
}

/// Two artists in the order SQLite's `NOCASE` gives their keys; on a tie,
/// by name, so "Band" and "The Band" keep one order.
pub fn compare_artist_sort(name_a: &str, sort_a: &str, name_b: &str, sort_b: &str) -> Ordering {
    nocase(artist_sort_key(name_a, sort_a), artist_sort_key(name_b, sort_b)).then_with(|| nocase(name_a, name_b))
}

/// [`artist_sort_key`] in SQL, for a name and a sort-tag expression. The
/// index `albums_artist_sort_year_title` (V67) holds this same expression
/// over `albums`; a change here leaves the album grid without it.
pub(crate) fn sql_expr(name: &str, sort: &str) -> String {
    format!(
        "CASE WHEN {sort} <> '' THEN {sort} \
         WHEN {name} LIKE 'the %' OR {name} LIKE 'a %' OR {name} LIKE 'an %' \
         THEN coalesce(nullif(ltrim(substr({name}, instr({name}, ' ')), ' '), ''), {name}) \
         ELSE {name} END"
    )
}

/// `AlbumSort::Artist` over `albums AS a`, in the order of the index above.
pub(crate) fn album_artist_order() -> &'static str {
    static ORDER: LazyLock<String> = LazyLock::new(|| {
        format!(
            "{} COLLATE NOCASE, a.album_artist COLLATE NOCASE, a.year, a.title COLLATE NOCASE",
            sql_expr("a.album_artist", "a.album_artist_sort")
        )
    });
    ORDER.as_str()
}

/// `TrackOrder::Artist` and `ArtistDescending` over `tracks t` and their
/// `albums a`: the record's artist, or the track's when it has no record.
pub(crate) fn track_order(descending: bool) -> &'static str {
    static ORDERS: LazyLock<[String; 2]> = LazyLock::new(|| {
        [false, true].map(|descending| {
            let turned = if descending { " DESC" } else { "" };
            let name = "coalesce(a.album_artist, t.artist)";
            format!(
                "{} COLLATE NOCASE{turned}, {name} COLLATE NOCASE{turned}, CASE WHEN t.album_id IS NULL THEN t.release_year ELSE a.year END, \
                 a.title COLLATE NOCASE, coalesce(t.release_disc, t.disc_number), t.track_number",
                sql_expr(name, "coalesce(a.album_artist_sort, t.artist_sort)")
            )
        })
    });
    &ORDERS[usize::from(descending)]
}

/// `TrackOrder::Performer`: the track's own artist.
pub(crate) fn performer_order() -> &'static str {
    static ORDER: LazyLock<String> = LazyLock::new(|| {
        format!(
            "{} COLLATE NOCASE, t.artist COLLATE NOCASE, a.title COLLATE NOCASE, coalesce(t.release_disc, t.disc_number), t.track_number, t.title COLLATE NOCASE",
            sql_expr("t.artist", "t.artist_sort")
        )
    });
    ORDER.as_str()
}

/// The leading keys of a list grouped by the track's artist.
pub(crate) fn performer_group(descending: bool) -> String {
    let turned = if descending { " DESC" } else { "" };
    format!("{} COLLATE NOCASE{turned}, t.artist COLLATE NOCASE{turned}, ", sql_expr("t.artist", "t.artist_sort"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Library;
    use rusqlite::params;

    /// Names and tags as the library stores them, and what each sorts by.
    const CASES: &[(&str, &str, &str)] = &[
        ("The Beatles", "", "Beatles"),
        ("THE CURE", "", "CURE"),
        ("the  who", "", "who"),
        ("A Tribe Called Quest", "", "Tribe Called Quest"),
        ("a perfect circle", "", "perfect circle"),
        ("An Horse", "", "Horse"),
        ("The The", "", "The"),
        ("The", "", "The"),
        ("A", "", "A"),
        ("An", "", "An"),
        ("A-ha", "", "A-ha"),
        ("Them", "", "Them"),
        ("Anberlin", "", "Anberlin"),
        ("Theatre of Tragedy", "", "Theatre of Tragedy"),
        ("50 Cent", "", "50 Cent"),
        ("The Árbol", "", "Árbol"),
        ("Árbol", "", "Árbol"),
        ("", "", ""),
        ("David Bowie", "Bowie, David", "Bowie, David"),
        ("The Beatles", "Zebra", "Zebra"),
        ("The The", "The The", "The The"),
    ];

    #[test]
    fn a_leading_article_is_ignored_and_a_sort_tag_wins() {
        for (name, tag, key) in CASES {
            assert_eq!(artist_sort_key(name, tag), *key, "name={name:?} tag={tag:?}");
        }
    }

    #[test]
    fn the_letter_follows_the_key_and_numbers_stay_under_the_hash() {
        assert_eq!(artist_letter_of("The Beatles", ""), "B");
        assert_eq!(artist_letter_of("A Tribe Called Quest", ""), "T");
        assert_eq!(artist_letter_of("David Bowie", "Bowie, David"), "B");
        assert_eq!(artist_letter_of("50 Cent", ""), "#");
        assert_eq!(artist_letter_of("The Árbol", ""), "A");
    }

    #[test]
    fn the_database_sorts_by_the_same_key() {
        let lib = Library::in_memory().unwrap();
        let sql = format!("SELECT {}", sql_expr("?1", "?2"));
        for (name, tag, _) in CASES {
            let from_sql: String = lib.connection().query_row(&sql, params![name, tag], |r| r.get(0)).unwrap();
            assert_eq!(from_sql, artist_sort_key(name, tag), "name={name:?} tag={tag:?}");
        }
    }
}
