//! The discs of a record: what each is called and which cover is its own.
//!
//! A box set is one record, so its discs share its title and its cover,
//! and the only thing that told disc 1 from disc 2 was the number. A box
//! that names its discs and gives each a cover says so in its folders and
//! its files; this is where that is read, for a record's page and for
//! media opened without being added.

use crate::browse::GroupHeader;
use crate::{TrackEntry, TrackRow};
use chilpa_library::album_folder::{album_folder, disc_title, without_disc};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The file a track is in: itself, or the disc image or CUE sheet it is a
/// track of.
fn file_of(path: &str) -> &Path {
    Path::new(chilpa_models::inside::container_of(path).unwrap_or(path))
}

/// The folder a track's file sits in.
fn folder_of(path: &str) -> PathBuf {
    file_of(path).parent().unwrap_or(Path::new("")).to_owned()
}

/// The folder of the record a track belongs to: its own, or the one above
/// when its own is one disc of a set.
pub(crate) fn record_folder(path: &str) -> String {
    album_folder(file_of(path))
}

/// What a disc is called besides its number: its own subtitle, its folder's
/// titled tail, or its album tag when that differs from the record title.
pub(crate) fn named(path: &str, subtitle: &str, tagged: &str, record: &str) -> String {
    if !subtitle.trim().is_empty() { return subtitle.trim().to_string(); }
    if let Some(title) = disc_title(&folder_of(path)) {
        return title;
    }
    let (tag, record) = (without_disc(tagged), without_disc(record));
    if tag.is_empty() || tag.to_lowercase() == record.to_lowercase() { String::new() } else { tag }
}

/// One disc of a record, as its header shows it.
pub(crate) struct Disc {
    pub number: u16,
    pub title: String,
    pub art: String,
}

/// Covers are shown only when every disc has one and no two are the same:
/// a box with one cover for all says nothing by repeating it.
pub(crate) fn only_distinct_art(discs: &mut [Disc]) {
    let mut seen = BTreeSet::new();
    if !discs.iter().all(|disc| !disc.art.is_empty() && seen.insert(disc.art.as_str())) {
        discs.iter_mut().for_each(|disc| disc.art.clear());
    }
}

/// Whether those tracks, in disc order, span more than one disc.
pub(crate) fn several(rows: &[TrackRow]) -> bool {
    rows.iter().any(|track| track.disc.max(1) != rows[0].disc.max(1))
}

/// "Disc 2", or "Disc 2 — Das Rheingold" when the disc has a name.
fn label(number: u16, title: &str) -> String {
    let disc = chilpa_i18n::t_args("Disc {}", &[&number.to_string()]);
    if title.is_empty() { disc } else { format!("{disc} \u{2014} {title}") }
}

fn same_root_work(a: &TrackRow, b: &TrackRow) -> bool {
    if a.disc.max(1) != b.disc.max(1) { return false; }
    if a.root_work_id > 0 && b.root_work_id > 0 { return a.root_work_id == b.root_work_id; }
    let (first_work, second_work) = (a.work.trim(), b.work.trim());
    !first_work.is_empty() && first_work == second_work
}

/// The composers a credit names: the whole credit when the composer table
/// knows it ("Bach, Johann Sebastian"), else each name between commas.
pub(crate) fn composer_names(composer: &str) -> Vec<&str> {
    let whole = composer.trim();
    if whole.is_empty() { return Vec::new(); }
    if chilpa_library::classical::composer(whole).is_some() { return vec![whole]; }
    whole.split(',').map(str::trim).filter(|name| !name.is_empty()).collect()
}

fn composer_keys(composer: &str) -> BTreeSet<String> {
    composer_names(composer).into_iter()
        .map(chilpa_library::classical::canonical_composer_key)
        .filter(|key| !key.is_empty())
        .collect()
}

