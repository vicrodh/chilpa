//! Work titles as classical releases print them. A part names its work
//! first, then the part: "Symphony No. 5 in C minor, Op. 67: I. Allegro".
//! For classical composers and genres, movement/tempo headers, single-movement
//! works with catalogue or form identifiers, and shared album prefixes are
//! also recognized without polluting non-classical releases.

use crate::store::query::fold;
use std::collections::HashMap;

/// Words that open a part when a number or a Roman numeral follows them.
const PART_WORDS: &[&str] = &[
    "no", "nr", "nº", "n°", "num", "number", "act", "akt", "acte", "atto", "acto", "aufzug",
    "scene", "szene", "scène", "scena", "escena", "part", "pt", "teil", "partie", "parte",
    "abteilung", "movement", "satz", "book", "buch", "livre", "libro", "tableau", "bild",
    "variation", "var",
];

/// Section words that may follow a comma (", Pt. 1", ", Part Two", ", Teil 3", ", Act I").
const SECTION_WORDS: &[&str] = &[
    "part", "pt", "teil", "partie", "parte", "abteilung", "book", "buch", "livre", "libro",
    "act", "akt", "acte", "atto", "acto", "aufzug",
];

/// The section words that name a book: a collection of its own, such as the
/// second book of a composer's preludes, and not a stretch of one work.
const BOOK_WORDS: &[&str] = &["book", "buch", "livre", "libro"];

/// Words that divide an act, or a one-act work such as "Das Rheingold". Only a
/// work tag is divided by them; in a title a scene names a movement.
const SCENE_WORDS: &[&str] = &["scene", "szene", "scène", "scena", "escena"];

/// Catalogue prefixes that identify a classical work by number.
const NUMBERED_PREFIXES: &[&str] = &[
    "op", "opus", "bwv", "k", "kv", "hob", "d", "rv", "hwv", "wwv", "buxwv", "twv", "woo", "s",
    "sz", "l", "jlb", "wq", "h", "b", "z", "p", "t", "fwv", "swv", "mwv", "anh", "bb", "ms", "trv",
    "fk", "th", "zwv", "wab", "lwv",
];

const TEMPO_MOVEMENT_WORDS: &[&str] = &[
    "allegro", "allegretto", "adagio", "adagietto", "andante", "andantino", "largo", "larghetto",
    "lento", "presto", "prestissimo", "vivace", "moderato", "maestoso", "grave", "scherzo",
    "finale", "overture", "ouverture", "prelude", "praludium", "praeludium", "fugue", "fuge",
    "aria", "arie", "chorus", "chor", "choral", "chorale", "recitative", "rezitativ", "minuet",
    "menuett", "menuetto", "rondo", "cadenza", "intermezzo", "introitus", "kyrie", "gloria",
    "credo", "sanctus", "benedictus", "agnus", "lacrimosa", "sinfonia", "trauermarsch", "urlicht",
    "langsam", "ruhig", "heftig", "kraftig", "sehr", "ziemlich", "lebhaft", "bewegt", "tempo",
    "allemande", "courante", "sarabande", "gigue", "gavotte", "bourree", "passepied", "loure",
    "badinerie", "siciliana", "siciliano", "toccata", "fantasia", "capriccio", "theme", "thema",
    "introduction", "prologue", "epilogue", "postlude", "pastorale", "berceuse", "romance",
    "romanze", "elegy", "elegie", "chaconne", "passacaglia",
];

