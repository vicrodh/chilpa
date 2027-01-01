//! Which of an album's composers wrote each of its tracks, read from the
//! track title: a leading composer prefix, a catalogue number, or a work the
//! album title assigns to one composer. A title that names none keeps every
//! composer of the album.

use super::{canonicalize_composers, composer, is_excluded_composer, key};
use crate::store::query::fold;
use std::collections::{HashMap, HashSet};

/// Musicological catalogue prefixes mapped to their canonical composers in
/// `classical-composers.tsv`. Generic prefixes (`op`, `opus`, `woo`, `anh`)
/// are intentionally omitted.
pub(super) const CATALOGUE_COMPOSERS: &[(&str, &[&str])] = &[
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

/// A word followed by a number in a title: "Op. 27", "BWV.846", "No. 5".
pub(super) struct Numbered<'a> {
    pub prefix: String,
    /// The word's place, and the number's.
    pub at: usize,
    pub last: usize,
    pub number: &'a str,
}

pub(super) fn numbered<'a>(tokens: &[&'a str]) -> Vec<Numbered<'a>> {
    let mut found = Vec::new();
    for (at, raw) in tokens.iter().enumerate() {
        let token = raw.trim_start_matches(['(', '[', '"', '\'']);
        if let Some((head, tail)) = token.split_once('.') {
            if !tail.is_empty() {
                let prefix = head.to_lowercase();
                if !head.is_empty() && head.chars().all(char::is_alphabetic) && starts_with_catalogue_number(&prefix, tail) {
                    found.push(Numbered { prefix, at, last: at, number: tail });
                }
                continue;
            }
        }
        if !token.ends_with([',', ':', ';']) {
            let head = token.trim_end_matches('.');
            let prefix = head.to_lowercase();
            if !head.is_empty() && head.chars().all(char::is_alphabetic) {
                if let Some(next) = tokens.get(at + 1) {
                    if starts_with_catalogue_number(&prefix, next) {
                        found.push(Numbered { prefix, at, last: at + 1, number: next });
                    }
                }
            }
        }
    }
    found
}