/// Whether the tracks of a work that credit composers all credit the same
/// ones, in any order: one, or several who wrote it together.
fn composers_agree(group: &[TrackRow]) -> bool {
    let mut credited = group.iter().map(|track| composer_keys(&track.composer)).filter(|keys| !keys.is_empty());
    let Some(first) = credited.next() else { return true };
    credited.all(|keys| keys == first)
}

/// How long those tracks last together; empty when none says.
fn length_of(tracks: &[TrackRow]) -> String {
    let ms: u64 = tracks.iter().map(|track| track.duration_ms).sum();
    if ms > 0 { crate::format::clock(ms) } else { String::new() }
}

/// The line that says the work above is over, once.
fn close_work(entries: &mut Vec<TrackEntry>, under_work: &mut bool) {
    if std::mem::take(under_work) { entries.push(TrackEntry::Header(GroupHeader { rule: true, ..GroupHeader::default() })); }
}

/// Those tracks, in disc order, with a header before each disc: its
/// number, its name and its cover when it has them, and how many of its
/// songs follow.
pub(crate) fn with_headers(rows: Vec<TrackRow>, discs: &[Disc], show_discs: bool) -> Vec<TrackEntry> {
    let mut entries = Vec::with_capacity(rows.len() + discs.len());
    let mut current = None;
    let mut index = 0;
    let mut under_work = false;
    while index < rows.len() {
        let track = &rows[index];
        let number = track.disc.max(1);
        if show_discs && current != Some(number) {
            current = Some(number);
            under_work = false;
            let songs = rows[index..].iter().take_while(|row| row.disc.max(1) == number).count();
            let disc = discs.iter().find(|disc| disc.number == number);
            entries.push(TrackEntry::Header(GroupHeader {
                label: label(number, disc.map_or("", |disc| &disc.title)),
                meta: chilpa_i18n::tf("{} song", "{} songs", songs as i64, &[&songs.to_string()]),
                art: disc.map(|disc| disc.art.clone()).unwrap_or_default(),
                ..GroupHeader::default()
            }));
        }
        let work = track.work.trim();
        if work.is_empty() {
            close_work(&mut entries, &mut under_work);
            entries.push(TrackEntry::Track(track.clone()));
            index += 1;
            continue;
        }
        let mut end = index + 1;
        while end < rows.len() && same_root_work(track, &rows[end]) {
            end += 1;
        }
        let group = &rows[index..end];
        let same_title = work.eq_ignore_ascii_case(track.title.trim());
        let shared = group.len() > 1;
        let agree = composers_agree(group);
        if (!same_title || shared) && (agree || !shared) {
            let credited = group.iter().find(|row| !row.composer.trim().is_empty()).unwrap_or(track);
            under_work = true;
            entries.push(TrackEntry::Header(GroupHeader {
                label: work.to_string(),
                meta: length_of(group),
                work: true,
                depth: 0,
                composer: composer_names(&credited.composer).join(", "),
                composer_target: credited.composer_target.clone(),
                ..GroupHeader::default()
            }));
            let mut pos = 0;
            let mut previous_section: Option<&str> = None;
            while pos < group.len() {
                let row = &group[pos];
                let section = row.section.trim();
                if agree && !section.is_empty() && previous_section != Some(section) {
                    let last = group[pos..].iter().take_while(|next| next.section.trim() == section).count();
                    entries.push(TrackEntry::Header(GroupHeader {
                        label: section.to_string(),
                        meta: length_of(&group[pos..pos + last]),
                        work: true,
                        depth: 1,
                        ..GroupHeader::default()
                    }));
                    previous_section = Some(section);
                } else if section.is_empty() {
                    previous_section = None;
                }
                entries.push(TrackEntry::Track(row.clone()));
                pos += 1;
            }
        } else {
            close_work(&mut entries, &mut under_work);
            for row in group {
                entries.push(TrackEntry::Track(row.clone()));
            }
        }
        index = end;
    }
    entries
}

