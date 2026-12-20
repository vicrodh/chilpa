//! Classical composer table and canonicalization shared across local library
//! queries and discovery without adding crate dependencies or network I/O.

use crate::store::query::fold;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

const COMPOSERS: &str = include_str!("../data/classical-composers.tsv");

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

/// Multi-signal classical track check combining genre, work type, work
/// hierarchy depth, performance roles, and known classical composers.
pub fn is_classical_track(
    work_type: Option<&str>,
    has_hierarchy: bool,
    has_classical_role: bool,
    composers: &[String],
    classical_genre: bool,
) -> bool {
    if classical_genre || has_classical_role {
        return true;
    }
    if work_type.is_some_and(|kind| crate::work_titles::form_of(kind).is_some()) {
        return true;
    }
    if has_hierarchy && !composers.is_empty() {
        return true;
    }
    composers.iter().any(|name| composer(name).is_some())
}

/// Canonicalize credited names using the bundled classical composer table,
/// deduplicating by canonical composer key while preserving first-seen order.
/// Names outside the table keep their trimmed spelling.
pub fn canonicalize_composers(names: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for raw in names {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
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

/// Musicological catalogue prefixes mapped to their canonical composers in
/// `classical-composers.tsv`. Generic prefixes (`op`, `opus`, `woo`, `anh`)
/// are intentionally omitted.
const CATALOGUE_COMPOSERS: &[(&str, &[&str])] = &[
    ("bwv", &["Johann Sebastian Bach"]),
    ("wq", &["Carl Philipp Emanuel Bach"]),
    ("h", &["Carl Philipp Emanuel Bach", "Marc-Antoine Charpentier", "Gustav Holst", "Arthur Honegger", "Johann Nepomuk Hummel"]),
    ("fk", &["Wilhelm Friedemann Bach"]),
    ("f", &["Wilhelm Friedemann Bach"]),
    ("jlb", &["Johann Ludwig Bach"]),
    ("kv", &["Wolfgang Amadeus Mozart"]),
    ("k", &["Wolfgang Amadeus Mozart", "Domenico Scarlatti"]),
    ("hob", &["Joseph Haydn"]),
    ("d", &["Franz Schubert"]),
    ("rv", &["Antonio Vivaldi"]),
    ("hwv", &["George Frideric Handel"]),
    ("twv", &["Georg Philipp Telemann"]),
    ("buxwv", &["Dieterich Buxtehude"]),
    ("wwv", &["Richard Wagner"]),
    ("s", &["Franz Liszt"]),
    ("sz", &["Béla Bartók"]),
    ("bb", &["Béla Bartók"]),
    ("swv", &["Heinrich Schütz"]),
    ("mwv", &["Felix Mendelssohn"]),
    ("trv", &["Richard Strauss"]),
    ("th", &["Pyotr Ilyich Tchaikovsky"]),
    ("z", &["Henry Purcell"]),
    ("l", &["Claude Debussy", "Domenico Scarlatti"]),
    ("b", &["Antonín Dvořák", "Frédéric Chopin"]),
    ("ms", &["Niccolò Paganini"]),
    ("fwv", &["César Franck", "Johann Friedrich Fasch"]),
    ("zwv", &["Jan Dismas Zelenka"]),
    ("g", &["Luigi Boccherini"]),
    ("lwv", &["Jean-Baptiste Lully"]),
    ("rct", &["Jean-Philippe Rameau"]),
    ("sv", &["Claudio Monteverdi"]),
    ("fs", &["Carl Nielsen"]),
    ("wab", &["Anton Bruckner"]),
    ("j", &["Carl Maria von Weber"]),
    ("fp", &["Francis Poulenc"]),
    ("m", &["Maurice Ravel"]),
    ("r", &["Camille Saint-Saëns"]),
];

fn starts_with_catalogue_number(prefix_lower: &str, rest: &str) -> bool {
    let rest = rest.trim_start_matches(['(', '[']);
    rest.starts_with(|c: char| c.is_ascii_digit())
        || (prefix_lower == "hob" && rest.starts_with(['I', 'V', 'X']))
}

fn catalogue_prefixes(title: &str) -> Vec<String> {
    let work = crate::work_titles::work_of_part(title).unwrap_or(title);
    let tokens: Vec<&str> = work.split_whitespace().collect();
    let mut found = Vec::new();
    for (i, raw) in tokens.iter().enumerate() {
        let token = raw.trim_start_matches(['(', '[', '"', '\'']);
        if let Some((head, tail)) = token.split_once('.') {
            if !tail.is_empty() {
                let lower = head.to_lowercase();
                if !head.is_empty() && head.chars().all(char::is_alphabetic) && starts_with_catalogue_number(&lower, tail) {
                    found.push(lower);
                }
                continue;
            }
        }
        if !token.ends_with([',', ':', ';']) {
            let head = token.trim_end_matches('.');
            let lower = head.to_lowercase();
            if !head.is_empty() && head.chars().all(char::is_alphabetic) {
                if let Some(next) = tokens.get(i + 1) {
                    if starts_with_catalogue_number(&lower, next) {
                        found.push(lower);
                    }
                }
            }
        }
    }
    found
}

fn surname_key(name: &str) -> String {
    name.split_whitespace()
        .rev()
        .find(|word| {
            let lower = word.to_lowercase();
            !matches!(lower.as_str(), "ii" | "iii" | "iv" | "jr" | "jr." | "sr" | "sr.")
        })
        .map(key)
        .unwrap_or_default()
}

fn match_single_candidate(label: &str, candidates: &[String]) -> Option<usize> {
    let label = label.trim();
    if label.is_empty() {
        return None;
    }
    let label_known = composer(label).map(|known| known.name);
    let label_key = key(label);
    let matched: Vec<usize> = candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| {
            (label_known.is_some() && label_known == composer(candidate).map(|known| known.name))
                || (!label_key.is_empty()
                    && (key(candidate) == label_key || surname_key(candidate) == label_key))
        })
        .map(|(idx, _)| idx)
        .collect();
    (matched.len() == 1).then(|| matched[0])
}

const HEADER_SEPARATORS: &[&str] = &[
    ": ", "; ", ";", " / ", "/", " - ", " – ", " — ", " | ", " + ", " & ",
];
const TRAILING_SEPARATORS: &[&str] = &[" / ", "/", "; ", ";", " - ", " – ", " — "];

fn prev_separator(text: &str) -> (usize, usize, &'static str) {
    let mut best: Option<(usize, usize, &'static str)> = None;
    for &separator in HEADER_SEPARATORS {
        if let Some(start) = text.rfind(separator) {
            let end = start + separator.len();
            let candidate = (start, end, separator);
            if best.is_none_or(|(_, best_end, best_separator)| {
                end > best_end || (end == best_end && separator.len() > best_separator.len())
            }) {
                best = Some(candidate);
            }
        }
    }
    best.unwrap_or((0, 0, ""))
}

fn earliest_separator(text: &str, separators: &[&str]) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for separator in separators {
        if let Some(start) = text.find(separator) {
            let end = start + separator.len();
            if best.is_none_or(|(best_start, best_end)| {
                start < best_start || (start == best_start && end > best_end)
            }) {
                best = Some((start, end));
            }
        }
    }
    best
}

fn album_title_segments<'a>(album_title: &'a str, candidates: &[String]) -> Vec<(usize, &'a str)> {
    let mut anchors: Vec<(usize, usize, usize)> = Vec::new();
    for (colon_idx, ch) in album_title.char_indices() {
        if ch != ':' {
            continue;
        }
        let after = &album_title[colon_idx + 1..];
        if !after.is_empty() && !after.starts_with(char::is_whitespace) {
            continue;
        }
        let (separator_start, separator_end, separator) = prev_separator(&album_title[..colon_idx]);
        let label = album_title[separator_end..colon_idx].trim();
        let Some(candidate_idx) = match_single_candidate(label, candidates) else {
            continue;
        };
        // Guard shared headers such as "Bach, C.P.E. / Bach, W.F.: Sinfonias".
        if matches!(separator.trim(), "/" | "&" | "+") {
            let (_, prev_end, _) = prev_separator(&album_title[..separator_start]);
            let before = album_title[prev_end..separator_start].trim();
            if !before.contains(':') && match_single_candidate(before, candidates).is_some() {
                continue;
            }
        }
        anchors.push((separator_start, colon_idx + 1, candidate_idx));
    }

    let mut segments = Vec::new();
    for k in 0..anchors.len() {
        let start = anchors[k].1;
        let end = if k + 1 < anchors.len() { anchors[k + 1].0 } else { album_title.len() };
        let mut raw = &album_title[start..end];
        let mut scan = 0;
        while let Some((rel_start, rel_end)) = earliest_separator(&raw[scan..], TRAILING_SEPARATORS) {
            let separator_start = scan + rel_start;
            let chunk_start = scan + rel_end;
            let next_end = earliest_separator(&raw[chunk_start..], TRAILING_SEPARATORS)
                .map_or(raw.len(), |(s, _)| chunk_start + s);
            let chunk = raw[chunk_start..next_end].trim();
            if match_single_candidate(chunk, candidates).is_some_and(|other| other != anchors[k].2) {
                raw = &raw[..separator_start];
                break;
            }
            scan = chunk_start;
        }
        let trimmed = raw
            .trim()
            .trim_end_matches(|c: char| matches!(c, ',' | ';' | '/' | '-' | '–' | '—' | ':'))
            .trim();
        if !trimmed.is_empty() {
            segments.push((anchors[k].2, trimmed));
        }
    }
    segments
}