/// Forms and the words that name them in titles and in catalogues' work
/// types. Compound names are searched first; then the earliest single word.
const COMPOUND_FORMS: &[(&str, &[&str])] = &[
    ("tone_poem", &["symphonic poem", "tone poem", "poeme symphonique", "sinfonische dichtung"]),
    ("song_cycle", &["song cycle", "song-cycle", "liederkreis", "liederzyklus"]),
    ("prelude_fugue", &["prelude and fugue", "praludium und fuge", "prelude et fugue"]),
    ("concerto", &["concerto grosso", "sinfonia concertante", "symphonie concertante"]),
];
const SINGLE_FORMS: &[(&str, &[&str])] = &[
    // "Sinfonia" also names Baroque keyboard pieces and overtures, so it names no form.
    ("symphony", &["symphony", "symphonies", "sinfonie", "symphonie"]),
    ("concerto", &["concerto", "concertos", "concerti", "konzert", "concierto", "concertino"]),
    ("sonata", &["sonata", "sonatas", "sonate", "sonaten", "sonatina", "sonatine"]),
    ("quartet", &["quartet", "quartets", "quartett", "quatuor", "cuarteto", "quartetto"]),
    ("quintet", &["quintet", "quintett", "quintette", "quintetto"]),
    ("trio", &["trio", "trios"]),
    ("duet", &["duet", "duets", "duett", "duetto", "duettos", "duo"]),
    ("suite", &["suite", "suites"]),
    ("partita", &["partita", "partitas"]),
    ("prelude", &["prelude", "preludes", "praludium", "praeludium", "preludio"]),
    ("fugue", &["fugue", "fuge", "fuga"]),
    ("toccata", &["toccata"]),
    ("fantasia", &["fantasia", "fantasie", "fantaisie"]),
    ("cantata", &["cantata", "cantatas", "kantate", "cantate"]),
    ("oratorio", &["oratorio", "oratorium"]),
    ("mass", &["mass", "messe", "missa", "misa"]),
    ("requiem", &["requiem"]),
    ("passion", &["passion", "passio"]),
    ("motet", &["motet", "motets", "motette", "mottetto"]),
    ("opera", &["opera", "oper", "singspiel", "zarzuela"]),
    ("operetta", &["operetta", "operette"]),
    ("aria", &["aria", "arie"]),
    ("song", &["song", "songs", "lied", "lieder", "chanson", "cancion", "canzone"]),
    ("madrigal", &["madrigal", "madrigals", "madrigale"]),
    ("chorale", &["chorale"]),
    ("overture", &["overture", "ouverture", "obertura"]),
    ("variations", &["variations", "variationen", "variazioni", "variaciones"]),
    ("etude", &["etude", "etudes", "study"]),
    ("nocturne", &["nocturne", "nocturnes", "notturno", "nocturno"]),
    ("waltz", &["waltz", "waltzes", "walzer", "valse", "vals"]),
    ("mazurka", &["mazurka", "mazurkas"]),
    ("polonaise", &["polonaise", "polonaises"]),
    ("ballade", &["ballade", "ballades"]),
    ("impromptu", &["impromptu", "impromptus"]),
    ("scherzo", &["scherzo"]),
    ("rondo", &["rondo"]),
    ("minuet", &["minuet", "menuett", "menuet", "minuetto"]),
    ("march", &["march", "marsch", "marche"]),
    ("serenade", &["serenade", "serenata", "standchen"]),
    ("divertimento", &["divertimento"]),
    ("rhapsody", &["rhapsody", "rhapsodie", "rapsodia"]),
    ("ballet", &["ballet", "ballett", "balletto"]),
    ("canon", &["canon", "kanon"]),
    ("gigue", &["gigue", "giga"]),
    ("chaconne", &["chaconne", "ciaccona"]),
    ("passacaglia", &["passacaglia"]),
    ("invention", &["invention", "inventions", "inventio"]),
    ("intermezzo", &["intermezzo"]),
    ("capriccio", &["capriccio", "caprice"]),
];

fn found_phrase(haystack: &[&str], phrase: &str) -> Option<usize> {
    let count = phrase.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).count();
    if count == 0 || count > haystack.len() { return None; }
    (0..=haystack.len() - count).find(|&at| {
        phrase.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
            .enumerate().all(|(n, word)| haystack[at + n] == word)
    })
}

/// The form a title or a catalogue's work type names, as a stable key.
pub fn form_of(text: &str) -> Option<&'static str> {
    let folded = fold(text);
    let haystack: Vec<&str> = folded.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if haystack.is_empty() { return None; }
    if let Some((form, _)) = COMPOUND_FORMS.iter().find(|(_, names)| names.iter().any(|name| found_phrase(&haystack, name).is_some())) {
        return Some(form);
    }
    haystack.iter().find_map(|word| {
        SINGLE_FORMS.iter().find_map(|(form, names)| names.contains(word).then_some(*form))
    })
}

