//! Several records of the library opened as the discs of one.
//!
//! What it takes for them to be one is worked out here and shown in the
//! form, where it can be changed before anything is saved: one title, one
//! album artist, and a number for every disc.

use crate::draft::{Cell, Draft, Row};
use crate::fields;
use chilpa_library::album_folder::{disc_number, set_folder, title_disc, without_disc};
use chilpa_library::EditTrack;
use std::collections::BTreeSet;

/// Why records cannot be joined.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Apart {
    /// One of them is on a server, which decides what its records are.
    Hosted,
    /// They are not in one folder, so the library would not read them as
    /// one set.
    Folders,
}

/// The most records a join takes: past it the selection is not one set.
const MOST: usize = 100;

/// The records chosen, as the key the editor opens to join them. Empty when
/// they are not several of the library's own, or too many to be one set.
pub fn join_key(chosen: &[i64]) -> String {
    let several = (2..=MOST).contains(&chosen.len()) && chosen.iter().all(|id| *id > 0);
    if several { format!("[{}]", chosen.iter().map(i64::to_string).collect::<Vec<_>>().join(",")) } else { String::new() }
}

/// Whether the tracks of several records can be one record's.
pub fn joinable<'a>(tracks: impl IntoIterator<Item = &'a EditTrack>) -> Result<(), Apart> {
    let mut folders = BTreeSet::new();
    for track in tracks {
        if track.hosted.is_some() {
            return Err(Apart::Hosted);
        }
        folders.insert(set_folder(&track.external_id));
    }
    if folders.len() > 1 { Err(Apart::Folders) } else { Ok(()) }
}

/// A disc of one of the records: which record, and the number it has now.
type Disc = (usize, Option<u32>);

/// The number each disc has in the set. Numbers that already tell every
/// disc apart are kept; then the ones their folders, images or titles
/// say; and else they are counted, record by record.
fn numbered(discs: &[(Disc, Option<u32>, String)]) -> Vec<(Disc, u32)> {
    let distinct = |numbers: Vec<Option<u32>>| {
        let all: Option<Vec<u32>> = numbers.into_iter().collect();
        all.filter(|all| !all.contains(&0) && all.iter().collect::<BTreeSet<_>>().len() == all.len())
    };
    let kept = distinct(discs.iter().map(|((_, now), _, _)| *now).collect())
        .or_else(|| distinct(discs.iter().map(|(_, named, _)| *named).collect()));
    if let Some(numbers) = kept {
        return discs.iter().zip(numbers).map(|((disc, _, _), number)| (*disc, number)).collect();
    }
    let mut order: Vec<&(Disc, Option<u32>, String)> = discs.iter().collect();
    // The discs of one record stay together, in the order of its first.
    let first = |record: usize| discs.iter().filter(|((of, _), _, _)| *of == record)
        .map(|(_, named, path)| (named.unwrap_or(u32::MAX), chilpa_collate::natural_key(path))).min();
    order.sort_by_cached_key(|((record, now), named, path)| (first(*record), *record, now.unwrap_or(0), *named, chilpa_collate::natural_key(path)));
    order.into_iter().zip(1..).map(|((disc, _, _), number)| (*disc, number)).collect()
}

impl Draft {
    /// Turns the records it opened with into the discs of one.
    pub(crate) fn join(&mut self, titles: &[&str], artists: &[&str]) {
        let title = fields::album("title").unwrap_or(0);
        let cell = &mut self.album[title];
        // Always written: each record had a title of its own. One that was
        // only "Disc 1 of 2" names nothing.
        let named = titles.iter().map(|title| without_disc(title)).find(|title| !title.is_empty());
        *cell = Cell::worked_out(named.unwrap_or_else(|| cell.now.clone()), cell.overridden);
        // Written even when the records agree: a file may say another artist
        // than its record does, and the discs are matched by what files say.
        self.album[fields::album("album_artist").unwrap_or(0)].unwritten = !artists.is_empty();

        let number = fields::track("disc_number").unwrap_or(0);
        let mut discs: Vec<(Disc, Option<u32>, String)> = Vec::new();
        let said = |row: &Row| row.cells[number].now.trim().parse::<u32>().ok();
        let records: Vec<usize> = self.rows.iter()
            .map(|row| self.members.iter().position(|member| member.tracks.contains(&row.track.id)).unwrap_or(0)).collect();
        // The discs a record's tracks say, in the order of their files.
        let told: Vec<Vec<_>> = (0..self.members.len()).map(|record| {
            let mut told: Vec<_> = self.rows.iter().zip(&records).filter(|(_, of)| **of == record)
                .filter_map(|(row, _)| Some((chilpa_collate::natural_key(&row.track.external_id), said(row)?))).collect();
            told.sort();
            told
        }).collect();
        let beside = |row: &Row, record: usize| {
            let own = chilpa_collate::natural_key(&row.track.external_id);
            let told = &told[record];
            told.iter().rev().find(|(key, _)| *key <= own).or(told.first()).map(|(_, disc)| *disc)
        };
        let mut of_row: Vec<Disc> = Vec::with_capacity(self.rows.len());
        for (row, record) in self.rows.iter().zip(records) {
            // A track that says no disc is on the one its folder names, or
            // on the one of the file before it.
            let disc = (record, said(row).or_else(|| disc_number(&row.track.external_id).map(u32::from)).or_else(|| beside(row, record)));
            if !discs.iter().any(|(known, _, _)| *known == disc) {
                let named = disc_number(&row.track.external_id).or_else(|| titles.get(record).and_then(|title| title_disc(title)));
                discs.push((disc, named.map(u32::from), row.track.external_id.clone()));
            }
            of_row.push(disc);
        }
        let numbers = numbered(&discs);
        let total = numbers.iter().map(|(_, number)| *number).max().unwrap_or(0);
        for (row, disc) in self.rows.iter_mut().zip(of_row) {
            let Some((_, given)) = numbers.iter().find(|(known, _)| *known == disc) else { continue };
            let cell = &mut row.cells[number];
            if cell.now.trim().parse() != Ok(*given) {
                *cell = Cell::worked_out(given.to_string(), cell.overridden);
            }
            row.disc_total = total;
        }
        self.disc_total = Some(total);
        self.touched = true;
    }