fn strip_trailing_brackets(text: &str) -> &str {
    let mut text = text.trim();
    loop {
        let before = text;
        for (open, close) in [('(', ')'), ('[', ']')] {
            if text.ends_with(close) {
                if let Some(at) = text.rfind(open).filter(|at| *at > 0) {
                    text = text[..at].trim_end();
                }
            }
        }
        if text == before {
            return text;
        }
    }
}

const STOP_WORDS: &[&str] = &[
    "in", "of", "the", "a", "an", "for", "and", "with", "de", "la", "le", "du", "des", "von",
    "und", "fur", "mit", "no", "nr", "op", "opus", "major", "minor", "dur", "moll", "flat",
    "sharp", "solo", "arr", "live", "version", "orch",
];

fn work_tokens(text: &str) -> Vec<String> {
    let cleaned = strip_trailing_brackets(text);
    let folded = fold(cleaned);
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for token in folded.split(|c: char| !c.is_alphanumeric()) {
        if token.is_empty() || STOP_WORDS.contains(&token) {
            continue;
        }
        if token.chars().count() == 1 && token.chars().all(char::is_alphabetic) {
            continue;
        }
        if seen.insert(token.to_string()) {
            out.push(token.to_string());
        }
    }
    out
}

fn resolve_by_album_title(title: &str, album_title: &str, candidates: &[String]) -> Option<usize> {
    let segments = album_title_segments(album_title, candidates);
    if segments.is_empty() {
        return None;
    }
    let track_work = crate::work_titles::work_of_part(title).unwrap_or(title);
    let track_set: std::collections::HashSet<String> = work_tokens(track_work).into_iter().collect();
    if track_set.is_empty() {
        return None;
    }

    let mut best_by_candidate: HashMap<usize, (usize, usize)> = HashMap::new();
    for (candidate_idx, seg) in segments {
        let seg_tokens = work_tokens(seg);
        if seg_tokens.is_empty() {
            continue;
        }
        let all_numbers_present = seg_tokens
            .iter()
            .filter(|t| t.chars().any(|c| c.is_ascii_digit()))
            .all(|t| track_set.contains(t.as_str()));
        if !all_numbers_present {
            continue;
        }
        let shared = seg_tokens.iter().filter(|t| track_set.contains(t.as_str())).count();
        let alpha_shared = seg_tokens
            .iter()
            .filter(|t| track_set.contains(t.as_str()) && t.chars().any(char::is_alphabetic) && t.chars().count() >= 3)
            .count();
        if alpha_shared < 1 || shared * 2 < seg_tokens.len() {
            continue;
        }
        let score = (shared, shared * 1000 / seg_tokens.len());
        best_by_candidate
            .entry(candidate_idx)
            .and_modify(|existing| {
                if score > *existing {
                    *existing = score;
                }
            })
            .or_insert(score);
    }

    let max_score = best_by_candidate.values().copied().max()?;
    let winners: Vec<usize> = best_by_candidate
        .into_iter()
        .filter(|(_, score)| *score == max_score)
        .map(|(idx, _)| idx)
        .collect();
    (winners.len() == 1).then_some(winners[0])
}