pub(crate) fn letter_numeral_value(word: &str) -> Option<u32> {
    if word.is_empty() || word.len() > 7 || !word.bytes().all(|b| matches!(b, b'I' | b'V' | b'X' | b'L')) { return None; }
    let val = |b: u8| match b { b'I' => 1u32, b'V' => 5, b'X' => 10, b'L' => 50, _ => 0 };
    let bytes = word.as_bytes();
    let (mut total, mut i) = (0u32, 0);
    while i < bytes.len() {
        let cur = val(bytes[i]);
        if i + 1 < bytes.len() && cur < val(bytes[i + 1]) {
            total += val(bytes[i + 1]) - cur;
            i += 2;
        } else {
            total += cur;
            i += 1;
        }
    }
    Some(total)
}

fn roman_with_sub_letter(word: &str, allow_sub_letter: bool) -> Option<u32> {
    if let Some(n) = letter_numeral_value(word) { return Some(n); }
    if allow_sub_letter && word.is_ascii() && word.len() >= 2 {
        let (base, tail) = word.split_at(word.len() - 1);
        let sub = tail.as_bytes()[0];
        if sub.is_ascii_lowercase() && (base != "I" || matches!(sub, b'a'..=b'h')) {
            return letter_numeral_value(base);
        }
    }
    None
}

fn numeral(word: &str) -> Option<u32> {
    if !word.is_empty() && word.len() <= 3 && word.chars().all(|c| c.is_ascii_digit()) {
        return word.parse::<u32>().ok().filter(|n| *n > 0);
    }
    roman_with_sub_letter(word, true)
}

fn spelled_number(word: &str) -> Option<u32> {
    match word.to_lowercase().as_str() {
        "one" | "first" => Some(1),
        "two" | "second" => Some(2),
        "three" | "third" => Some(3),
        "four" | "fourth" => Some(4),
        "five" | "fifth" => Some(5),
        "six" | "sixth" => Some(6),
        "seven" => Some(7),
        "eight" => Some(8),
        "nine" => Some(9),
        "ten" => Some(10),
        _ => None,
    }
}

fn ordinal_word(word: &str) -> Option<u32> {
    match fold(word).as_str() {
        "first" | "1st" | "erste" | "erster" | "erstes" => Some(1),
        "second" | "2nd" | "zweite" | "zweiter" | "zweites" => Some(2),
        "third" | "3rd" | "dritte" | "dritter" | "drittes" => Some(3),
        "fourth" | "4th" | "vierte" | "vierter" | "viertes" => Some(4),
        "fifth" | "5th" | "funfte" | "funfter" | "funftes" => Some(5),
        "sixth" | "6th" | "sechste" | "sechster" | "sechstes" => Some(6),
        _ => None,
    }
}

/// The 1-based ordinal when `text` starts with a part marker: "I. ", "IVa. ",
/// "IV) ", "12. ", "No. 2", "Act I", "Part One", "Erste Abteilung", "Scene 3".
fn part_ordinal(text: &str, is_classical: bool) -> Option<u32> {
    let head: String = text.chars().take_while(|c| c.is_alphanumeric() || matches!(c, 'º' | '°')).collect();
    let rest = &text[head.len()..];
    if let Some(n) = numeral(&head) {
        // A bare numeral needs its punctuation: "I." or "3)", not "I Want".
        let punctuated = rest.starts_with(['.', ')', ':']) || rest.starts_with(" -") || rest.starts_with(" –");
        return punctuated.then_some(n);
    }
    let lower = head.to_lowercase();
    if PART_WORDS.contains(&lower.as_str()) {
        let after = rest.trim_start_matches('.').trim_start();
        let next: String = after.chars().take_while(|c| c.is_alphanumeric()).collect();
        return numeral(&next).or_else(|| is_classical.then(|| spelled_number(&next)).flatten());
    }
    if is_classical {
        if let Some(ord) = ordinal_word(&head) {
            let after = rest.trim_start();
            let next: String = after.chars().take_while(|c| c.is_alphanumeric()).collect();
            return SECTION_WORDS.contains(&next.to_lowercase().as_str()).then_some(ord);
        }
    }
    None
}

/// 1-based ordinal when `text` starts with a classical section marker such as
/// "Pt. 1", "Part Two", "Erster Teil", "Erstes Buch", or "1. Teil".
fn section_marker_ordinal(text: &str) -> Option<u32> { marker_ordinal(text, SECTION_WORDS) }

