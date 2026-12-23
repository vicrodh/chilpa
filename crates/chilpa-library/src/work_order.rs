//! How a list of works is ordered and gathered: by name, by composer or by
//! how many recordings there are, alone or under its composers or albums.
//! Works arrive counting up by name, and every other order keeps that one
//! among equals.
use crate::classical::{composer_key, person_composer};
use crate::store::compositions::Composition;
use std::cmp::Ordering;
use std::collections::HashMap;

/// Whether `order` is the one works already stream in, up or down.
pub fn by_name(order: &str) -> bool { !matches!(base(order), "composer" | "recordings") }

fn base(order: &str) -> &str { order.strip_suffix("-desc").or_else(|| order.strip_suffix("-asc")).unwrap_or(order) }

fn authors(work: &Composition) -> String {
    work.composers.iter().map(|name| name.trim()).filter(|name| !name.is_empty()).collect::<Vec<_>>().join(" / ")
}

/// Text counts up as a person reads it; what has none goes last either way.
fn named(a: &str, b: &str, descending: bool) -> Ordering {
    a.is_empty().cmp(&b.is_empty()).then_with(|| {
        let order = chilpa_collate::natural_folded(a, b);
        if descending { order.reverse() } else { order }
    })
}

/// Puts works that count up by name in `order`: "composer", "recordings"
/// (the most first; "-asc" the fewest) or "name", with "-desc" the other way.
pub fn sort<T>(works: &mut [T], order: &str, work: impl Fn(&T) -> &Composition) {
    let descending = order.ends_with("-desc");
    match base(order) {
        "composer" => works.sort_by(|a, b| named(&authors(work(a)), &authors(work(b)), descending)),
        "recordings" if order.ends_with("-asc") => works.sort_by_key(|row| work(row).recordings),
        "recordings" => works.sort_by_key(|row| std::cmp::Reverse(work(row).recordings)),
        _ if descending => works.reverse(),
        _ => {}
    }
}

/// Works under one composer or album, as positions in the list given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// Empty for the works that name none.
    pub name: String,
    /// The album, or 0.
    pub album: i64,
    pub works: Vec<usize>,
}

/// Gathers `works` under each of their composers, one spelling per person. A
/// work of two composers is under both. The composers count up by name, or
/// down when the order is the composers' own, turned.
pub fn under_composers<'a>(works: impl IntoIterator<Item = &'a Composition>, order: &str) -> Vec<Group> {
    let mut groups = Groups::default();
    for (at, work) in works.into_iter().enumerate() {
        let mut credited = false;
        for name in work.composers.iter().map(|name| name.trim()).filter(|name| !name.is_empty()) {
            // The table's composer when the credit is that person's whole name.
            let name = person_composer(name).map_or(name, |known| known.name);
            let key = composer_key(name);
            groups.add(if key.is_empty() { name.to_lowercase() } else { key }, name, 0, at);
            credited = true;
        }
        if !credited { groups.add(String::new(), "", 0, at); }
    }
    groups.ordered(order == "composer-desc")
}

/// Gathers `works` under each album they are recorded on, named by `titles`.
/// A work on no album known there is with the ones that have none.
pub fn under_albums<'a>(works: impl IntoIterator<Item = &'a Composition>, titles: &HashMap<i64, String>) -> Vec<Group> {
    let mut groups = Groups::default();
    for (at, work) in works.into_iter().enumerate() {
        let mut placed = false;
        for album in &work.album_ids {
            let Some(title) = titles.get(album) else { continue };
            groups.add(album.to_string(), title, *album, at);
            placed = true;
        }
        if !placed { groups.add(String::new(), "", 0, at); }
    }
    groups.ordered(false)
}