/// Narrow an album's composers down to the single composer a track title
/// unambiguously names (by leading composer prefix, catalogue number, or
/// album-title work segment). Single-composer albums inherit as-is;
/// unresolved multi-composer albums return empty rather than crediting every
/// album composer.
pub fn resolve_album_composers(title: &str, album_title: &str, album_composers: &[String]) -> Vec<String> {
    let candidates = canonicalize_composers(album_composers.to_vec());
    if candidates.len() <= 1 {
        return candidates;
    }

    if let Some((prefix, _)) = title.split_once(": ") {
        if let Some(idx) = match_single_candidate(prefix, &candidates) {
            return vec![candidates[idx].clone()];
        }
    }

    let mut resolved: Option<std::collections::HashSet<usize>> = None;
    for prefix in catalogue_prefixes(title) {
        let Some((_, owners)) = CATALOGUE_COMPOSERS.iter().find(|(code, _)| *code == prefix) else {
            continue;
        };
        let hits: std::collections::HashSet<usize> = candidates
            .iter()
            .enumerate()
            .filter(|(_, candidate)| composer(candidate).is_some_and(|known| owners.contains(&known.name)))
            .map(|(idx, _)| idx)
            .collect();
        if hits.is_empty() {
            continue;
        }
        resolved = Some(match resolved {
            None => hits,
            Some(existing) => existing.intersection(&hits).copied().collect(),
        });
    }
    if let Some(hits) = resolved {
        if hits.len() == 1 {
            if let Some(&idx) = hits.iter().next() {
                return vec![candidates[idx].clone()];
            }
        }
    }

    if let Some(idx) = resolve_by_album_title(title, album_title, &candidates) {
        return vec![candidates[idx].clone()];
    }

    Vec::new()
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
    fn multi_signal_classical_classifier_combines_work_role_composer_and_genre() {
        assert!(is_classical_track(None, false, false, &[], true));
        assert!(is_classical_track(Some("Symphony"), false, false, &[], false));
        assert!(is_classical_track(None, true, false, &["Unknown Composer".into()], false));
        assert!(is_classical_track(None, false, true, &[], false));
        assert!(is_classical_track(None, false, false, &["J.S. Bach".into()], false));
        assert!(!is_classical_track(Some("Album track"), false, false, &["Jane Doe".into()], false));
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
    fn catalogue_composer_entries_match_canonical_table_names() {
        for (prefix, owners) in CATALOGUE_COMPOSERS {
            assert!(!owners.is_empty(), "{prefix}");
            for owner in *owners {
                assert_eq!(composer(owner).map(|known| known.name), Some(*owner), "{prefix}: {owner}");
            }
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
    fn resolve_album_composers_handles_single_prefix_and_catalogue_disambiguation() {
        let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(resolve_album_composers("Any Title", "", &names(&["Händel"])), vec!["George Frideric Handel"]);
        assert_eq!(
            resolve_album_composers("Symphony", "", &names(&["Dmitri Shostakovich", "Dmitry Shostakovich"])),
            vec!["Dmitri Shostakovich"]
        );

        let romantic_pair = names(&["Sergei Rachmaninoff", "Pyotr Ilyich Tchaikovsky"]);
        assert_eq!(
            resolve_album_composers("Rachmaninoff: Piano Concerto No. 3 in D Minor, Op. 30: I. Allegro", "", &romantic_pair),
            vec!["Sergei Rachmaninoff"]
        );
        assert_eq!(
            resolve_album_composers("Rachmaninov: Piano Concerto No. 3 in D Minor, Op. 30: I. Allegro", "", &romantic_pair),
            vec!["Sergei Rachmaninoff"]
        );
        assert_eq!(
            resolve_album_composers("Tchaikovsky: Piano Concerto No. 1 in B-Flat Minor, Op. 23: I. Allegro", "", &romantic_pair),
            vec!["Pyotr Ilyich Tchaikovsky"]
        );

        let late_pair = names(&["Gustav Mahler", "Alban Berg"]);
        assert_eq!(resolve_album_composers("Mahler: Symphony No. 4: I. Bedächtig", "", &late_pair), vec!["Gustav Mahler"]);
        assert_eq!(resolve_album_composers("Berg: 7 frühe Lieder: I. Nacht", "", &late_pair), vec!["Alban Berg"]);

        let related_pair = names(&["Carl Philipp Emanuel Bach", "Wilhelm Friedemann Bach"]);
        assert_eq!(resolve_album_composers("C.P.E. Bach: Sinfonia in D Major", "", &related_pair), vec!["Carl Philipp Emanuel Bach"]);
        assert_eq!(resolve_album_composers("W.F. Bach: Sinfonia in F Major", "", &related_pair), vec!["Wilhelm Friedemann Bach"]);
        assert!(resolve_album_composers("Bach: Sinfonia in D Major", "", &related_pair).is_empty(), "shared surname is ambiguous");
        assert_eq!(
            resolve_album_composers("Sinfonia in D Major, Wq. 183/1, H. 663: I. Allegro di molto", "", &related_pair),
            vec!["Carl Philipp Emanuel Bach"]
        );
        assert_eq!(
            resolve_album_composers("Sinfonia in F Major, Fk. 67: I. Vivace", "", &related_pair),
            vec!["Wilhelm Friedemann Bach"]
        );
        assert_eq!(
            resolve_album_composers("Sinfonia in F Major, F. 67: I. Vivace", "", &related_pair),
            vec!["Wilhelm Friedemann Bach"]
        );

        let shared_catalogue_pair = names(&["Wolfgang Amadeus Mozart", "Domenico Scarlatti"]);
        assert!(resolve_album_composers("Sonata in E Major, K. 380", "", &shared_catalogue_pair).is_empty());
        assert_eq!(resolve_album_composers("Sonata in E Major, K. 380, L. 23", "", &shared_catalogue_pair), vec!["Domenico Scarlatti"]);
        let single_catalogue_pair = names(&["Wolfgang Amadeus Mozart", "Joseph Haydn"]);
        assert_eq!(resolve_album_composers("Symphony No. 41, K. 551", "", &single_catalogue_pair), vec!["Wolfgang Amadeus Mozart"]);

        assert!(resolve_album_composers("Sonata in D Major, Op. 10", "", &romantic_pair).is_empty());
        assert!(resolve_album_composers("Sinfonia in F, 1775", "", &related_pair).is_empty());
        let conflicting_pair = names(&["Johann Sebastian Bach", "Antonio Vivaldi"]);
        assert!(resolve_album_composers("Concerto, BWV 100 / RV 200", "", &conflicting_pair).is_empty());
    }

    #[test]
    fn resolve_album_composers_matches_split_album_title_segments_safely() {
        let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();

        let split_pair = names(&["Dmitri Shostakovich", "Richard Strauss"]);
        for album_title in [
            "Shostakovich: Chamber Symphony, Op. 110a: Strauss: Metamorphosen for 23 Strings",
            "Shostakovich: Chamber Symphony, Op. 110a - Strauss: Metamorphosen for 23 Strings",
        ] {
            assert_eq!(
                resolve_album_composers(
                    "Chamber Symphony in C Minor, Op. 110a: I. Largo (Arr. for String Quartet)",
                    album_title,
                    &split_pair,
                ),
                vec!["Dmitri Shostakovich"],
                "{album_title}"
            );
            assert_eq!(
                resolve_album_composers("Metamorphosen for 23 Solo Strings", album_title, &split_pair),
                vec!["Richard Strauss"],
                "{album_title}"
            );
        }

        let romantic_pair = names(&["Sergei Rachmaninoff", "Pyotr Ilyich Tchaikovsky"]);
        let romantic_album = "Rachmaninov: Piano Concerto No.3 / Tchaikovsky: Piano Concerto No.1";
        assert_eq!(
            resolve_album_composers("Piano Concerto No. 3 in D Minor, Op. 30: I. Allegro", romantic_album, &romantic_pair),
            vec!["Sergei Rachmaninoff"]
        );
        assert_eq!(
            resolve_album_composers("Piano Concerto No. 1 in B-Flat Minor, Op. 23: I. Allegro", romantic_album, &romantic_pair),
            vec!["Pyotr Ilyich Tchaikovsky"]
        );

        let mixed_trio = names(&["Edward Elgar", "Antonín Dvořák", "Ottorino Respighi"]);
        let mixed_album = "Elgar: Cello Concerto/Dvorak/Respighi";
        assert_eq!(
            resolve_album_composers("Cello Concerto in E Minor, Op. 85: I. Adagio", mixed_album, &mixed_trio),
            vec!["Edward Elgar"]
        );
        assert!(resolve_album_composers("Silent Woods, Op. 68: I. Lento", mixed_album, &mixed_trio).is_empty());

        let related_pair = names(&["Carl Philipp Emanuel Bach", "Wilhelm Friedemann Bach"]);
        assert!(
            resolve_album_composers("Sinfonia in C Major", "Bach, C.P.E. / Bach, W.F.: Sinfonias", &related_pair).is_empty(),
            "shared header must not attribute to the second composer alone"
        );

        let tied_pair = names(&["Johannes Brahms", "Jean Sibelius"]);
        assert!(
            resolve_album_composers(
                "Violin Concerto in D Major, Op. 77: I. Allegro",
                "Brahms: Violin Concerto / Sibelius: Violin Concerto",
                &tied_pair,
            )
            .is_empty(),
            "tied segments stay unresolved"
        );

        let shared_surname_pair = names(&["Johann Strauss II", "Richard Strauss"]);
        assert!(
            resolve_album_composers(
                "Metamorphosen for 23 Solo Strings",
                "Strauss: Waltzes / Strauss: Metamorphosen",
                &shared_surname_pair,
            )
            .is_empty(),
            "ambiguous surname with generational suffix stays unresolved"
        );
    }
}
