//! How a list of works is ordered and gathered: by name, by composer, by
//! catalogue number or by how many recordings there are, alone or under its
//! composers, albums or forms. Works arrive counting up by name, and every
//! other order keeps that one among equals.
use crate::classical::{catalogue_number, composer_key, facts::work_facts, person_composer};
use crate::store::compositions::Composition;
use std::cmp::{Ordering, Reverse};
use std::collections::HashMap;

/// Whether `order` is the one works already stream in, up or down.
pub fn by_name(order: &str) -> bool { !matches!(base(order), "composer" | "recordings" | "catalogue") }

/// Whether every work is needed before the first row is known.
pub fn whole(order: &str, group: &str) -> bool { !by_name(order) || matches!(group, "composer" | "album" | "form") }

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

/// The table's composer when the credit is that person's whole name.
fn person(name: &str) -> &str { person_composer(name).map_or(name, |known| known.name) }

/// Puts works that count up by name in `order`: "composer", "catalogue",
/// "recordings" (the most first; "-asc" the fewest) or "name", with "-desc"
/// the other way. By catalogue number the works of each composer stay
/// together, unless they are all of `one_composer`; a work without a number
/// goes last by name, whichever way the numbers count.
pub fn sort<T>(works: &mut [T], order: &str, one_composer: bool, work: impl Fn(&T) -> &Composition) {
    let descending = order.ends_with("-desc");
    match base(order) {
        "catalogue" => {
            let number = |row: &T| { let work = work(row); catalogue_number(work.catalogue_number.as_deref().unwrap_or(""), &work.title, &work.composers) };
            if descending {
                works.sort_by_cached_key(|row| { let number = number(row); (number.is_none(), Reverse(number)) });
            } else {
                works.sort_by_cached_key(|row| { let number = number(row); (number.is_none(), number) });
            }
            if one_composer { return; }
            works.sort_by_cached_key(|row| {
                let names: Vec<_> = work(row).composers.iter().map(|name| name.trim()).filter(|name| !name.is_empty()).map(person).collect();
                (names.is_empty(), chilpa_collate::natural_key(&names.join(" / ")))
            });
        }
        "composer" => works.sort_by(|a, b| named(&authors(work(a)), &authors(work(b)), descending)),
        "recordings" if order.ends_with("-asc") => works.sort_by_key(|row| work(row).recordings),
        "recordings" => works.sort_by_key(|row| std::cmp::Reverse(work(row).recordings)),
        _ if descending => works.reverse(),
        _ => {}
    }
}

/// Puts `works` in `order` and gathers them under what `group` names, or
/// under nothing. "album" is also an order, of works under albums: the one
/// they play in there. `titles` names the albums.
pub fn arrange<T>(works: &mut [T], order: &str, group: &str, one_composer: bool, titles: &HashMap<i64, String>, work: impl Fn(&T) -> &Composition) -> Vec<Group> {
    sort(works, order, one_composer || group == "composer", &work);
    let list: Vec<&Composition> = works.iter().map(&work).collect();
    match group {
        "composer" => under_composers(list, order),
        "form" => under_forms(list),
        "album" => {
            let mut groups = under_albums(list.iter().copied(), titles);
            if order == "album" {
                for group in &mut groups {
                    let start = |at: &usize| list[*at].places.iter().find(|place| place.album == group.album).map(|place| (place.disc, place.number, place.track));
                    group.works.sort_by_key(|at| { let start = start(at); (start.is_none(), start) });
                }
            }
            groups
        }
        _ => Vec::new(),
    }
}

/// A work as the album it is listed under has it: that album's length,
/// tracks, source and first track, and its place there alone. How many
/// recordings there are is still the whole library's.
pub fn on_album(work: &Composition, album: i64) -> Composition {
    let mut shown = work.clone();
    shown.places.retain(|place| place.album == album);
    if let Some(place) = shown.places.first() {
        (shown.tracks, shown.duration_ms, shown.example_track) = (place.tracks, place.duration_ms, place.track);
        shown.sources = vec![place.source.clone()];
    }
    shown
}

/// Works under one composer, album or form, as positions in the list given.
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
            let name = person(name);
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