/// The ordinal of a marker made of one of `words` and a number, in either order.
fn marker_ordinal(text: &str, words: &[&str]) -> Option<u32> {
    let head: String = text.chars().take_while(|c| c.is_alphanumeric() || matches!(c, 'º' | '°')).collect();
    let rest = &text[head.len()..];
    let lower = head.to_lowercase();
    if words.contains(&lower.as_str()) {
        let after = rest.trim_start_matches('.').trim_start();
        let next: String = after.chars().take_while(|c| c.is_alphanumeric()).collect();
        return numeral(&next).or_else(|| spelled_number(&next));
    }
    if let Some(ord) = ordinal_word(&head) {
        let after = rest.trim_start();
        let next: String = after.chars().take_while(|c| c.is_alphanumeric()).collect();
        return words.contains(&next.to_lowercase().as_str()).then_some(ord);
    }
    if let Some(ord) = numeral(&head) {
        if let Some(after) = rest.strip_prefix('.').map(str::trim_start) {
            let next: String = after.chars().take_while(|c| c.is_alphanumeric()).collect();
            return words.contains(&next.to_lowercase().as_str()).then_some(ord);
        }
    }
    None
}

/// 1-based ordinal when `text` after a comma opens a classical top-level section:
/// ", Pt. 1", ", Part Two", ", Erste Abteilung", ", I. Kyrie".
/// Never matches ", No. 2" or ", Scene 1".
fn comma_section_ordinal(text: &str) -> Option<u32> {
    let head: String = text.chars().take_while(|c| c.is_alphanumeric() || matches!(c, 'º' | '°')).collect();
    let rest = &text[head.len()..];
    if let Some(ord) = roman_with_sub_letter(&head, true) {
        if rest.starts_with(['.', ')']) {
            return Some(ord);
        }
    }
    section_marker_ordinal(text)
}

const SEPARATORS: &[&str] = &[": ", " - ", " – ", " — "];

fn split_of_part(title: &str, is_classical: bool) -> Option<(&str, u32)> {
    let mut best: Option<(usize, u32)> = None;
    for separator in SEPARATORS {
        let mut from = 0;
        while let Some(at) = title[from..].find(separator) {
            let at = from + at;
            let part = title[at + separator.len()..].trim_start();
            if let Some(ord) = part_ordinal(part, is_classical) {
                if best.is_none_or(|(seen, _)| at < seen) { best = Some((at, ord)); }
                break;
            }
            from = at + separator.len();
        }
    }
    if is_classical {
        let mut from = 0;
        while let Some(at) = title[from..].find(", ") {
            let at = from + at;
            let part = title[at + 2..].trim_start();
            if let Some(ord) = comma_section_ordinal(part) {
                if best.is_none_or(|(seen, _)| at < seen) { best = Some((at, ord)); }
                break;
            }
            from = at + 2;
        }
    }
    let (at, ord) = best?;
    let work = title[..at].trim().trim_end_matches([',', ';']).trim();
    (work.chars().filter(|c| c.is_alphabetic()).count() >= 3).then_some((work, ord))
}

/// The work a part title names before its first part marker.
pub fn work_of_part(title: &str) -> Option<&str> { split_of_part(title, false).map(|(work, _)| work) }

/// Top-level 1-based part ordinal right after the first part marker.
pub fn top_level_part_ordinal(title: &str) -> Option<u32> { split_of_part(title, true).map(|(_, ord)| ord) }

/// Splits a classical section suffix (", Erster Teil", ", Pt. 2", " - Teil 2",
/// ": Act I", " / Act 3", ": Scene II") off an explicit work tag, returning the base work title and the
/// section's 1-based ordinal. A book, or a part with a catalogue number of its
/// own, is a work by itself and stays whole.
pub fn split_work_section(work: &str) -> Option<(&str, u32)> {
    let mut best: Option<(usize, u32)> = None;
    for separator in SEPARATORS.iter().copied().chain([", ", " / "]) {
        let mut from = 0;
        while let Some(at) = work[from..].find(separator) {
            let at = from + at;
            let part = work[at + separator.len()..].trim_start();
            if let Some(ord) = section_marker_ordinal(part).or_else(|| marker_ordinal(part, SCENE_WORDS)) {
                if best.is_none_or(|(seen, _)| at < seen) { best = Some((at, ord)); }
                break;
            }
            from = at + separator.len();
        }
    }
    let (at, ord) = best?;
    let section = &work[at..];
    let is_book = section.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).take(2)
        .any(|word| BOOK_WORDS.contains(&word.to_lowercase().as_str()));
    if is_book || has_catalogue(section) { return None; }
    let base = work[..at].trim().trim_end_matches([',', ';']).trim();
    (base.chars().filter(|c| c.is_alphabetic()).count() >= 3).then_some((base, ord))
}