#[derive(Default)]
struct Groups { at: HashMap<String, usize>, list: Vec<Group> }
impl Groups {
    fn add(&mut self, key: String, name: &str, album: i64, work: usize) {
        let list = &mut self.list;
        let at = *self.at.entry(key).or_insert_with(|| { list.push(Group { name: name.to_string(), album, works: Vec::new() }); list.len() - 1 });
        let works = &mut self.list[at].works;
        if works.last() != Some(&work) { works.push(work); }
    }
    fn ordered(mut self, descending: bool) -> Vec<Group> {
        self.list.sort_by(|a, b| named(&a.name, &b.name, descending).then_with(|| a.album.cmp(&b.album)));
        self.list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(title: &str, composers: &[&str], recordings: usize, albums: &[i64]) -> Composition {
        Composition { key: title.into(), title: title.into(), composers: composers.iter().map(|name| name.to_string()).collect(),
            albums: albums.len(), album_ids: albums.to_vec(), tracks: 1, recordings, duration_ms: 0, example_track: 1, sources: Vec::new(),
            classical_genre: true, work_type: None, catalogue_number: None, composed_year: None, instrumentation: None, has_sections: false }
    }
    fn works() -> Vec<Composition> {
        vec![work("3 Dances", &["Wolfgang Amadeus Mozart"], 1, &[7]), work("4 Duets", &["Johann Sebastian Bach"], 3, &[9]),
            work("Ave", &["Wolfgang Amadeus Mozart"], 3, &[7, 9]), work("Loose", &[], 2, &[]),
            work("Pair", &["Johann Sebastian Bach", "Ferruccio Busoni"], 1, &[404])]
    }
    fn titles(list: &[Composition]) -> Vec<&str> { list.iter().map(|work| work.title.as_str()).collect() }

    #[test]
    fn an_order_keeps_the_names_counting_up_among_equals() {
        let ordered = |order: &str| { let mut list = works(); sort(&mut list, order, |work| work); titles(&list).join(",") };
        assert_eq!(ordered("name"), "3 Dances,4 Duets,Ave,Loose,Pair");
        assert_eq!(ordered("name-desc"), "Pair,Loose,Ave,4 Duets,3 Dances");
        assert_eq!(ordered("composer"), "4 Duets,Pair,3 Dances,Ave,Loose");
        assert_eq!(ordered("composer-desc"), "3 Dances,Ave,Pair,4 Duets,Loose", "a work without a composer stays last");
        assert_eq!(ordered("recordings"), "4 Duets,Ave,Loose,3 Dances,Pair");
        assert_eq!(ordered("recordings-asc"), "3 Dances,Pair,Loose,4 Duets,Ave");
        assert!(by_name("name-desc") && by_name("") && by_name("albums") && !by_name("composer-desc") && !by_name("recordings-asc"));
    }

    fn told(groups: &[Group]) -> Vec<(String, Vec<usize>)> { groups.iter().map(|group| (group.name.clone(), group.works.clone())).collect() }

    #[test]
    fn a_work_is_under_every_composer_it_has() {
        let list = works();
        let up = [("Ferruccio Busoni", vec![4]), ("Johann Sebastian Bach", vec![1, 4]), ("Wolfgang Amadeus Mozart", vec![0, 2]), ("", vec![3])];
        assert_eq!(told(&under_composers(&list, "name")), up.clone().map(|(name, at)| (name.to_string(), at)));
        let spelled = [work("One", &["Bach, Johann Sebastian"], 1, &[]), work("Two", &["Johann Sebastian Bach"], 1, &[]), work("Three", &["R. Williams"], 1, &[])];
        assert_eq!(told(&under_composers(&spelled, "name")), [("Johann Sebastian Bach".to_string(), vec![0, 1]), ("R. Williams".to_string(), vec![2])]);
        let down = under_composers(&list, "composer-desc");
        assert_eq!((down[0].name.as_str(), down[3].name.as_str()), ("Wolfgang Amadeus Mozart", ""));
    }

    #[test]
    fn a_work_is_under_every_album_that_records_it() {
        let list = works();
        let names = HashMap::from([(7, "Volume 10".to_string()), (9, "Volume 9".to_string())]);
        let groups = under_albums(&list, &names);
        assert_eq!(told(&groups), [("Volume 9", vec![1, 2]), ("Volume 10", vec![0, 2]), ("", vec![3, 4])].map(|(name, at)| (name.to_string(), at)));
        assert_eq!((groups[0].album, groups[2].album), (9, 0));
    }
}
