//! Where a work stands in a catalogue of its composer's works, for ordering:
//! "BWV 846", "Hob. XVI:52", "Op. 27 No. 2". The composer's own catalogue
//! comes before an opus number, which publishers gave.

use super::attribution::{numbered, CATALOGUE_COMPOSERS};
use super::composer;

/// A stated number whose catalogue the table does not know ("Hess 15").
const OTHER: usize = 100;
/// Numbers any composer may have, in the order they are listed.
const SHARED: &[&[&str]] = &[&["op", "opus"], &["woo"], &["anh"]];
const FIRST_SHARED: usize = 200;

/// Orders by catalogue, then its appendix ("BWV Anh. 113") after its numbers,
/// then the number itself as a person counts.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CatalogueNumber {
    catalogue: usize,
    appendix: bool,
    number: String,
}

/// The number of a work: the one stored for it, or the one its title prints.
/// A title that says more of the same number ("Op. 27 No. 2") is kept whole.
pub fn catalogue_number(stored: &str, title: &str, composers: &[String]) -> Option<CatalogueNumber> {
    let stored = stored.trim();
    let stated = printed(stored, composers).or_else(|| {
        stored.contains(|c: char| c.is_ascii_digit()).then(|| CatalogueNumber {
            catalogue: if stored.starts_with(|c: char| c.is_ascii_digit()) { FIRST_SHARED } else { OTHER },
            appendix: false,
            number: plain(stored),
        })
    });
    let titled = printed(title, composers);
    let best = match (stated, titled) {
        (Some(stated), Some(titled)) => {
            let same = (stated.catalogue, stated.appendix) == (titled.catalogue, titled.appendix);
            let fuller = same && titled.number.strip_prefix(&stated.number).is_some_and(|rest| rest.starts_with(' '));
            if fuller || titled.catalogue < stated.catalogue { titled } else { stated }
        }
        (stated, titled) => stated.or(titled)?,
    };
    Some(CatalogueNumber { number: chilpa_collate::natural_key(&best.number), ..best })
}

/// Normalized composer-aware catalogue identifier for identity matching
/// (e.g. `"bwv:232"`, `"bwv:anh:113"`, `"op:27:2"`, `"hob:16:52"`, `"k:626"`).
/// Single-letter prefixes only match their owning composer, specialist
/// catalogues outrank opus numbers, and ranges stay distinct from single works.
pub fn catalogue_identity(title: &str, composers: &[String]) -> Option<String> {
    let found = printed(title, composers)?;
    let prefix = if found.catalogue < CATALOGUE_COMPOSERS.len() {
        CATALOGUE_COMPOSERS[found.catalogue].0
    } else {
        SHARED[found.catalogue - FIRST_SHARED][0]
    };
    let number = found.number.replace(' ', ":");
    if found.appendix {
        Some(format!("{prefix}:anh:{number}"))
    } else {
        Some(format!("{prefix}:{number}"))
    }
}

fn printed(text: &str, composers: &[String]) -> Option<CatalogueNumber> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    numbered(&tokens).into_iter().filter_map(|found| {
        let before = found.at.checked_sub(1).map(|at| bare(tokens[at])).unwrap_or_default();
        let (catalogue, appendix) = match found.prefix.as_str() {
            "anh" => own(&before, composers).map(|own| (own, true)).or_else(|| Some((shared("anh")?, false)))?,
            // "Op. posth. 72" is an opus like any other.
            "posth" | "posthumous" => (shared(&before)?, false),
            prefix => (own(prefix, composers).or_else(|| shared(prefix))?, false),
        };
        let mut number = plain(found.number);
        let mut rest = tokens[found.last + 1..].iter().copied();
        let mut next = rest.next();
        // "Hob. XVI: 52"
        if found.number.ends_with(':') && next.is_some_and(|word| word.starts_with(|c: char| c.is_ascii_digit())) {
            number = format!("{number} {}", plain(next.unwrap_or_default()));
            next = rest.next();
        }
        if let Some(part) = next.and_then(|word| part_number(word, rest.next())) { number = format!("{number} {part}"); }
        Some(CatalogueNumber { catalogue, appendix, number })
    }).min_by_key(|found| found.catalogue)
}