/// What a file says besides what its row shows, read when media is opened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    pub album_artist: String,
    pub year: Option<u32>,
    /// The cover in the file's own folder; empty when there is none.
    pub own_cover: String,
}

/// What tells one block of opened media from the next: the record's
/// folder, its title without the disc, and the disc.
pub(crate) fn block_of(row: &TrackRow) -> (String, String, u16) {
    (record_folder(&row.path), without_disc(&row.album).to_lowercase(), row.disc.max(1))
}

/// The header of a block of opened media: a record, or one disc of it,
/// with its own title, artist and cover.
///
/// `shown` is how many of its tracks the list shows; `disc_said` is whether
/// the media holds more than one disc number, because on an ordinary
/// record "Disc 1" tells nothing apart.
pub(crate) fn block_header(first: &TrackRow, about: Option<&About>, shown: usize, disc_said: bool) -> GroupHeader {
    let record = match without_disc(&first.album) {
        title if title.is_empty() => Path::new(&record_folder(&first.path)).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        title => title,
    };
    let disc = named(&first.path, &first.disc_subtitle, &first.album, &record);
    let tracks = chilpa_i18n::tf("{} track", "{} tracks", shown as i64, &[&shown.to_string()]);
    let mut meta: Vec<String> = about.and_then(|a| a.year).filter(|year| *year > 0).map(|year| year.to_string()).into_iter().collect();
    if disc_said {
        meta.push(chilpa_i18n::t_args("Disc {}", &[&first.disc.max(1).to_string()]));
    }
    meta.push(tracks);
    GroupHeader {
        label: if disc.is_empty() { record } else { format!("{record} \u{2014} {disc}") },
        artist: about.map(|a| a.album_artist.clone()).filter(|artist| !artist.is_empty()).unwrap_or_else(|| first.artist.clone()),
        meta: meta.join(" \u{00b7} "),
        // The disc's own cover first: a track's is its record's when the
        // disc has none of its own.
        art: about.map(|a| a.own_cover.clone()).filter(|cover| !cover.is_empty()).unwrap_or_else(|| first.artwork_path.clone()),
        record: true,
        ..GroupHeader::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quality::Quality;

    fn row(disc: u16, work: &str, composer: &str) -> TrackRow {
        TrackRow {
            id: i64::from(disc), path: String::new(), title: String::new(), artist: String::new(),
            album: String::new(), album_id: 1, disc, number: 1, position: String::new(), duration_ms: 0, plays: 0,
            bit_depth: None, quality: Quality::default(), artwork_path: String::new(), available: true,
            composer: composer.to_string(), disc_subtitle: String::new(), work: work.to_string(),
            section: String::new(), root_work_id: 0,
            composer_target: String::new(),
            groups: None, ai_generated: None, explicit: None, credits: None,
        }
    }

    #[test]
    fn three_level_works_emit_section_headers_only_when_their_composers_agree() {
        let mut a1 = row(1, "The Marriage of Figaro", "Wolfgang Amadeus Mozart");
        a1.root_work_id = 42; a1.section = "Act I".into(); a1.title = "No. 1 Duettino".into(); a1.duration_ms = 180_000;
        let mut a2 = a1.clone();
        a2.title = "No. 2 Duettino".into(); a2.duration_ms = 120_000;
        let mut b1 = a1.clone();
        b1.section = "Act II".into(); b1.title = "Porgi, amor".into(); b1.duration_ms = 240_000;

        let entries = with_headers(vec![a1, a2, b1], &[], false);
        let headers: Vec<_> = entries.iter().filter_map(|e| match e {
            TrackEntry::Header(h) => Some((h.label.as_str(), h.work, h.depth, h.meta.as_str())),
            _ => None,
        }).collect();
        assert_eq!(headers, [
            ("The Marriage of Figaro", true, 0, "9:00"),
            ("Act I", true, 1, "5:00"),
            ("Act II", true, 1, "4:00"),
        ]);

        let mut mixed1 = row(1, "Anthology", "Composer A");
        mixed1.root_work_id = 99; mixed1.section = "Part I".into();
        let mut mixed2 = row(1, "Anthology", "Composer B");
        mixed2.root_work_id = 99; mixed2.section = "Part II".into();
        let mixed = with_headers(vec![mixed1, mixed2], &[], false);
        assert!(mixed.iter().all(|e| !matches!(e, TrackEntry::Header(h) if h.work)), "tracks crediting different composers emit no shared work or section headers");
    }

    #[test]
    fn a_work_whose_tracks_all_credit_the_same_composers_keeps_its_header_and_names_them_all() {
        let mut opening = row(1, "Requiem in D minor, K. 626", "Wolfgang Amadeus Mozart, Franz Xaver Süssmayr");
        opening.root_work_id = 7; opening.section = "Sequentia".into(); opening.title = "Dies irae".into(); opening.duration_ms = 60_000;
        let mut tuba = opening.clone();
        tuba.title = "Tuba mirum".into(); tuba.composer = "Franz Xaver Süssmayr,Wolfgang Amadeus Mozart".into();
        let mut silent = opening.clone();
        silent.title = "Rex tremendae".into(); silent.composer = String::new();
        let entries = with_headers(vec![opening, tuba, silent], &[], false);
        let headers: Vec<_> = entries.iter().filter_map(|e| match e {
            TrackEntry::Header(h) => Some((h.label.as_str(), h.depth, h.composer.as_str())),
            _ => None,
        }).collect();
        assert_eq!(headers, [
            ("Requiem in D minor, K. 626", 0, "Wolfgang Amadeus Mozart, Franz Xaver Süssmayr"),
            ("Sequentia", 1, ""),
        ], "the same composers in any order, and a track naming none, still agree");

        let transcription = |title: &str| { let mut r = row(1, "Chaconne", "Bach, Busoni"); r.title = title.into(); r };
        let entries = with_headers(vec![transcription("Part 1"), transcription("Part 2")], &[], false);
        assert!(matches!(&entries[0], TrackEntry::Header(h) if h.work && h.label == "Chaconne" && h.composer == "Bach, Busoni"));
        assert_eq!(entries.len(), 3);

        let mut other = transcription("Part 2");
        other.composer = "Bach".into();
        let entries = with_headers(vec![transcription("Part 1"), other], &[], false);
        assert!(entries.iter().all(|e| !matches!(e, TrackEntry::Header(h) if h.work)), "one track crediting fewer composers is a different set");
    }

    #[test]
    fn song_work_tags_do_not_repeat_each_title_and_disc_boundaries_restart_groups() {
        let mut song = row(1, "Wildest Dreams", "Iron Maiden");
        song.title = "Wildest Dreams".into();
        assert_eq!(with_headers(vec![song.clone()], &[], false).len(), 1);
        let mut movement = song.clone();
        movement.title = "Second movement".into();
        let grouped = with_headers(vec![song, movement], &[], false);
        assert!(matches!(&grouped[0], TrackEntry::Header(head) if head.work && head.label == "Wildest Dreams"));
        assert_eq!(grouped.len(), 3);
        let entries = with_headers(vec![row(1, "Suite", "Writer"), row(2, "Suite", "Writer")], &[], true);
        assert_eq!(entries.iter().filter(|entry| matches!(entry, TrackEntry::Header(head) if head.work)).count(), 2);
    }

    #[test]
    fn works_have_headers_even_on_one_disc_and_only_at_boundaries() {
        let entries = with_headers(vec![row(1, "Das Rheingold", "Richard Wagner"), row(1, "Das Rheingold", "Richard Wagner"), row(1, "Scene 1", "Richard Wagner")], &[], false);
        let headers: Vec<_> = entries.iter().filter_map(|entry| match entry { TrackEntry::Header(head) => Some(head), _ => None }).collect();
        assert_eq!(headers.iter().map(|head| head.label.as_str()).collect::<Vec<_>>(), ["Das Rheingold", "Scene 1"]);
        assert!(headers.iter().all(|head| head.work && head.composer == "Richard Wagner"));
    }

    #[test]
    fn a_line_closes_a_work_only_before_a_track_that_is_not_of_one() {
        let suite = row(1, "Suite", "Writer");
        let song = |disc| { let mut song = row(disc, "", "Writer"); song.title = "Song".into(); song };
        let shape = |rows: Vec<TrackRow>, discs: bool| with_headers(rows, &[], discs).iter().map(|entry| match entry {
            TrackEntry::Header(head) if head.rule => '-', TrackEntry::Header(head) if head.work => 'W', TrackEntry::Header(_) => 'D', TrackEntry::Track(_) => 't',
        }).collect::<String>();
        assert_eq!(shape(vec![song(1), suite.clone(), suite.clone(), song(1), song(1)], false), "tWtt-tt");
        assert_eq!(shape(vec![suite.clone(), row(1, "Mass", "Writer")], false), "WtWt", "a work's own header parts it from the one before");
        assert_eq!(shape(vec![suite.clone(), song(2)], true), "DWtDt", "a disc's too");
        let mut named = row(1, "Song", "Writer"); named.title = "Song".into();
        assert_eq!(shape(vec![suite.clone(), suite, named], false), "Wtt-t", "a song that is its own work stands under none");
    }

    #[test]
    fn disc_header_precedes_the_work_header() {
        let discs = [Disc { number: 1, title: "Prelude".into(), art: String::new() }, Disc { number: 2, title: "Finale".into(), art: String::new() }];
        let entries = with_headers(vec![row(1, "Prelude", "A"), row(2, "Finale", "B")], &discs, true);
        let labels: Vec<_> = entries.iter().filter_map(|entry| match entry { TrackEntry::Header(head) => Some(head.label.as_str()), _ => None }).collect();
        assert_eq!(labels, ["Disc 1 — Prelude", "Prelude", "Disc 2 — Finale", "Finale"]);
    }

    #[test]
    fn a_disc_subtitle_precedes_its_folder_and_album_tag() {
        assert_eq!(named("/music/Box/Disc 2 - Live/01.flac", "Scene Two", "Something Else", "Box"), "Scene Two");
        assert_eq!(named("/music/Box/Disc 2 - Live/01.flac", "", "Something Else", "Box"), "Live");
        assert_eq!(named("sacd:/music/Box/CD3: Encores/image.iso#4", "", "Box", "Box"), "Encores");
    }

    #[test]
    fn a_tag_names_the_disc_only_when_it_says_more_than_the_record() {
        assert_eq!(named("/music/Box/CD2/01.flac", "", "Das Rheingold", "Der Ring"), "Das Rheingold");
        assert_eq!(named("/music/Box/CD2/01.flac", "", "Box (Disc 2)", "Box"), "");
        assert_eq!(named("/music/Box/CD2/01.flac", "", "box", "Box"), "");
        assert_eq!(named("/music/Box/CD2/01.flac", "", "", "Box"), "");
    }

    #[test]
    fn covers_show_only_when_every_disc_has_its_own() {
        let disc = |number, art: &str| Disc { number, title: String::new(), art: art.into() };
        let mut own = [disc(1, "/a.jpg"), disc(2, "/b.jpg")];
        only_distinct_art(&mut own);
        assert_eq!(own.iter().map(|d| d.art.as_str()).collect::<Vec<_>>(), ["/a.jpg", "/b.jpg"]);
        for mut shared in [[disc(1, "/a.jpg"), disc(2, "/a.jpg")], [disc(1, "/a.jpg"), disc(2, "")]] {
            only_distinct_art(&mut shared);
            assert!(shared.iter().all(|d| d.art.is_empty()));
        }
    }
}
