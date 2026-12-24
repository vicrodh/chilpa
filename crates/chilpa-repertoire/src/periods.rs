//! The library's composers by period, newest period first.
use chilpa_library::classical::{facts::period_label, person_composer};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// How many composers a period shows before its "Explore".
pub const CAP: usize = 12;

/// The composer table's periods, newest first, with the years they are
/// commonly given. They overlap, as the music does; the table places each
/// composer, not these years.
const PERIODS: [(&str, &str); 7] = [
    ("contemporary", "1950–"),
    ("modern", "1890–1975"),
    ("romantic", "1800–1910"),
    ("classical", "1730–1820"),
    ("baroque", "1600–1750"),
    ("renaissance", "1400–1600"),
    ("medieval", "500–1400"),
];

/// The timeline of `people`, each with how many records the library has of
/// them: every period that has one, or `only` that period and whole. A
/// longer period shows the composers with the most records; those shown are
/// in name order. `portrait` finds the picture of one that is shown.
pub fn document(people: Vec<(String, usize)>, only: &str, portrait: impl Fn(&str) -> String) -> Value {
    let mut found: BTreeMap<&str, Vec<(String, usize, String)>> = BTreeMap::new();
    let mut seen = std::collections::HashMap::new();
    for (name, albums) in people {
        let Some(known) = person_composer(&name) else { continue };
        let rows = found.entry(known.period).or_default();
        // Two spellings of one person are one entry, under the first.
        if let Some(at) = seen.get(known.name) {
            let row: &mut (String, usize, String) = &mut rows[*at];
            row.1 += albums;
            continue;
        }
        seen.insert(known.name, rows.len());
        rows.push((name, albums, known.years()));
    }
    let periods: Vec<Value> = PERIODS.iter().filter(|(id, _)| only.is_empty() || only == *id).filter_map(|(id, years)| {
        let mut rows = found.remove(id)?;
        let total = rows.len();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| chilpa_collate::natural(&a.0, &b.0)));
        rows.truncate(crate::shown(total, !only.is_empty(), CAP));
        rows.sort_by(|a, b| chilpa_collate::natural(&a.0, &b.0));
        let composers: Vec<Value> = rows.into_iter()
            .map(|(name, albums, years)| json!({"portrait": portrait(&name), "name": name, "albums": albums, "years": years})).collect();
        Some(json!({"id": id, "name": period_label(id), "years": years, "total": total, "composers": composers}))
    }).collect();
    json!({"sections": periods})
}

/// The name of a period, for its tab; empty when there is no such period.
pub fn label(id: &str) -> String { period_label(id) }

#[cfg(test)]
mod tests {
    use super::*;

    fn people(names: &[(&str, usize)]) -> Vec<(String, usize)> { names.iter().map(|(name, albums)| (name.to_string(), *albums)).collect() }
    fn names(section: &Value) -> Vec<&str> { section["composers"].as_array().unwrap().iter().map(|row| row["name"].as_str().unwrap()).collect() }

    #[test]
    fn the_newest_period_is_first_and_an_empty_one_is_left_out() {
        let page = document(people(&[("Johann Sebastian Bach", 9), ("Philip Glass", 1), ("Frédéric Chopin", 2)]), "", |_| String::new());
        let ids: Vec<_> = page["sections"].as_array().unwrap().iter().map(|section| section["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["contemporary", "romantic", "baroque"]);
        assert_eq!(page["sections"][2]["years"], "1600–1750");
        assert_eq!(page["sections"][2]["composers"][0]["years"], "1685–1750");
    }

    #[test]
    fn a_name_the_table_does_not_spell_out_is_left_out() {
        let page = document(people(&[("Robert Smith", 12), ("R. Williams", 3), ("Haydn", 2)]), "", |_| String::new());
        assert_eq!(page["sections"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn every_name_the_table_writes_is_shown_in_its_period() {
        for known in chilpa_library::classical::composers() {
            let page = document(people(&[(known.name, 1)]), known.period, |_| String::new());
            assert_eq!(page["sections"][0]["composers"][0]["name"], known.name);
        }
    }

    #[test]
    fn a_long_period_shows_those_with_the_most_records_by_name_and_explore_all_of_them() {
        let all: Vec<_> = chilpa_library::classical::composers().iter().filter(|known| known.period == "baroque").collect();
        let baroque = &all[..CAP + 5];
        let list: Vec<_> = baroque.iter().enumerate().map(|(at, known)| (known.name.to_string(), at)).collect();
        let page = document(list.clone(), "", |_| String::new());
        let shown = names(&page["sections"][0]);
        assert_eq!((shown.len(), page["sections"][0]["total"].as_u64()), (CAP, Some(CAP as u64 + 5)));
        assert!(!shown.contains(&list[0].0.as_str()) && shown.contains(&list[CAP + 4].0.as_str()));
        assert!(shown.windows(2).all(|pair| chilpa_collate::natural(pair[0], pair[1]).is_lt()));
        let whole = document(list, "baroque", |_| String::new());
        assert_eq!(names(&whole["sections"][0]).len(), CAP + 5);
    }

    #[test]
    fn a_portrait_is_asked_only_for_a_composer_that_is_shown() {
        let asked = std::cell::RefCell::new(Vec::new());
        let page = document(people(&[("Johann Sebastian Bach", 9), ("Frédéric Chopin", 2)]), "romantic", |name| { asked.borrow_mut().push(name.to_string()); "/p.jpg".into() });
        assert_eq!(*asked.borrow(), ["Frédéric Chopin"]);
        assert_eq!(page["sections"][0]["composers"][0]["portrait"], "/p.jpg");
    }

    #[test]
    fn every_period_of_the_table_has_its_years() {
        for known in chilpa_library::classical::composers() {
            assert!(PERIODS.iter().any(|(id, _)| *id == known.period), "{}", known.period);
        }
    }
}
