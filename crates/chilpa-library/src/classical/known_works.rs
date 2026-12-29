//! Works that releases tag both with and without their catalogue number. One
//! title for both keeps them one work. The list is closed on purpose: a title
//! alone rarely names a single work, so nothing is inferred from likeness.
use super::canonical_composer_key;
use crate::store::query::fold;
use std::collections::HashMap;
use std::sync::OnceLock;

const WORKS: &str = include_str!("../../data/known-works.tsv");

/// By folded title: the composer's key and the title shown.
fn table() -> &'static HashMap<String, Vec<(String, String)>> {
    static TABLE: OnceLock<HashMap<String, Vec<(String, String)>>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table: HashMap<String, Vec<(String, String)>> = HashMap::new();
        for line in WORKS.lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
            let mut columns = line.split('\t');
            let (Some(composer), Some(number), Some(titles)) = (columns.next(), columns.next(), columns.next()) else { continue };
            let composer = canonical_composer_key(composer);
            let shown = format!("{}, {number}", titles.split('|').next().unwrap_or_default());
            for title in titles.split('|') {
                for spelled in [title.to_string(), format!("{title}, {number}")] {
                    table.entry(comparable(&spelled)).or_default().push((composer.clone(), shown.clone()));
                }
            }
        }
        table
    })
}

/// Releases print a range of numbers with a hyphen or with a dash.
fn comparable(title: &str) -> String { fold(title.trim()).replace(['–', '—'], "-") }

/// The title of the work `title` names, with its catalogue number, when the
/// list has it for one of `composers`.
pub fn known_work(title: &str, composers: &[String]) -> Option<&'static str> {
    let named = table().get(&comparable(title))?;
    composers.iter().find_map(|name| {
        let key = canonical_composer_key(name);
        named.iter().find(|(composer, _)| *composer == key).map(|(_, shown)| shown.as_str())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(title: &str, composer: &str) -> Option<&'static str> { known_work(title, &[composer.to_string()]) }

    #[test]
    fn a_listed_title_gains_its_number_and_any_other_stays() {
        assert_eq!(found("Die Walküre", "Richard Wagner"), Some("Die Walküre, WWV 86B"));
        assert_eq!(found("die walküre, wwv 86b", "Wagner, Richard"), Some("Die Walküre, WWV 86B"));
        assert_eq!(found("15 Inventions, BWV 772-786", "Johann Sebastian Bach"), Some("15 Inventions, BWV 772–786"));
        assert_eq!(found("Duet for Flute and Violin, Wq. 140", "Carl Philipp Emanuel Bach"),
            Some("Duet for Flute and Violin in E minor, H. 598, Wq. 140"));
        assert_eq!(found("Siegfried Idyll", "Richard Wagner"), None);
        assert_eq!(found("Tannhäuser, WWV 70 - Paris version", "Richard Wagner"), None);
        assert_eq!(found("Lohengrin", "Franz Liszt"), None);
        assert_eq!(known_work("Lohengrin", &[]), None);
    }
}