/// The place in the table of a catalogue of one of these composers. A name of
/// three letters is only ever a catalogue's; a shorter one is a common letter.
fn own(prefix: &str, composers: &[String]) -> Option<usize> {
    let prefix = if prefix == "kv" { "k" } else { prefix };
    let at = CATALOGUE_COMPOSERS.iter().position(|(name, _)| *name == prefix)?;
    let theirs = || composers.iter().filter_map(|name| composer(name)).any(|known| CATALOGUE_COMPOSERS[at].1.contains(&known.name));
    (prefix.len() >= 3 || theirs()).then_some(at)
}

fn shared(prefix: &str) -> Option<usize> {
    SHARED.iter().position(|names| names.contains(&prefix)).map(|at| FIRST_SHARED + at)
}

fn bare(token: &str) -> String { token.trim_start_matches(['(', '[']).trim_end_matches('.').to_lowercase() }

/// The number in "No. 2", "No.2" or "Nr. 2", right after a catalogue number.
fn part_number(word: &str, next: Option<&str>) -> Option<String> {
    let word = word.trim_start_matches(['(', '[']).to_lowercase();
    let rest = ["nos", "no", "nr", "n°", "nº", "№", "#"].iter().find_map(|name| word.strip_prefix(name))?.trim_start_matches('.');
    let number = if rest.is_empty() { next? } else { rest };
    number.starts_with(|c: char| c.is_ascii_digit()).then(|| plain(number))
}