/// Gathers `works` under the form each one shows, those of none known last.
fn under_forms<'a>(works: impl IntoIterator<Item = &'a Composition>) -> Vec<Group> {
    let mut groups = Groups::default();
    for (at, work) in works.into_iter().enumerate() {
        let form = work_facts(work).form.unwrap_or_default();
        let text = |field: &str| form[field].as_str().unwrap_or_default();
        groups.add(text("value").to_string(), text("label"), 0, at);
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
    use crate::store::compositions::Place;

    fn work(title: &str, composers: &[&str], recordings: usize, albums: &[i64]) -> Composition {
        Composition { key: title.into(), title: title.into(), composers: composers.iter().map(|name| name.to_string()).collect(),
            albums: albums.len(), album_ids: albums.to_vec(), tracks: 1, recordings, duration_ms: 0, example_track: 1, sources: Vec::new(),
            classical_genre: true, work_type: None, catalogue_number: None, composed_year: None, instrumentation: None, has_sections: false, places: Vec::new() }
    }
    fn works() -> Vec<Composition> {
        vec![work("3 Dances", &["Wolfgang Amadeus Mozart"], 1, &[7]), work("4 Duets", &["Johann Sebastian Bach"], 3, &[9]),
            work("Ave", &["Wolfgang Amadeus Mozart"], 3, &[7, 9]), work("Loose", &[], 2, &[]),
            work("Pair", &["Johann Sebastian Bach", "Ferruccio Busoni"], 1, &[404])]
    }
    fn titles(list: &[Composition]) -> Vec<&str> { list.iter().map(|work| work.title.as_str()).collect() }

    #[test]
    fn an_order_keeps_the_names_counting_up_among_equals() {
        let ordered = |order: &str| { let mut list = works(); sort(&mut list, order, false, |work| work); titles(&list).join(",") };
        assert_eq!(ordered("name"), "3 Dances,4 Duets,Ave,Loose,Pair");
        assert_eq!(ordered("name-desc"), "Pair,Loose,Ave,4 Duets,3 Dances");
        assert_eq!(ordered("composer"), "4 Duets,Pair,3 Dances,Ave,Loose");
        assert_eq!(ordered("composer-desc"), "3 Dances,Ave,Pair,4 Duets,Loose", "a work without a composer stays last");
        assert_eq!(ordered("recordings"), "4 Duets,Ave,Loose,3 Dances,Pair");
        assert_eq!(ordered("recordings-asc"), "3 Dances,Pair,Loose,4 Duets,Ave");
        assert!(by_name("name-desc") && by_name("") && by_name("albums") && !by_name("composer-desc") && !by_name("recordings-asc"));
        assert!(whole("catalogue", "") && whole("name", "form") && whole("album", "album") && !whole("name-desc", ""));
    }

    const BACH: &str = "Johann Sebastian Bach";

    #[test]
    fn a_catalogue_number_orders_each_composers_works() {
        let stored = Composition { catalogue_number: Some("BWV 147".into()), ..work("Herz und Mund", &[BACH], 1, &[]) };
        let list = [work("Aria", &[BACH], 1, &[]), stored, work("Chorale", &["J. Unknown"], 1, &[]), work("Loose, Op. 1", &[], 1, &[]),
            work("Partita, BWV 1004", &["Bach, Johann Sebastian"], 1, &[]), work("Requiem, K. 626", &["Wolfgang Amadeus Mozart"], 1, &[]), work("Suite, BWV 1007", &[BACH], 1, &[]),
            work("Trio, Op. 9", &[BACH], 1, &[]), work("Vesperae, K. 339", &["Wolfgang Amadeus Mozart"], 1, &[])];
        let ordered = |order: &str, one: bool| { let mut list = list.to_vec(); sort(&mut list, order, one, |work| work); titles(&list).join("; ") };
        assert_eq!(ordered("catalogue", false), "Chorale; Herz und Mund; Partita, BWV 1004; Suite, BWV 1007; Trio, Op. 9; Aria; Vesperae, K. 339; Requiem, K. 626; Loose, Op. 1");
        assert_eq!(ordered("catalogue-desc", false), "Chorale; Trio, Op. 9; Suite, BWV 1007; Partita, BWV 1004; Herz und Mund; Aria; Requiem, K. 626; Vesperae, K. 339; Loose, Op. 1");
        let shared = [work("Chaconne, BWV 1004", &["Ferruccio Busoni", BACH], 1, &[]), work("Prelude, BWV 846", &[BACH], 1, &[])];
        let mut one = shared.to_vec(); sort(&mut one, "catalogue", true, |work| work);
        assert_eq!(titles(&one), ["Prelude, BWV 846", "Chaconne, BWV 1004"], "one composer's list is one run of numbers");
        let mut under = shared.to_vec();
        let groups = arrange(&mut under, "catalogue", "composer", false, &HashMap::new(), |work| work);
        assert_eq!(told(&groups), [("Ferruccio Busoni".to_string(), vec![1]), (BACH.to_string(), vec![0, 1])]);
    }

    fn place(album: i64, disc: i64, number: i64, track: i64) -> Place {
        Place { album, disc, number, track, tracks: 1, duration_ms: 100, plugin: String::new(), source: String::new() }
    }

    #[test]
    fn works_under_an_album_play_in_its_order() {
        let on = |title: &str, places: &[Place]| Composition { places: places.to_vec(), ..work(title, &[BACH], 1, &places.iter().map(|place| place.album).collect::<Vec<_>>()) };
        let list = [on("Partita 1", &[place(7, 1, 5, 15), place(9, 1, 1, 91)]), on("Partita 2", &[place(7, 2, 1, 21)]), on("Sonata 1", &[place(7, 1, 1, 11), place(9, 1, 10, 99)]), on("Sonata 9", &[place(9, 1, 9, 98)])];
        let names = HashMap::from([(7, "A".to_string()), (9, "B".to_string())]);
        let under = |order: &str| { let mut list = list.to_vec(); arrange(&mut list, order, "album", false, &names, |work| work).iter().map(|group| group.works.iter().map(|at| list[*at].title.clone()).collect::<Vec<_>>().join(", ")).collect::<Vec<_>>() };
        assert_eq!(under("album"), ["Sonata 1, Partita 1, Partita 2", "Partita 1, Sonata 9, Sonata 1"]);
        assert_eq!(under("name"), ["Partita 1, Partita 2, Sonata 1", "Partita 1, Sonata 1, Sonata 9"], "an order that was chosen wins");
        assert_eq!(under("name-desc")[0], "Sonata 1, Partita 2, Partita 1");
    }

    #[test]
    fn a_work_under_an_album_is_the_one_on_it() {
        let mut places = Vec::new();
        for (album, number, track) in [(7, 2, 12), (-9, 4, -4), (7, 1, 13), (0, 1, 50)] {
            Place { plugin: if album < 0 { "guest".into() } else { String::new() }, source: format!("from {album}"), ..place(album, 1, number, track) }.count(&mut places);
        }
        let whole = Composition { places, tracks: 4, duration_ms: 400, sources: vec!["from 7".into(), "from -9".into()], ..work("Suite", &[BACH], 3, &[-9, 7]) };
        let local = on_album(&whole, 7);
        assert_eq!((local.tracks, local.duration_ms, local.example_track, local.recordings), (2, 200, 13, 3));
        assert_eq!((local.sources, local.places[0].recording()), (vec!["from 7".to_string()], r#"["library",7,""]"#.to_string()));
        assert_eq!(on_album(&whole, -9).places[0].recording(), r#"["source:guest",-9,""]"#);
        let loose = on_album(&whole, 0);
        assert_eq!((loose.tracks, loose.places.len()), (4, 0), "a work under no album stays whole");
    }

    #[test]
    fn works_are_under_the_form_they_show() {
        let typed = Composition { work_type: Some("Concerto".into()), ..work("Spring", &["Antonio Vivaldi"], 1, &[]) };
        let pair = Composition { work_type: Some("Prelude and Fugue".into()), ..work("BWV 895", &[BACH], 1, &[]) };
        let mut list = vec![work("Aus der Tiefen", &[BACH], 1, &[]), pair, work("Cello Suite, BWV 1008", &[BACH], 1, &[]), work("Concerto, RV 93", &["Antonio Vivaldi"], 1, &[]),
            work("Concerto, BWV 1052", &[BACH], 1, &[]), work("Orchestral Suite, BWV 1066", &[BACH], 1, &[]), work("Prelude and Fugue, BWV 532", &[BACH], 1, &[]), typed, work("Suite, BWV 807", &[BACH], 1, &[])];
        let groups = arrange(&mut list, "catalogue", "form", false, &HashMap::new(), |work| work);
        let shown: Vec<_> = groups.iter().map(|group| (group.name.as_str(), group.works.iter().map(|at| list[*at].title.as_str()).collect::<Vec<_>>().join("; "))).collect();
        assert_eq!(shown, [("Concerto", "Concerto, RV 93; Spring; Concerto, BWV 1052".to_string()),
            ("Prelude and fugue", "Prelude and Fugue, BWV 532; BWV 895".to_string()), ("Suite", "Suite, BWV 807; Cello Suite, BWV 1008; Orchestral Suite, BWV 1066".to_string()), ("", "Aus der Tiefen".to_string())]);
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
