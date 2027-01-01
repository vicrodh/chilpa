//! Classical composer table and canonicalization shared across local library
//! queries and discovery without adding crate dependencies or network I/O.

use crate::store::query::fold;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

mod attribution;
mod catalogue;
pub mod facts;
mod known_works;
mod standing;
pub use attribution::Attribution;
pub use catalogue::{catalogue_number, CatalogueNumber};
pub use known_works::known_work;
pub use standing::stands;

const COMPOSERS: &str = include_str!("../../data/classical-composers.tsv");

pub struct Composer {
    pub name: &'static str,
    pub born: Option<i32>,
    pub died: Option<i32>,
    pub period: &'static str,
}

impl Composer {
    /// "1685–1750", "1935–" for a living composer, "–1201" with no birth year.
    pub fn years(&self) -> String {
        match (self.born, self.died) {
            (None, None) => String::new(),
            (born, died) => format!(
                "{}–{}",
                born.map(|y| y.to_string()).unwrap_or_default(),
                died.map(|y| y.to_string()).unwrap_or_default()
            ),
        }
    }
}

fn key(name: &str) -> String {
    fold(name).chars().filter(|c| c.is_alphanumeric()).collect()
}

struct ComposerTable {
    list: Vec<Composer>,
    keys: HashMap<String, usize>,
    by_surname: HashMap<String, Vec<(usize, Vec<String>)>>,
}

fn table() -> &'static ComposerTable {
    static TABLE: OnceLock<ComposerTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut list = Vec::new();
        let mut keys = HashMap::new();
        let mut by_surname: HashMap<String, Vec<(usize, Vec<String>)>> = HashMap::new();
        for line in COMPOSERS.lines().filter(|line| !line.starts_with('#') && !line.trim().is_empty()) {
            let mut cells = line.split('\t');
            let (Some(name), Some(born), Some(died), Some(period)) =
                (cells.next(), cells.next(), cells.next(), cells.next())
            else {
                continue;
            };
            let at = list.len();
            for alias in std::iter::once(name)
                .chain(cells.next().unwrap_or("").split('|'))
                .filter(|alias| !alias.is_empty())
            {
                keys.entry(key(alias)).or_insert(at);
            }
            let tokens = name_tokens(name);
            if tokens.len() >= 2 {
                let surname = tokens[tokens.len() - 1].clone();
                by_surname.entry(surname).or_default().push((at, tokens[..tokens.len() - 1].to_vec()));
            }
            list.push(Composer { name, born: born.parse().ok(), died: died.parse().ok(), period });
        }
        ComposerTable { list, keys, by_surname }
    })
}

pub fn composers() -> &'static [Composer] {
    &table().list
}

fn is_particle(token: &str, index: usize) -> bool {
    matches!(token, "von" | "van" | "de" | "di" | "da" | "del" | "della" | "du" | "la" | "le")
        || (index > 0 && token == "v")
}

fn name_tokens(raw: &str) -> Vec<String> {
    let reordered = match raw.split_once(',') {
        Some((last, first)) if !first.contains(',') && !last.trim().is_empty() && !first.trim().is_empty() => {
            format!("{} {}", first.trim(), last.trim())
        }
        _ => raw.to_string(),
    };
    let folded = fold(&reordered);
    let raw_tokens: Vec<&str> = folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let last_idx = raw_tokens.len().saturating_sub(1);
    raw_tokens
        .into_iter()
        .enumerate()
        .filter(|(idx, token)| *idx == last_idx || !is_particle(token, *idx))
        .map(|(_, token)| token.to_string())
        .collect()
}

const INITIALS_CACHE_LIMIT: usize = 4096;

fn initials_cache() -> &'static RwLock<HashMap<String, Option<usize>>> {
    static CACHE: OnceLock<RwLock<HashMap<String, Option<usize>>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn resolve_by_initials(table: &ComposerTable, name: &str) -> Option<usize> {
    let tokens = name_tokens(name);
    if tokens.len() < 2 {
        return None;
    }
    let surname = tokens.last()?;
    if surname.chars().count() < 2 {
        return None;
    }
    let given = &tokens[..tokens.len() - 1];
    if !given.iter().any(|token| token.chars().count() == 1) {
        return None;
    }
    let candidates = table.by_surname.get(surname)?;
    let mut found: Option<usize> = None;
    for (at, candidate_given) in candidates {
        if given.len() > candidate_given.len() {
            continue;
        }
        let matches = given.iter().zip(candidate_given.iter()).all(|(given_part, candidate_part)| {
            if given_part.chars().count() == 1 {
                candidate_part.starts_with(given_part.as_str())
            } else {
                given_part == candidate_part
            }
        });
        if matches {
            if found.is_some() {
                return None;
            }
            found = Some(*at);
        }
    }
    found
}