fn catalogue_prefixes(title: &str) -> Vec<String> {
    let work = crate::work_titles::work_of_part(title).unwrap_or(title);
    let tokens: Vec<&str> = work.split_whitespace().collect();
    numbered(&tokens).into_iter().map(|found| found.prefix).collect()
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

/// One of an album's composers, with the keys a title may name it by, read
/// once for the album.
struct Candidate {
    name: String,
    known: Option<&'static str>,
    key: String,
    surname: String,
}

impl Candidate {
    fn new(name: String) -> Self {
        Self { known: composer(&name).map(|known| known.name), key: key(&name), surname: surname_key(&name), name }
    }
}

fn match_single_candidate(label: &str, candidates: &[Candidate]) -> Option<usize> {
    let label = label.trim();
    if label.is_empty() {
        return None;
    }
    let label_known = composer(label).map(|known| known.name);
    let label_key = key(label);
    let mut matched = None;
    for (idx, candidate) in candidates.iter().enumerate() {
        if (label_known.is_some() && label_known == candidate.known)
            || (!label_key.is_empty() && (candidate.key == label_key || candidate.surname == label_key))
        {
            if matched.is_some() {
                return None;
            }
            matched = Some(idx);
        }
    }
    matched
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

fn album_title_segments<'a>(album_title: &'a str, candidates: &[Candidate]) -> Vec<(usize, &'a str)> {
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

fn resolve_by_album_title(title: &str, segments: &[(usize, Vec<String>)]) -> Option<usize> {
    if segments.is_empty() {
        return None;
    }
    let track_work = crate::work_titles::work_of_part(title).unwrap_or(title);
    let track_set: HashSet<String> = work_tokens(track_work).into_iter().collect();
    if track_set.is_empty() {
        return None;
    }

    let mut best_by_candidate: HashMap<usize, (usize, usize)> = HashMap::new();
    for (candidate_idx, seg_tokens) in segments {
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
            .entry(*candidate_idx)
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

/// An album's composers, read once, to tell which of them wrote each of its
/// tracks. The album record is parsed here; each title is read on its own.
#[derive(Default)]
pub struct Attribution {
    candidates: Vec<Candidate>,
    /// The words of each work the album title gives one composer, with the
    /// composer it gives it to.
    segments: Vec<(usize, Vec<String>)>,
}

impl Attribution {
    pub fn new(album_title: &str, album_composers: &[String]) -> Self {
        let candidates: Vec<Candidate> = canonicalize_composers(album_composers.to_vec())
            .into_iter()
            .filter(|name| !is_excluded_composer(name))
            .map(Candidate::new)
            .collect();
        let segments = if candidates.len() > 1 {
            album_title_segments(album_title, &candidates)
                .into_iter()
                .map(|(idx, segment)| (idx, work_tokens(segment)))
                .filter(|(_, tokens)| !tokens.is_empty())
                .collect()
        } else {
            Vec::new()
        };
        Self { candidates, segments }
    }

    /// Whether the album credits more than one composer.
    pub fn is_shared(&self) -> bool {
        self.candidates.len() > 1
    }

    pub fn is_empty(&self) -> bool {
        self.candidates.is_empty()
    }

    /// The composer a track title names among the album's, unambiguously: by
    /// a leading composer prefix, a catalogue number, or a work the album
    /// title gives one of them. A single-composer album names its own.
    pub fn named(&self, title: &str) -> Option<&str> {
        self.named_index(title).map(|idx| self.candidates[idx].name.as_str())
    }

    fn named_index(&self, title: &str) -> Option<usize> {
        match self.candidates.len() {
            0 => return None,
            1 => return Some(0),
            _ => {}
        }
        if let Some((prefix, _)) = title.split_once(": ") {
            if let Some(idx) = match_single_candidate(prefix, &self.candidates) {
                return Some(idx);
            }
        }

        let mut resolved: Option<HashSet<usize>> = None;
        for prefix in catalogue_prefixes(title) {
            let Some((_, owners)) = CATALOGUE_COMPOSERS.iter().find(|(code, _)| *code == prefix) else {
                continue;
            };
            let hits: HashSet<usize> = self
                .candidates
                .iter()
                .enumerate()
                .filter(|(_, candidate)| candidate.known.is_some_and(|known| owners.contains(&known)))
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
                    return Some(idx);
                }
            }
        }

        resolve_by_album_title(title, &self.segments)
    }

    /// The composers of one track of the album, by title: the composer the
    /// title names, or every composer of the album when the title names none.
    pub fn of_track(&self, title: &str) -> Vec<String> {
        match self.named_index(title) {
            Some(idx) => vec![self.candidates[idx].name.clone()],
            None => self.candidates.iter().map(|candidate| candidate.name.clone()).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One title read alone: the composer it names, or none.
    fn resolve_album_composers(title: &str, album_title: &str, album_composers: &[String]) -> Vec<String> {
        Attribution::new(album_title, album_composers).named(title).map(str::to_string).into_iter().collect()
    }

    /// Each title read on its own, as a listing reads them.
    fn of_tracks(attribution: &Attribution, titles: &[&str]) -> Vec<Vec<String>> {
        titles.iter().map(|title| attribution.of_track(title)).collect()
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn a_title_that_names_no_composer_keeps_every_album_composer() {
        let writers = names(&["John Lennon", "Paul McCartney"]);
        let songs = Attribution::new("Songbook", &writers);
        assert_eq!(of_tracks(&songs, &["Help!", "Yesterday"]), [writers.clone(), writers]);

        let both = names(&["Wolfgang Amadeus Mozart", "Franz Xaver Süssmayr"]);
        let requiem = Attribution::new("Requiem in D Minor", &both);
        assert_eq!(
            of_tracks(&requiem, &["Requiem in D Minor: I. Introitus", "Requiem in D Minor: II. Kyrie"]),
            [both.clone(), both.clone()]
        );
        assert_eq!(
            of_tracks(&requiem, &["Requiem in D Minor, K. 626: I. Introitus", "Sanctus"]),
            [names(&["Wolfgang Amadeus Mozart"]), both],
            "an unnamed movement keeps every album composer even when another names one"
        );

        let concertos = Attribution::new("Concertos", &names(&["J.S. Bach", "Antonio Vivaldi"]));
        let pair = names(&["Johann Sebastian Bach", "Antonio Vivaldi"]);
        assert_eq!(
            of_tracks(&concertos, &["Bach: Concerto in A Minor: I. Allegro", "Concerto in D Major: II. Largo"]),
            [names(&["Johann Sebastian Bach"]), pair.clone()]
        );
        assert_eq!(of_tracks(&concertos, &["Concerto in D Major: II. Largo"]), [pair]);

        let symphonies = Attribution::new("Symphonies", &names(&["Beethoven, Ludwig van"]));
        assert!(!symphonies.is_shared());
        assert_eq!(of_tracks(&symphonies, &["Symphony No. 5", "Mozart: Symphony"]), [names(&["Ludwig van Beethoven"]), names(&["Ludwig van Beethoven"])]);
        assert!(of_tracks(&Attribution::new("Anything", &[]), &["Song"]).iter().all(Vec::is_empty));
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

    #[test]
    fn attribution_ignores_placeholder_and_excluded_album_composers() {
        let excluded = names(&["Various Composers", "Non-applicable", "Not Applicable", "N/A", "Traditional", "Anonymous"]);
        let attribution = Attribution::new("Live Concert", &excluded);
        assert!(attribution.is_empty());
        assert!(attribution.of_track("Symphony No. 4: I. Bedächtig").is_empty());
    }
}
