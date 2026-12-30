//! Joins the discs of one record. A copy puts each disc in a folder of its own, and a player's page
//! shows records, not folders.
use super::{art::parent, Class, Item};
use chilpa_library::album_folder::{disc_number, without_disc};
use std::collections::{BTreeMap, BTreeSet};

/// The album a disc is copied under: the first keeps the record's title, the others add their number.
pub(crate) fn disc_album(record: String, disc: u32) -> String {
    if disc > 1 { format!("{record} - Disc {disc}") } else { record }
}

/// The record and the disc that `disc_album` joined; `None` for any other title.
pub(crate) fn placed(album: &str) -> Option<(&str, u32)> {
    let (record, disc) = album.rsplit_once(" - Disc ")?;
    let number = disc.parse::<u32>().ok().filter(|number| *number > 1 && !record.is_empty())?;
    (disc == number.to_string()).then_some((record, number))
}

/// One record on the player: its folders in disc order, with the disc each one is.
pub(crate) struct Group { pub title: String, pub artist: String, pub folders: Vec<(String, u32)>, pub items: Vec<usize> }

struct Part { set: (String, Class, String, String), disc: u32, record: String, artist: String, group: Group }

/// The disc a title ends in ("Box (CD 2)"), when it ends in one.
fn named_disc(title: &str) -> Option<u32> {
    if without_disc(title) == title.trim() { return None; }
    let lower = title.to_lowercase();
    let at = ["disc", "disk", "cd"].iter().filter_map(|word| lower.rfind(word).map(|at| at + word.len())).max()?;
    let digits: String = lower[at..].chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Titles compare without case and without the dashes `without_disc` may drop.
fn folded(title: &str) -> String {
    title.split_whitespace().filter(|word| !matches!(*word, "-" | "\u{2013}" | "\u{2014}")).collect::<Vec<_>>().join(" ").to_lowercase()
}

fn part(items: &[Item], folder: String, class: Class, indices: Vec<usize>) -> Part {
    let first = &items[indices[0]];
    let above = parent(&folder);
    // Music nobody at Chilpa placed is known by its folders alone: "Record/CD2" is a disc of "Record".
    let inside = if class == Class::Foreign && !above.is_empty() { disc_number(&first.full).map(u32::from) } else { None };
    let (container, artist, title, record, disc) = if let Some(disc) = inside {
        let record = super::views::leaf(&above);
        (above.clone(), super::views::leaf(&parent(&above)), first.album.clone(), record, disc)
    } else {
        let title = if first.album.is_empty() { super::views::leaf(&folder) } else { first.album.clone() };
        let (rest, number) = placed(&title).map_or((title.as_str(), None), |(rest, number)| (rest, Some(number)));
        let disc = number.or_else(|| named_disc(rest)).unwrap_or(1);
        let record = without_disc(rest);
        // A title that names no disc keeps its own spelling.
        let record = if folded(&record) == folded(rest) { rest.to_owned() } else { record };
        (above, first.artist.clone(), title, record, disc)
    };
    Part { set: (container, class, artist.to_lowercase(), folded(&record)), disc, record, artist,
        group: Group { title, artist: first.artist.clone(), folders: vec![(folder, disc)], items: indices } }
}

/// The records of a snapshot's folders. Folders are one record only when they sit side by side, share
/// origin, artist and title, and are each a different disc; anything less certain stays apart.
pub(crate) fn records(items: &[Item], folders: BTreeMap<(String, Class), Vec<usize>>) -> Vec<Group> {
    let mut sets: BTreeMap<_, Vec<Part>> = BTreeMap::new();
    for ((folder, class), indices) in folders {
        let part = part(items, folder, class, indices);
        sets.entry(part.set.clone()).or_default().push(part);
    }
    let mut groups = Vec::new();
    for (set, mut parts) in sets {
        let discs: BTreeSet<u32> = parts.iter().map(|part| part.disc).collect();
        if parts.len() < 2 || discs.len() != parts.len() || set.3.is_empty() {
            // A disc on its own keeps the artist and the name its files give it.
            groups.extend(parts.into_iter().map(|part| part.group));
            continue;
        }
        parts.sort_by_key(|part| part.disc);
        let mut parts = parts.into_iter();
        let Some(first) = parts.next() else { continue };
        let mut group = Group { title: first.record, artist: first.artist, ..first.group };
        for part in parts {
            group.folders.extend(part.group.folders);
            group.items.extend(part.group.items);
        }
        groups.push(group);
    }
    groups.sort_by(|a, b| (&a.folders[0].0, items[a.items[0]].class).cmp(&(&b.folders[0].0, items[b.items[0]].class)));
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Kind;

    /// Folder, origin, artist and album tag of one file each, as the player lists them.
    fn records_of(files: &[(&str, Class, &str, &str)]) -> Vec<(String, String, Vec<u32>)> {
        let items: Vec<Item> = files.iter().map(|(folder, class, artist, album)| {
            let full = format!("{folder}/01.flac");
            Item { path: chilpa_sync::RelativePath::new(&full).unwrap(), full, storage: false, size: 1, class: *class, instance: String::new(), kind: Kind::Media,
                title: "T".into(), artist: (*artist).into(), album: (*album).into(), duplicate: false, key: None }
        }).collect();
        let mut folders: BTreeMap<(String, Class), Vec<usize>> = BTreeMap::new();
        for (index, item) in items.iter().enumerate() { folders.entry((parent(&item.full), item.class)).or_default().push(index); }
        records(&items, folders).into_iter().map(|group| (group.title, group.artist, group.folders.into_iter().map(|(_, disc)| disc).collect())).collect()
    }
    fn mine<'a>(folder: &'a str, album: &'a str) -> (&'a str, Class, &'a str, &'a str) { (folder, Class::This, "Yes", album) }

    #[test]
    fn a_disc_album_is_read_back_as_it_was_written() {
        assert_eq!(disc_album("Fragile".into(), 1), "Fragile");
        assert_eq!(placed("Fragile"), None);
        assert_eq!(placed(&disc_album("Live - Binge".into(), 12)), Some(("Live - Binge", 12)));
        for title in ["Fragile - Disc 1", "Fragile - Disc 02", "Fragile - Disc two", " - Disc 2"] { assert_eq!(placed(title), None, "{title}"); }
    }

    #[test]
    fn the_discs_chilpa_copied_are_one_record_in_disc_order() {
        let found = records_of(&[mine("M/Yes/Fragile", "Fragile"), mine("M/Yes/Fragile - Disc 10", "Fragile - Disc 10"),
            mine("M/Yes/Fragile - Disc 2", "Fragile - Disc 2"), mine("M/Yes/Live - At Home", "Live - At Home"), mine("M/Yes/Live - At Home - Disc 2", "Live - At Home - Disc 2")]);
        assert_eq!(found, [("Fragile".into(), "Yes".into(), vec![1, 2, 10]), ("Live - At Home".into(), "Yes".into(), vec![1, 2])]);
    }

    #[test]
    fn discs_whose_own_tags_name_them_are_one_record_too() {
        let found = records_of(&[mine("M/Yes/Box (Disc 1)", "Box (Disc 1)"), mine("M/Yes/Box (Disc 2) - Disc 2", "Box (Disc 2) - Disc 2")]);
        assert_eq!(found, [("Box".into(), "Yes".into(), vec![1, 2])]);
    }

    #[test]
    fn what_is_not_surely_one_record_stays_apart() {
        let alone = records_of(&[mine("M/Yes/Fragile - Disc 2", "Fragile - Disc 2")]);
        assert_eq!(alone, [("Fragile - Disc 2".into(), "Yes".into(), vec![2])], "a disc on its own says which one it is");
        assert_eq!(records_of(&[mine("M/Yes/Fragile", "Fragile"), mine("M/Yes/fragile_", "fragile"), mine("M/Yes/Fragile - Disc 2", "Fragile - Disc 2")]).len(), 3, "two first discs");
        assert_eq!(records_of(&[mine("M/Yes/Fragile", "Fragile"), ("M/Yes/Fragile - Disc 2", Class::Other, "Yes", "Fragile - Disc 2")]).len(), 2, "another origin");
        assert_eq!(records_of(&[mine("M/Yes/Hits", "Hits"), ("M/Abba/Hits - Disc 2", Class::This, "Abba", "Hits - Disc 2")]).len(), 2, "another artist");
        assert_eq!(records_of(&[mine("M/Yes/Volume 1", "Volume 1"), mine("M/Yes/Volume 2", "Volume 2")]).len(), 2, "volumes are records");
    }

    #[test]
    fn disc_folders_nobody_at_chilpa_placed_are_the_record_above_them() {
        let old = |folder, artist, album| (folder, Class::Foreign, artist, album);
        assert_eq!(records_of(&[old("Old/Yes/Yessongs/CD1", "Yessongs", "CD1"), old("Old/Yes/Yessongs/CD2", "Yessongs", "CD2")]),
            [("Yessongs".into(), "Yes".into(), vec![1, 2])]);
        assert_eq!(records_of(&[old("CD1", "", "CD1"), old("CD2", "", "CD2")]).len(), 2, "no record is named above them");
        assert_eq!(records_of(&[old("Old/Yes/Yessongs/CD2", "Yessongs", "CD2")]), [("CD2".into(), "Yessongs".into(), vec![2])]);
    }
}