fn match_by_initials(table: &'static ComposerTable, name: &str) -> Option<&'static Composer> {
    if let Some(cached) = initials_cache().read().unwrap_or_else(|e| e.into_inner()).get(name).copied() {
        return cached.map(|at| &table.list[at]);
    }
    let resolved = resolve_by_initials(table, name);
    let mut cache = initials_cache().write().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= INITIALS_CACHE_LIMIT {
        cache.clear();
    }
    cache.insert(name.to_string(), resolved);
    resolved.map(|at| &table.list[at])
}

/// The table's composer for a credited name, also when printed "Last, First"
/// or with unambiguous initials ("G. Mahler", "J.S. Bach").
pub fn composer(name: &str) -> Option<&'static Composer> {
    let table = table();
    table
        .keys
        .get(&key(name))
        .or_else(|| {
            name.split_once(',')
                .filter(|(_, first)| !first.contains(','))
                .and_then(|(last, first)| table.keys.get(&key(&format!("{} {}", first.trim(), last.trim()))))
        })
        .map(|at| &table.list[*at])
        .or_else(|| match_by_initials(table, name))
}

/// The table's composer this credit spells out: one of its names, also
/// printed "Last, First", and never by initials.
pub fn named(name: &str) -> Option<&'static Composer> {
    let table = table();
    table
        .keys
        .get(&key(name))
        .or_else(|| {
            name.split_once(',')
                .filter(|(_, first)| !first.contains(','))
                .and_then(|(last, first)| table.keys.get(&key(&format!("{} {}", first.trim(), last.trim()))))
        })
        .map(|at| &table.list[*at])
}

/// Whether a credit spells a whole name: two words or more, none of them a
/// single letter. "Johann Sebastian Bach" and "Bach, Johann Sebastian" do;
/// "J.S. Bach", "R. Williams" and "Haydn" do not.
pub fn full_name(name: &str) -> bool {
    let tokens = name_tokens(name);
    tokens.len() >= 2 && tokens.iter().all(|token| token.chars().count() > 1)
}

/// Whether this is how the table writes one of its composers.
pub fn is_table_name(name: &str) -> bool {
    named(name).is_some_and(|known| known.name == name)
}

/// Who a composer credit names, by the rule the library links credits with
/// (`store::composer_identity`): on a classical record, the table's
/// composer whenever the table knows the credit, by initials or surname
/// too; elsewhere, the table's composer only for a whole name; otherwise
/// the credit as written, its spaces made plain.
pub fn composer_credited_as(spelled: &str, classical: bool) -> String {
    let spelled = spelled.split_whitespace().collect::<Vec<_>>().join(" ");
    let known = if classical { composer(&spelled) } else { person_composer(&spelled) };
    known.map_or(spelled, |known| known.name.to_string())
}

/// The table's composer a person is, by the name the library shows: one of
/// the table's names spelled out whole, or just as the table writes it, which
/// may be one word or an initial ("Pérotin", "Manuel M. Ponce"). A credit the library linked to the
/// table already carries that name (`composer_credited_as`), so initials or
/// a surname alone ("R. Williams", "Haydn") name somebody else.
pub fn person_composer(name: &str) -> Option<&'static Composer> {
    named(name).filter(|known| known.name == name || full_name(name))
}

/// What the spellings of one person share: folded, one space between
/// words, typographic apostrophes and dashes made plain.
pub fn composer_key(name: &str) -> String {
    let plain: String = name
        .chars()
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' | '\u{02bc}' | '\u{0060}' | '\u{00b4}' => '\'',
            '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2212}' => '-',
            c => c,
        })
        .collect();
    fold(&plain).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Canonical display name for a composer credit: table name when known, else