    /// How many discs a save says the set has: the highest number the form
    /// holds, so a disc renumbered by hand counts.
    pub fn set_total(&self) -> Option<u32> {
        let least = self.disc_total?;
        let number = fields::track("disc_number")?;
        let highest = self.rows.iter().filter_map(|row| row.cells[number].now.trim().parse::<u32>().ok()).max();
        Some(highest.unwrap_or(least))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draft::{testing, HomeState, Read};
    use chilpa_library::sidecar::Home;
    use chilpa_library::StoredAlbum;

    fn image(id: i64, name: &str, place: u16) -> EditTrack {
        EditTrack { external_id: format!("sacd:/m/Rheingold/{name}.iso#{place}"), container: Some(format!("/m/Rheingold/{name}.iso")), ..testing::track(id, place) }
    }

    fn album(id: i64, title: &str, artist: &str) -> StoredAlbum {
        StoredAlbum { id, title: title.into(), album_artist: artist.into(), ..testing::album() }
    }

    /// Records of one image each, with the disc number each says.
    fn joined(discs: &[(&str, &str, &str, Option<u32>)]) -> Draft {
        let (mut albums, mut tracks, mut reads, mut homes) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (at, (name, title, artist, number)) in discs.iter().enumerate() {
            albums.push((album(at as i64 + 1, title, artist), 2));
            for place in 1..=2 {
                let track = image(at as i64 * 10 + i64::from(place), name, place);
                let mut read: Read = testing::read(u32::from(place));
                read.said.disc_number = *number;
                read.said.disc_total = Some(1);
                homes.push(HomeState { home: track.home(), of: track.external_id.clone(), sidecar: None, unreadable: String::new(), xml: None, shared: false });
                tracks.push(track);
                reads.push(read);
            }
        }
        homes.dedup_by(|a, b| a.home == b.home);
        Draft::open_set(&albums, tracks, reads, homes)
    }

    fn discs(draft: &Draft) -> Vec<&str> {
        let at = fields::track("disc_number").unwrap();
        draft.rows.iter().map(|row| row.cells[at].now.as_str()).collect()
    }

    #[test]
    fn two_images_that_both_say_disc_one_are_counted_in_their_order() {
        let draft = joined(&[("b", "Das Rheingold: Disc 2 of 2", "Wagner", Some(1)), ("a", "Das Rheingold: Disc 1 of 2", "Wagner", Some(1))]);
        assert_eq!(draft.album_cell("title").now, "Das Rheingold");
        assert_eq!(discs(&draft), ["2", "2", "1", "1"], "by their files, not by how they were picked");
        assert_eq!((draft.disc_total, draft.set_total()), (Some(2), Some(2)));
        assert!(draft.joins() && draft.touched && draft.album_cell("title").dirty());
        assert_eq!(draft.members.iter().map(|m| (m.album, m.tracks.clone())).collect::<Vec<_>>(), [(1, vec![1, 2]), (2, vec![11, 12])]);
    }

    #[test]
    fn the_disc_a_title_says_comes_before_the_order_of_the_files() {
        let draft = joined(&[("a", "Box: Disc 2 of 2", "W", Some(1)), ("b", "Box: Disc 1 of 2", "W", Some(1))]);
        assert_eq!(discs(&draft), ["2", "2", "1", "1"]);
    }

    #[test]
    fn a_track_without_a_number_is_on_the_disc_of_its_record() {
        let one = |id, number| { let mut read = testing::read(1); read.said.disc_number = number; (image(id, if id < 10 { "a" } else { "b" }, 1), read) };
        let given = [one(1, Some(1)), one(2, None), one(11, None), one(12, None)];
        let (tracks, reads): (Vec<_>, Vec<_>) = given.into_iter().unzip();
        let home = |track: &EditTrack| HomeState { home: track.home(), of: track.external_id.clone(), sidecar: None, unreadable: String::new(), xml: None, shared: false };
        let homes = vec![home(&tracks[0]), home(&tracks[2])];
        let draft = Draft::open_set(&[(album(1, "Box", "W"), 2), (album(2, "Box", "W"), 2)], tracks, reads, homes);
        assert_eq!(discs(&draft), ["1", "1", "2", "2"]);
    }

    #[test]
    fn a_track_without_a_number_in_a_record_of_two_discs_is_on_the_one_before_it() {
        let one = |id, folder: &str, name: &str, number| {
            let mut read = testing::read(1);
            read.said.disc_number = number;
            (EditTrack { external_id: format!("/m/{folder}/{name}.flac"), ..testing::track(id, 1) }, read)
        };
        let given = [one(1, "a", "1", Some(1)), one(2, "a", "2", None), one(3, "a", "9", Some(2)), one(4, "a", "10", None), one(11, "b", "1", Some(1))];
        let (tracks, reads): (Vec<_>, Vec<_>) = given.into_iter().unzip();
        let home = |track: &EditTrack| HomeState { home: track.home(), of: track.external_id.clone(), sidecar: None, unreadable: String::new(), xml: None, shared: false };
        let homes = vec![home(&tracks[0]), home(&tracks[4])];
        let draft = Draft::open_set(&[(album(1, "Box", "W"), 4), (album(2, "Box", "W"), 1)], tracks, reads, homes);
        assert_eq!(discs(&draft), ["1", "1", "2", "2", "3"]);
    }

    #[test]
    fn the_artist_is_written_even_when_the_records_agree() {
        assert!(joined(&[("a", "Box: Disc 1", "W", None), ("b", "Box: Disc 2", "W", None)]).album_cell("album_artist").dirty());
    }

    #[test]
    fn a_title_that_is_only_a_disc_leaves_the_name_to_the_others() {
        assert_eq!(joined(&[("a", "Disc 1 of 2", "W", None), ("b", "Box: Disc 2 of 2", "W", None)]).album_cell("title").now, "Box");
        assert_eq!(joined(&[("a", "Disc 1 of 2", "W", None), ("b", "Disc 2 of 2", "W", None)]).album_cell("title").now, "Disc 1 of 2");
    }

    #[test]
    fn ten_images_count_as_a_person_does() {
        let draft = joined(&[("Part 10", "Box", "W", None), ("Part 9", "Box", "W", None), ("Part 2", "Box", "W", None)]);
        assert_eq!(discs(&draft), ["3", "3", "2", "2", "1", "1"]);
    }

    #[test]
    fn numbers_that_tell_the_discs_apart_are_kept() {
        let mut draft = joined(&[("b", "Box", "W", Some(3)), ("a", "Box", "W", Some(1))]);
        assert_eq!(discs(&draft), ["3", "3", "1", "1"]);
        assert_eq!(draft.disc_total, Some(3), "a disc of the set may be missing");
        let at = fields::track("disc_number").unwrap();
        assert!(draft.rows.iter().all(|row| !row.cells[at].dirty()));
        draft.set_track(1, "disc_number", "4");
        assert_eq!(draft.set_total(), Some(4));
    }

    #[test]
    fn putting_everything_back_leaves_the_join() {
        let mut draft = joined(&[("a", "Box: Disc 1", "W", Some(1)), ("b", "Box: Disc 2", "V", Some(1))]);
        assert_eq!(draft.album_cell("album_artist").now, "W");
        assert!(draft.album_cell("album_artist").dirty(), "one of the two has to change");
        draft.set_album("title", "Another");
        draft.set_track(11, "disc_number", "7");
        draft.revert();
        assert_eq!((draft.album_cell("title").now.as_str(), discs(&draft)), ("Box", vec!["1", "1", "2", "2"]));
        assert!(draft.touched && draft.album_cell("title").dirty());
    }

    #[test]
    fn only_several_of_the_library_s_records_have_a_key() {
        assert_eq!(join_key(&[7, 9]), "[7,9]");
        assert_eq!((join_key(&[7]), join_key(&[]), join_key(&[7, -9])), Default::default());
        assert_eq!(join_key(&(1..=101).collect::<Vec<_>>()), "", "a whole library is not one set");
    }

    #[test]
    fn one_record_alone_is_not_a_join() {
        let draft = testing::plain();
        assert!(!draft.joins() && !draft.touched);
        assert_eq!((draft.disc_total, draft.set_total()), (None, None));
        assert_eq!(draft.members.len(), 1);
    }

    #[test]
    fn records_on_a_server_or_in_unrelated_folders_stay_apart() {
        let here = [image(1, "a", 1), image(2, "b", 1)];
        assert_eq!(joinable(&here), Ok(()));
        let mut away = here.clone();
        away[1].external_id = "sacd:/m/Elsewhere/b.iso#1".into();
        assert_eq!(joinable(&away), Err(Apart::Folders));
        let home = Home::of(&here[0].external_id, here[0].container.as_deref());
        assert!(!home.is_hosted());
    }
}
