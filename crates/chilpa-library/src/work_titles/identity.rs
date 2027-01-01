//! Display title selection for merged classical compositions.

use super::{has_catalogue, without_qualifiers};

fn has_year(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_digit())
        .any(|digits| digits.len() == 4 && (digits.starts_with("19") || digits.starts_with("20")))
}

fn has_release_qualifier(title: &str) -> bool {
    let trimmed = title.trim();
    let stripped = without_qualifiers(trimmed);
    if stripped == trimmed {
        return false;
    }
    let tail = trimmed.strip_prefix(stripped).unwrap_or("").trim().to_lowercase();
    if tail.contains('[') && tail.contains(']') {
        return true;
    }
    ["live", "remaster", "version", "mix", "edit", "demo", "acoustic", "mono", "stereo", "recording", "bonus"]
        .iter()
        .any(|word| tail.contains(word))
        || has_year(&tail)
}

fn has_key_or_subtitle(title: &str) -> bool {
    let lower = title.to_lowercase();
    lower.contains(" major")
        || lower.contains(" minor")
        || lower.contains("-dur")
        || lower.contains("-moll")
        || lower.contains('"')
}

/// Selects the cleanest, most informative display title among candidates for
/// the same merged composition without stripping legitimate work subtitles.
pub fn choose_display_title<'a>(candidates: impl IntoIterator<Item = (&'a str, usize)>) -> String {
    let mut best: Option<((bool, bool, bool, usize, usize), String, String)> = None;
    for (raw, count) in candidates {
        let candidate = raw.trim();
        if candidate.is_empty() {
            continue;
        }
        let score = (
            has_catalogue(candidate),
            !has_release_qualifier(candidate),
            has_key_or_subtitle(candidate),
            count,
            candidate.chars().count(),
        );
        let lower = candidate.to_lowercase();
        let replace = match &best {
            None => true,
            Some((best_score, best_lower, _)) => score > *best_score || (score == *best_score && lower < *best_lower),
        };
        if replace {
            best = Some((score, lower, candidate.to_string()));
        }
    }
    best.map(|(_, _, title)| title).unwrap_or_default()
}