/// normalized spacing with single-comma "Last, First" inverted.
pub fn canonical_composer_name(name: &str) -> String {
    let trimmed = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(known) = composer(&trimmed) {
        return known.name.to_string();
    }
    if !trimmed.contains([';', '&', '/']) {
        if let Some((last, first)) = trimmed.split_once(',') {
            if !first.contains(',') && !last.trim().is_empty() && !first.trim().is_empty() {
                return format!("{} {}", first.trim(), last.trim());
            }
        }
    }
    trimmed
}

/// Normalized comparison key for composer identity across spellings and aliases.
pub fn canonical_composer_key(name: &str) -> String {
    let canonical = canonical_composer_name(name);
    fold(&canonical)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn normalized_placeholder(name: &str) -> String {
    let mut trimmed = name.trim();
    if let Some(inner) = trimmed.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
        trimmed = inner.trim();
    }
    trimmed.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase()
}

/// Whether a composer credit explicitly marks the track as having no applicable composer.
pub fn is_non_applicable_composer(name: &str) -> bool {
    matches!(
        normalized_placeholder(name).as_str(),
        "non-applicable" | "non applicable" | "not-applicable" | "not applicable" | "n/a" | "n.a."
    )
}

/// Whether a composer credit is a non-person placeholder that must not appear as a composer.
/// Leaves `Anonymous` and `Traditional` intact for track-level attribution.
pub fn is_placeholder_composer(name: &str) -> bool {
    is_non_applicable_composer(name)
        || matches!(
            normalized_placeholder(name).as_str(),
            "unknown" | "unknown composer" | "unknown artist" | "various composers" | "various artists" | "various"
        )
}

/// Whether a composer credit is excluded from album-level composer credits, rollups, and attribution.
pub fn is_excluded_composer(name: &str) -> bool {
    let normalized = normalized_placeholder(name);
    let plain = normalized.trim_matches(|c: char| !c.is_alphanumeric());
    is_placeholder_composer(name)
        || matches!(plain, "anonymous" | "anonyme" | "anonymus" | "anonym" | "traditional" | "trad")
}

/// Canonicalize credited names using the bundled classical composer table,
/// deduplicating by canonical composer key while preserving first-seen order.
/// Placeholder credits are dropped; names outside the table keep their trimmed spelling.
pub fn canonicalize_composers(names: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for raw in names {
        let trimmed = raw.trim();
        if trimmed.is_empty() || is_placeholder_composer(trimmed) {
            continue;
        }
        let name = composer(trimmed)
            .map_or_else(|| trimmed.to_string(), |known| known.name.to_string());
        if seen.insert(canonical_composer_key(&name)) {
            out.push(name);
        }
    }
    out
}