/// Returns an explicit work tag trimmed, stripping a classical section suffix
/// only when `is_classical` is true.
pub fn work_without_section(work: &str, is_classical: bool) -> &str {
    let trimmed = work.trim();
    if !is_classical { return trimmed; }
    split_work_section(trimmed).map_or(trimmed, |(base, _)| base)
}

fn folded_words(text: &str) -> String {
    fold(text).chars().filter(|c| c.is_alphanumeric()).collect()
}

fn composer_tokens(name: &str) -> Vec<String> {
    let reordered;
    let text = match name.split_once(',') {
        Some((last, first)) => {
            reordered = format!("{} {}", first.trim(), last.trim());
            reordered.as_str()
        }
        None => name,
    };
    fold(text).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

fn prefix_tokens_match(prefix: &[String], name: &[String]) -> bool {
    let mut cursor = 0usize;
    prefix.iter().all(|p| {
        while cursor < name.len() {
            let hit = p == &name[cursor] || (p.len() == 1 && name[cursor].starts_with(p.as_str()));
            cursor += 1;
            if hit { return true; }
        }
        false
    })
}

fn matches_composer(prefix: &str, composers: &[String]) -> bool {
    let prefix_tokens = composer_tokens(prefix);
    if prefix_tokens.is_empty() { return false; }
    let prefix_folded = folded_words(prefix);
    let prefix_known = crate::classical::composer(prefix).map(|known| known.name);
    composers.iter().any(|name| {
        if name.trim().is_empty() { return false; }
        if prefix_known.is_some() && prefix_known == crate::classical::composer(name).map(|known| known.name) {
            return true;
        }
        if folded_words(name) == prefix_folded { return true; }
        let name_tokens = composer_tokens(name);
        !name_tokens.is_empty()
            && prefix_tokens.last() == name_tokens.last()
            && (prefix_tokens.len() == 1 || prefix_tokens_match(&prefix_tokens[..prefix_tokens.len() - 1], &name_tokens[..name_tokens.len() - 1]))
    })
}

/// Strips a leading composer name printed before `: `, ` - `, or ` – `.
pub fn strip_leading_composer<'a>(work: &'a str, composers: &[String]) -> &'a str {
    let mut best: Option<&'a str> = None;
    let mut best_at = usize::MAX;
    for separator in [": ", " - ", " – "] {
        if let Some((first, rest)) = work.split_once(separator) {
            let trimmed = rest.trim();
            if first.len() < best_at && trimmed.chars().filter(|c| c.is_alphabetic()).count() >= 3 && matches_composer(first, composers) {
                best_at = first.len();
                best = Some(trimmed);
            }
        }
    }
    best.unwrap_or(work)
}

/// The work a track's title names, without a leading composer name some
/// releases print ("Wagner: Das Rheingold: Prelude").
pub fn work_from_title(title: &str, composers: &[String]) -> Option<String> {
    if composers.iter().all(|name| name.trim().is_empty()) { return None; }
    let work = work_of_part(title)?;
    Some(strip_leading_composer(work, composers).to_string())
}

fn opens_tempo_or_movement(text: &str) -> bool {
    let first: String = fold(text).chars().skip_while(|c| !c.is_alphanumeric()).take_while(|c| c.is_alphanumeric()).collect();
    !first.is_empty() && TEMPO_MOVEMENT_WORDS.contains(&first.as_str())
}