/// A number as it is compared: its parts apart ("27/2" is "27 2") and a
/// leading Roman numeral counted ("XVI:52" is "16 52", "XVIIa:1" is "17a 1").
fn plain(number: &str) -> String {
    let number = number.trim_start_matches(['(', '[']);
    let end = number.find([',', ';', ')', ']']).unwrap_or(number.len());
    let mut parts: Vec<String> = number[..end].split(|c: char| !c.is_alphanumeric()).filter(|part| !part.is_empty()).map(str::to_lowercase).collect();
    if let Some(first) = parts.first_mut() {
        let printed = number.trim_start_matches(|c: char| !c.is_alphanumeric());
        let roman = &printed[..printed.find(|c| !matches!(c, 'I' | 'V' | 'X' | 'L')).unwrap_or(printed.len())];
        if let Some(value) = crate::work_titles::letter_numeral_value(roman).filter(|_| first.len() <= roman.len() + 1) { *first = format!("{value}{}", &first[roman.len()..]); }
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordered(composer: &str, titles: &[&str]) -> Vec<String> {
        let composers = [composer.to_string()];
        let mut list: Vec<_> = titles.iter().rev().map(|title| (catalogue_number("", title, &composers), title.to_string())).collect();
        list.sort_by_key(|(number, _)| (number.is_none(), number.clone()));
        list.into_iter().map(|(_, title)| title).collect()
    }

    #[test]
    fn catalogue_numbers_count_as_a_person_counts_them() {
        for (composer, titles) in [
            ("Johann Sebastian Bach", &["Aria, BWV 9", "Prelude, BWV 846", "Preludes, BWV 846–869", "Prelude, BWV 846a", "Suite, BWV 1007", "Minuet, BWV Anh. 113", "Chorale"][..]),
            ("Ludwig van Beethoven", &["Trio, Op. 9", "Trio, Op.10 No.3", "Sonatas, Op. 27", "Sonata, Op. 27 No. 2", "Sonata, Op. 27, Nr. 10", "Symphony, opus 125", "Bagatelle, WoO 59", "Allegretto"]),
            ("Wolfgang Amadeus Mozart", &["Minuet, K. 6", "Exsultate, KV 165", "Sonata, K. 299/297c", "Aria, K.300", "Quartets, Op. 10"]),
            ("Joseph Haydn", &["Symphony, Hob. I:9", "Symphony, Hob.I:104", "Sonata, Hob. IX:1", "Sonata, Hob. XVI/40", "Sonata, Hob. XVI: 52", "Concerto, Hob. XVIIa:1", "Quartet, Op. 76 No. 3"]),
            ("Franz Schubert", &["Song in D, 3 verses, D. 118", "Sonata, D 960", "Trio, Op. 100"]),
            ("Antonio Vivaldi", &["Spring, Op. 8 No. 1, RV 269", "Winter, RV 297", "Concerto, Op. 3 No. 6"]),
            ("Richard Wagner", &["Lohengrin, WWV 75", "Parsifal, WWV 111", "Idyll"]),
            ("Frédéric Chopin", &["Waltz, Op. 64 No. 1", "Nocturne, Op. posth. 72 No. 1", "Mazurka"]),
        ] {
            assert_eq!(ordered(composer, titles), titles, "{composer}");
        }
    }

    #[test]
    fn a_letter_is_a_catalogue_only_of_its_composer() {
        let of = |title: &str, name: &str| catalogue_number("", title, &[name.to_string()]);
        assert!(of("Sonata in D 3", "Franz Schubert").is_some());
        assert_eq!(of("Sonata in D 3", "Ludwig van Beethoven"), None);
        assert_eq!(of("Symphony No. 5", "Ludwig van Beethoven"), None);
        assert_eq!(of("K. 331", "W.A. Mozart"), of("KV 331", "Wolfgang Amadeus Mozart"));
    }

    #[test]
    fn a_stored_number_wins_unless_the_title_says_more_of_it() {
        let composers = ["Ludwig van Beethoven".to_string()];
        let of = |stored: &str, title: &str| catalogue_number(stored, title, &composers);
        assert_eq!(of("Op. 27", "Sonata, Op. 27 No. 2"), of("", "Op. 27 No. 2"));
        assert_eq!(of("Op. 2", "Sonata, Op. 27"), of("", "Op. 2"));
        assert_eq!(of("27", "Moonlight"), of("", "Op. 27"));
        assert!(of("Hess 15", "Fidelio") < of("", "Op. 1") && of("Hess 9", "") < of("Hess 15", ""));
        assert_eq!(of(" ", "Fidelio"), None);
    }

    #[test]
    fn catalogue_identity_normalizes_spellings_and_stays_composer_aware() {
        let id = |title: &str, name: &str| catalogue_identity(title, &[name.to_string()]);
        assert_eq!(id("Mass in B minor, BWV 232", "Johann Sebastian Bach"), Some("bwv:232".into()));
        assert_eq!(id("Minuet, BWV Anh. 113", "Johann Sebastian Bach"), Some("bwv:anh:113".into()));
        assert_ne!(id("The Well-Tempered Clavier, BWV 846–869", "Johann Sebastian Bach"), id("Prelude, BWV 846", "Johann Sebastian Bach"));
        for op in ["Sonata, Op. 27 No. 2", "Sonata, Op. 27/2", "Sonata, Op.27, Nr. 2"] {
            assert_eq!(id(op, "Ludwig van Beethoven"), Some("op:27:2".into()), "{op}");
        }
        assert_eq!(id("Nocturne, Op. posth. 72 No. 1", "Frédéric Chopin"), id("Nocturne, Op. 72 No. 1", "Frédéric Chopin"));
        for hob in ["Sonata, Hob. XVI:52", "Sonata, Hob. XVI: 52", "Sonata, Hob. XVI/52"] {
            assert_eq!(id(hob, "Joseph Haydn"), Some("hob:16:52".into()), "{hob}");
        }
        assert_eq!(id("Requiem, K. 626", "Wolfgang Amadeus Mozart"), Some("k:626".into()));
        assert_eq!(id("Requiem, KV 626", "W.A. Mozart"), Some("k:626".into()));
        assert_eq!(id("Sonata, D. 960", "Franz Schubert"), Some("d:960".into()));
        assert_eq!(id("Sonata, D 960", "Franz Schubert"), Some("d:960".into()));
        assert_eq!(id("Sonata in D 3", "Ludwig van Beethoven"), None);
        assert_eq!(id("Spring, Op. 8 No. 1, RV 269", "Antonio Vivaldi"), Some("rv:269".into()));
    }
}