/// Known classical composers named in a track's artist credits.
pub fn known_composers_in_artists(artists: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for artist in artists {
        if let Some(known) = composer(artist) {
            if !found.iter().any(|seen: &String| seen == known.name) {
                found.push(known.name.to_string());
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composers_resolve_aliases_inverted_names_and_unambiguous_initials() {
        assert_eq!(composer("Johann Sebastian Bach").unwrap().name, "Johann Sebastian Bach");
        assert_eq!(composer("Bach, J. S.").unwrap().name, "Johann Sebastian Bach");
        assert_eq!(composer("J.S. Bach").unwrap().name, "Johann Sebastian Bach");
        assert_eq!(composer("G. Mahler").unwrap().name, "Gustav Mahler");
        assert_eq!(composer("A. Bruckner").unwrap().name, "Anton Bruckner");
        assert_eq!(composer("L. v. Beethoven").unwrap().name, "Ludwig van Beethoven");
        assert_eq!(composer("C.P.E. Bach").unwrap().name, "Carl Philipp Emanuel Bach");
        assert!(composer("J. Bach").is_none(), "ambiguous initial must not pick a random Bach");
        assert_eq!(canonical_composer_name("Bach, J. S."), "Johann Sebastian Bach");
        assert_eq!(canonical_composer_name("Doe, Jane"), "Jane Doe");
        assert_eq!(canonical_composer_key("J.S. Bach"), canonical_composer_key("Bach, Johann Sebastian"));
    }

    #[test]
    fn known_composers_in_artists_picks_only_table_composers() {
        assert_eq!(
            known_composers_in_artists(&["Berliner Philharmoniker".into(), "G. Mahler".into(), "Gustav Mahler".into()]),
            vec!["Gustav Mahler".to_string()]
        );
        assert!(known_composers_in_artists(&["Berliner Philharmoniker".into(), "Steve Harris".into()]).is_empty());
    }

    #[test]
    fn outside_a_classical_record_only_a_whole_name_reaches_the_table() {
        assert_eq!(composer_credited_as("Bach, Johann Sebastian", false), "Johann Sebastian Bach");
        assert_eq!(composer_credited_as("J.S. Bach", false), "J.S. Bach");
        assert_eq!(composer_credited_as("J.S. Bach", true), "Johann Sebastian Bach");
        assert_eq!(composer_credited_as("Haydn", false), "Haydn");
        assert_eq!(composer_credited_as("  Dan   Forden ", false), "Dan Forden");
        assert!(full_name("Ludwig van Beethoven") && !full_name("L. v. Beethoven") && !full_name("Haydn"));
        assert!(is_table_name("Gustav Mahler") && !is_table_name("G. Mahler") && !is_table_name("gustav mahler"));
        assert_eq!(composer_key("Zo\u{eb}\u{a0}Keating"), composer_key("zoe keating"));
    }

    #[test]
    fn a_name_the_table_writes_is_its_composer_and_a_shorter_one_is_not() {
        for known in composers() { assert_eq!(person_composer(known.name).map(|found| found.name), Some(known.name)); }
        for name in ["Haydn", "R. Williams", "M. Ponce", "perotin"] { assert!(person_composer(name).is_none(), "{name}"); }
        assert_eq!(composer_credited_as("Hildur Gudnadottir", true), "Hildur Guðnadóttir");
        assert_eq!(composer_credited_as("Ysaye", true), "Eugène Ysaÿe");
    }

    #[test]
    fn repeated_initial_lookups_stay_consistent_across_hits_and_misses() {
        for _ in 0..3 {
            assert_eq!(composer("Bach, J.S.").unwrap().name, "Johann Sebastian Bach");
            assert_eq!(composer("J.S. Bach").unwrap().name, "Johann Sebastian Bach");
            assert!(composer("J. Bach").is_none());
            assert!(composer("A. Nobody").is_none());
        }
    }

    #[test]
    fn canonicalize_composers_deduplicates_aliases_and_keeps_unknown_names() {
        assert_eq!(
            canonicalize_composers(vec!["Dmitri Shostakovich".into(), "Dmitry Shostakovich".into()]),
            vec!["Dmitri Shostakovich".to_string()]
        );
        assert_eq!(
            canonicalize_composers(vec!["  Writer ".into(), "writer".into(), "John Coltrane".into(), "".into()]),
            vec!["Writer".to_string(), "John Coltrane".to_string()]
        );
    }

    #[test]
    fn placeholder_and_excluded_composer_predicates_match_variants() {
        for name in ["Non-applicable", "non applicable", "Not Applicable", "not-applicable", "N/A", "[n/a]", "[Non-applicable]", "[Not Applicable]", "n.a."] {
            assert!(is_non_applicable_composer(name), "{name}");
            assert!(is_placeholder_composer(name), "{name}");
            assert!(is_excluded_composer(name), "{name}");
        }
        for name in ["Unknown", "[unknown]", "Unknown Composer", "Unknown Artist", "Various Composers", "Various Artists", "Various"] {
            assert!(!is_non_applicable_composer(name), "{name}");
            assert!(is_placeholder_composer(name), "{name}");
            assert!(is_excluded_composer(name), "{name}");
        }
        for name in ["Anonymous", "[anonymous]", "Anonyme", "Anonymus", "Anonym", "Traditional", "[traditional]", "Trad."] {
            assert!(!is_non_applicable_composer(name), "{name}");
            assert!(!is_placeholder_composer(name), "{name}");
            assert!(is_excluded_composer(name), "{name}");
        }
        for name in ["Gustav Mahler", "Alban Berg", ""] {
            assert!(!is_non_applicable_composer(name), "{name}");
            assert!(!is_placeholder_composer(name), "{name}");
            assert!(!is_excluded_composer(name), "{name}");
        }
        assert_eq!(
            canonicalize_composers(vec![
                "Non-applicable".into(),
                "Not Applicable".into(),
                "N/A".into(),
                "Various Composers".into(),
                "Anonymous".into(),
                "Traditional".into(),
                "G. Mahler".into(),
            ]),
            vec!["Anonymous".to_string(), "Traditional".to_string(), "Gustav Mahler".to_string()]
        );
    }
}
