//! Classical composer table and canonicalization shared across local library
//! queries and discovery without adding crate dependencies or network I/O.

use crate::store::query::fold;
use std::collections::HashMap;
use std::sync::OnceLock;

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

fn table() -> &'static (Vec<Composer>, HashMap<String, usize>) {
    static TABLE: OnceLock<(Vec<Composer>, HashMap<String, usize>)> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut list = Vec::new();
        let mut keys = HashMap::new();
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
            list.push(Composer { name, born: born.parse().ok(), died: died.parse().ok(), period });
        }
        (list, keys)
    })
}

pub fn composers() -> &'static [Composer] {
    &table().0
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

fn match_by_initials(list: &'static [Composer], name: &str) -> Option<&'static Composer> {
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
    let mut found: Option<&'static Composer> = None;
    for candidate in list {
        let candidate_tokens = name_tokens(candidate.name);
        if candidate_tokens.len() < 2 || candidate_tokens.last() != Some(surname) {
            continue;
        }
        let candidate_given = &candidate_tokens[..candidate_tokens.len() - 1];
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
            found = Some(candidate);
        }
    }
    found
}

/// The table's composer for a credited name, also when printed "Last, First"
/// or with unambiguous initials ("G. Mahler", "J.S. Bach").
pub fn composer(name: &str) -> Option<&'static Composer> {
    let (list, keys) = table();
    keys.get(&key(name))
        .or_else(|| {
            name.split_once(',')
                .filter(|(_, first)| !first.contains(','))
                .and_then(|(last, first)| keys.get(&key(&format!("{} {}", first.trim(), last.trim()))))
        })
        .map(|at| &list[*at])
        .or_else(|| match_by_initials(list, name))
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
}