/// Extracts a work title from a part marker or, when `is_classical` is true,
/// from a classical tempo/movement separator without standalone fallback.
pub fn work_from_part_or_movement(title: &str, composers: &[String], is_classical: bool) -> Option<String> {
    if composers.iter().all(|name| name.trim().is_empty()) { return None; }
    if let Some((work, _)) = split_of_part(title, is_classical) {
        return Some(strip_leading_composer(work, composers).to_string());
    }
    if !is_classical { return None; }
    let mut best: Option<usize> = None;
    for separator in SEPARATORS {
        let mut from = 0;
        while let Some(at) = title[from..].find(separator) {
            let at = from + at;
            let part = title[at + separator.len()..].trim_start();
            if opens_tempo_or_movement(part) {
                let left = strip_leading_composer(title[..at].trim(), composers).trim().trim_end_matches([',', ';']).trim();
                if left.chars().filter(|c| c.is_alphabetic()).count() >= 3 && !matches_composer(left, composers) {
                    best = Some(best.map_or(at, |seen| seen.min(at)));
                    break;
                }
            }
            from = at + separator.len();
        }
    }
    let at = best?;
    let work = strip_leading_composer(title[..at].trim(), composers).trim().trim_end_matches([',', ';']).trim();
    Some(work.to_string())
}

/// Extracts a standalone single-movement classical work when the cleaned
/// title carries a catalogue number or classical form.
pub fn standalone_classical_work(title: &str, composers: &[String]) -> Option<String> {
    if composers.iter().all(|name| name.trim().is_empty()) { return None; }
    let cleaned = without_qualifiers(strip_leading_composer(title.trim(), composers)).trim();
    (cleaned.chars().filter(|c| c.is_alphabetic()).count() >= 3 && (has_catalogue(cleaned) || form_of(cleaned).is_some()))
        .then(|| cleaned.to_string())
}

/// Extended classical work extraction: falls back to tempo/movement headers
/// and single-movement works (with catalogue number or classical form) only
/// when `is_classical` holds.
pub fn work_from_title_classical(title: &str, composers: &[String], is_classical: bool) -> Option<String> {
    work_from_part_or_movement(title, composers, is_classical)
        .or_else(|| is_classical.then(|| standalone_classical_work(title, composers)).flatten())
}

fn split_prefix_candidate<'a>(title: &'a str, composers: &[String]) -> Option<&'a str> {
    let stripped = without_qualifiers(strip_leading_composer(title.trim(), composers)).trim();
    let mut best: Option<usize> = None;
    for separator in SEPARATORS {
        if let Some(at) = stripped.find(separator) {
            let right = stripped[at + separator.len()..].trim();
            let tail_lower = without_qualifiers(right).to_lowercase();
            let qualifier = ["live", "remaster", "version", "mix", "edit", "demo", "acoustic", "mono", "stereo"]
                .iter().any(|w| tail_lower.contains(w));
            if !qualifier && right.chars().filter(|c| c.is_alphabetic()).count() >= 2 && best.is_none_or(|seen| at < seen) {
                best = Some(at);
            }
        }
    }
    let at = best?;
    let left = stripped[..at].trim().trim_end_matches([',', ';']).trim();
    (left.chars().filter(|c| c.is_alphabetic()).count() >= 3 && !matches_composer(left, composers)).then_some(left)
}

/// For ordered tracks of one classical album, infers a shared prefix before
/// `: ` / ` - ` / ` – ` when at least two adjacent tracks share that prefix.
pub fn common_album_work_prefixes(tracks: &[(i64, &str)], composers: &[String]) -> HashMap<i64, String> {
    let candidates: Vec<(i64, Option<(String, String)>)> = tracks
        .iter()
        .map(|(id, title)| (*id, split_prefix_candidate(title, composers).map(|p| (fold(p), p.to_string()))))
        .collect();
    let mut out = HashMap::new();
    let mut start = 0;
    while start < candidates.len() {
        let Some((key, display)) = &candidates[start].1 else {
            start += 1;
            continue;
        };
        let mut end = start + 1;
        while end < candidates.len() && candidates[end].1.as_ref().is_some_and(|(k, _)| k == key) { end += 1; }
        if end - start >= 2 {
            for (id, _) in &candidates[start..end] { out.insert(*id, display.clone()); }
        }
        start = end;
    }
    out
}

/// A title without the qualifiers a release adds to it: "(Live in …)",
/// "[Remastered]", " - Live".
fn without_qualifiers(text: &str) -> &str {
    let mut text = text.trim();
    loop {
        let before = text;
        for (open, close) in [('(', ')'), ('[', ']')] {
            if text.ends_with(close) {
                if let Some(at) = text.rfind(open).filter(|at| *at > 0) { text = text[..at].trim_end(); }
            }
        }
        if let Some(at) = text.rfind(" - ").filter(|at| *at > 0) {
            let tail = text[at + 3..].to_lowercase();
            if ["live", "remaster", "version", "mix", "edit", "demo", "acoustic", "mono", "stereo"].iter().any(|word| tail.contains(word)) {
                text = text[..at].trim_end();
            }
        }
        if text == before { return text; }
    }
}

/// Whether a work carries a catalogue number: "Op. 67", "BWV 887", "K. 618".
pub fn has_catalogue(work: &str) -> bool {
    let catalogue = |name: &str| {
        let trimmed = name.trim_end_matches('.');
        !trimmed.is_empty() && trimmed.len() <= 5
            && NUMBERED_PREFIXES.iter().any(|prefix| prefix.eq_ignore_ascii_case(trimmed))
    };
    let number = |text: &str| text.chars().next().is_some_and(|c| c.is_ascii_digit() || matches!(c, 'I' | 'V' | 'X'));
    let mut previous: Option<&str> = None;
    for word in work.split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')')).filter(|w| !w.is_empty()) {
        if word.split_once('.').is_some_and(|(name, rest)| catalogue(name) && number(rest))
            || previous.is_some_and(|prev| catalogue(prev) && number(word))
        {
            return true;
        }
        previous = Some(word);
    }
    false
}

/// Whether a work only repeats the track's own title, as every song of a
/// popular-music release does when its recording is linked to its work.
pub fn repeats_title(work: &str, title: &str) -> bool {
    let work = folded_words(without_qualifiers(work));
    !work.is_empty() && work == folded_words(without_qualifiers(title))
}

/// Whether a track title names only a non-musical concert artifact such as
/// applause or orchestra tuning, ignoring trailing live/release qualifiers.
pub fn is_non_musical_title(title: &str) -> bool {
    let normalized = fold(without_qualifiers(title)).split_whitespace().collect::<Vec<_>>().join(" ");
    matches!(
        normalized.as_str(),
        "applause"
            | "applaus"
            | "applaudissements"
            | "aplausos"
            | "applausi"
            | "audience applause"
            | "opening applause"
            | "closing applause"
            | "final applause"
            | "orchestra tuning"
            | "tuning up"
    )
}

/// Whether a work tag represents a non-musical artifact, non-royalty marker,
/// or placeholder composer label rather than a real composition.
pub fn is_excluded_work(work: &str) -> bool {
    let trimmed = work.trim();
    if trimmed.is_empty() {
        return false;
    }
    let normalized = fold(trimmed).split_whitespace().collect::<Vec<_>>().join(" ");
    matches!(normalized.as_str(), "non-royalty bearing" | "non royalty bearing")
        || normalized.starts_with("non-royalty bearing:")
        || normalized.starts_with("non royalty bearing:")
        || normalized.starts_with("non-royalty bearing -")
        || normalized.starts_with("non royalty bearing -")
        || is_non_musical_title(trimmed)
        || crate::classical::is_placeholder_composer(trimmed)
}

/// Whether a track's work metadata should be suppressed because its title is
/// non-musical, its work tag is excluded, or its composers are explicitly non-applicable.
pub fn suppress_track_work(title: &str, work: &str, raw_composers: &[String]) -> bool {
    let non_applicable = !raw_composers.is_empty()
        && raw_composers.iter().all(|name| crate::classical::is_non_applicable_composer(name));
    non_applicable || is_non_musical_title(title) || is_excluded_work(work)
}

/// The work a lookup proposes for a track, or `None` when it adds nothing:
/// a part's work becomes the whole work, and a song's own title is dropped.
pub fn proposed_work(work: &str, title: &str) -> Option<String> {
    let work = work.trim();
    let whole = work_of_part(work).unwrap_or(work);
    if whole.is_empty()
        || is_non_musical_title(title)
        || is_excluded_work(work)
        || is_excluded_work(whole)
        || repeats_title(whole, title) && !has_catalogue(whole)
    {
        return None;
    }
    Some(whole.to_string())
}

#[cfg(test)]
mod tests;
