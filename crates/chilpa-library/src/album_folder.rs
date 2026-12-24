//! Which folder a record's files are grouped by when they do not name their
//! album artist.
//!
//! The folder they sit in, unless that folder is one disc of a set -- "CD1",
//! "Disc 2 - Live" -- in which case it is the folder above: the two discs of
//! a compilation are one record. A folder whose name only ends in a disc,
//! like "Now 75 - CD1", is a record of its own and not a disc of one.

use std::path::{Path, PathBuf};

/// A folder name that may identify one disc of a set.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct DiscFolder {
    pub number: u16,
    pub style: &'static str,
    /// A subtitle separated only by whitespace needs another piece of
    /// evidence before the folder may be skipped.
    pub needs_confirmation: bool,
}

/// The album artist of a record whose tracks are by more than one artist and
/// whose files do not say whose it is. The name MusicBrainz gives the same
/// thing.
pub const VARIOUS_ARTISTS: &str = "Various Artists";

/// The folder a file's record is grouped by.
pub fn album_folder(file: &Path) -> String {
    let mut dir = file.parent();
    // Two levels at most: "CD1" inside "Disc 1" is as deep as sets go.
    for _ in 0..2 {
        match dir {
            Some(d) if is_disc_folder(d) => dir = d.parent(),
            _ => break,
        }
    }
    dir.map(|d| d.display().to_string()).unwrap_or_default()
}

/// A folder named for one disc of a set: a disc word, its number, and at
/// most a subtitle after a separator.
pub(crate) fn disc_folder(dir: &Path) -> Option<DiscFolder> {
    let Some(name) = dir.file_name().and_then(|n| n.to_str()) else { return None };
    let lower = name.trim().to_lowercase();
    // Some box sets call their numbered discs "Scene". Only accept that
    // spelling inside a box folder; a scene elsewhere may be a separate record.
    let in_box = dir.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str())
        .is_some_and(|name| name.to_lowercase().contains("box"));
    // Longest first, so "disco" is not read as "disc" and an "o".
    let Some((style, rest)) = ["disco", "disc", "disk", "cd", "scene"]
        .into_iter()
        .filter(|word| *word != "scene" || in_box)
        .find_map(|word| lower.strip_prefix(word).map(|rest| (word, rest)))
    else {
        return None;
    };
    let rest = rest.trim_start_matches([' ', '_', '-', '.']);
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let number = rest[..digits].parse::<u16>().ok().filter(|number| *number > 0)?;
    let raw_tail = &rest[digits..];
    let tail = raw_tail.trim_start();
    if tail.is_empty() {
        return Some(DiscFolder { number, style, needs_confirmation: false });
    }
    if tail.starts_with(['-', '–', ':', '(', '[']) {
        return Some(DiscFolder { number, style, needs_confirmation: false });
    }
    raw_tail.starts_with(char::is_whitespace).then_some(DiscFolder {
        number,
        style,
        needs_confirmation: style != "scene",
    })
}

fn is_disc_folder(dir: &Path) -> bool {
    disc_folder(dir).is_some_and(|disc| !disc.needs_confirmation)
}

/// The name a disc's folder gives the disc: "Disc 2 - Live" names it "Live".
///
/// A box that names its discs usually says so here, and a tag cannot
/// contradict it. The disc has to lead and a separator has to follow it
/// with a space on one side: "Now 75 - CD1" and "CD-Rom Favourites" are
/// titles of records, not discs with a name.
pub fn disc_title(dir: &Path) -> Option<String> {
    let name = dir.file_name()?.to_str()?.trim();
    let (head, tail) = name.char_indices().find_map(|(at, c)| {
        if !matches!(c, '-' | '\u{2013}' | '\u{2014}' | ':') {
            return None;
        }
        let after = at + c.len_utf8();
        let spaced = name[..at].ends_with(char::is_whitespace) || name[after..].starts_with(char::is_whitespace);
        spaced.then(|| (name[..at].trim(), name[after..].trim()))
    })?;
    let disc = disc_folder(Path::new(head))?;
    // The head is the disc and nothing else: its own tail would be a second name.
    let bare = !disc.needs_confirmation && head.chars().last().is_some_and(|c| c.is_ascii_digit());
    (bare && !tail.is_empty()).then(|| tail.to_owned())
}

/// A record's title without the disc it ends in: "Box (Disc 2)", "Box -
/// CD 2" and "Box Disc2" are all "Box". What is left tells a tag that
/// names its disc from one that only numbers it.
pub fn without_disc(title: &str) -> String {
    let trimmed = title.trim();
    if let Some(rest) = without_disc_of(trimmed) {
        return rest;
    }
    for (open, close) in [('(', ')'), ('[', ']')] {
        if let (true, Some(start)) = (trimmed.ends_with(close), trimmed.rfind(open)) {
            if is_disc_designator(trimmed[start + 1..trimmed.len() - 1].trim()) {
                return trimmed[..start].trim().to_owned();
            }
        }
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().filter(|t| !matches!(*t, "-" | "\u{2013}" | "\u{2014}")).collect();
    if let [rest @ .., word, number] = tokens.as_slice() {
        let marker = matches!(word.to_lowercase().as_str(), "disc" | "disk" | "cd");
        // "Disc 2" alone is left with nothing: it never was a title.
        if marker && number.chars().all(|c| c.is_ascii_digit()) {
            return rest.join(" ").trim_end_matches([':', ',']).trim_end().to_owned();
        }
    }
    if let [rest @ .., last] = tokens.as_slice() {
        if !rest.is_empty() && is_disc_designator(last) {
            return rest.join(" ").trim_end_matches([':', ',']).trim_end().to_owned();
        }
    }
    trimmed.to_owned()
}

/// "Box: Disc 1 of 2", "Box (CD 1/2)" and "Box - Disc 2 de 3" are "Box".
/// `None` when the title does not end in a disc and how many there are.
fn without_disc_of(title: &str) -> Option<String> {
    let (body, open) = match title.chars().last()? {
        ')' => (&title[..title.len() - 1], Some('(')),
        ']' => (&title[..title.len() - 1], Some('[')),
        _ => (title, None),
    };
    let ends = |text: &str| {
        let head = text.trim_end_matches(|c: char| c.is_ascii_digit());
        text[head.len()..].parse::<u16>().ok().map(|number| (head.len(), number))
    };
    let (at, total) = ends(body)?;
    let head = body[..at].trim_end();
    let before = head.strip_suffix('/').or_else(|| {
        let word = head.rsplit(char::is_whitespace).next()?;
        // The number stands apart from the word: "Disc 1 of 2".
        (matches!(word.to_lowercase().as_str(), "of" | "de") && at > head.len()).then(|| &head[..head.len() - word.len()])
    })?;
    let (at, number) = ends(before.trim_end())?;
    if number == 0 || number > total {
        return None;
    }
    let head = before[..at].trim_end();
    let word = head.rsplit(|c: char| !c.is_alphabetic()).next()?;
    if !matches!(word.to_lowercase().as_str(), "disc" | "disk" | "cd") {
        return None;
    }
    let mut rest = head[..head.len() - word.len()].trim_end();
    if let Some(open) = open {
        rest = rest.strip_suffix(open)?.trim_end();
    }
    Some(rest.trim_end_matches([':', '-', ',', '\u{2013}', '\u{2014}']).trim_end().to_owned())
}

/// The folder a track's set of discs is read from: above its disc folder
/// when it is in one. Two records can be the discs of one only when theirs
/// is the same, which is the question the assembler asks.
pub fn set_folder(external_id: &str) -> PathBuf {
    let inside = chilpa_models::inside::container_of(external_id);
    let folder = Path::new(inside.unwrap_or(external_id)).parent().unwrap_or(Path::new("")).to_path_buf();
    if disc_folder(&folder).is_none() && inside.is_some() {
        return folder;
    }
    let mut set = folder.parent().unwrap_or(Path::new("")).to_path_buf();
    while disc_folder(&set).is_some_and(|disc| !disc.needs_confirmation) {
        let Some(above) = set.parent() else { break };
        set = above.to_path_buf();
    }
    set
}

/// The disc a track's folder names, or the image or file itself does:
/// "Box/CD 2/01.flac" and "Box/Disc 2.iso" are both the second.
pub fn disc_number(external_id: &str) -> Option<u16> {
    let inside = chilpa_models::inside::container_of(external_id);
    let file = Path::new(inside.unwrap_or(external_id));
    let named = |path: &Path| disc_folder(path).map(|disc| disc.number);
    file.parent().and_then(named).or_else(|| inside.and_then(|_| named(&file.with_extension(""))))
}

/// The disc a record's title ends in: two for "Box (Disc 2)" and for "Box:
/// Disc 2 of 3".
pub fn title_disc(title: &str) -> Option<u16> {
    let title = title.trim();
    if without_disc(title) == title {
        return None;
    }
    let mut numbers = title.rsplit(|c: char| !c.is_ascii_digit()).filter(|run| !run.is_empty());
    if without_disc_of(title).is_some() {
        numbers.next();
    }
    numbers.next()?.parse().ok().filter(|number| *number > 0)
}

/// "Disc 2", "disc02", "CD-3": a disc word and its number, nothing else.
fn is_disc_designator(value: &str) -> bool {
    let cleaned: String = value.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
    ["disc", "disk", "cd"].into_iter().any(|word| {
        cleaned.strip_prefix(word).is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(path: &str) -> String {
        album_folder(Path::new(path))
    }

    #[test]
    fn a_file_belongs_to_the_folder_it_sits_in() {
        assert_eq!(folder("/music/OST/01.flac"), "/music/OST");
    }

    #[test]
    fn the_discs_of_a_set_are_one_record() {
        for disc in ["CD1", "CD 2", "cd01", "Disc 1", "DISC2", "Disk 3", "Disco 1", "Disc 2 - Live", "CD1 (Bonus)"] {
            assert_eq!(folder(&format!("/music/Box/{disc}/01.flac")), "/music/Box", "{disc}");
        }
    }

    #[test]
    fn a_name_that_only_ends_in_a_disc_is_a_record_of_its_own() {
        for name in ["Now 75 - CD1", "Discovery", "CDs", "Disco Inferno", "Relaxation Disc1"] {
            let path = format!("/music/{name}/01.flac");
            assert_eq!(folder(&path), format!("/music/{name}"), "{name}");
        }
    }

    #[test]
    fn a_disc_folder_can_name_its_disc() {
        for (name, title) in [
            ("Disc 01 - TV Series Soundtrack #01", "TV Series Soundtrack #01"),
            ("CD1 - Bonus Material", "Bonus Material"),
            ("Disc 2 \u{2013} Live", "Live"),
            ("Disc 3: The Remixes", "The Remixes"),
            ("cd 04 - instrumentals", "instrumentals"),
        ] {
            assert_eq!(disc_title(Path::new(&format!("/music/Box/{name}"))).as_deref(), Some(title), "{name}");
        }
    }

    #[test]
    fn a_folder_that_only_numbers_its_disc_names_nothing() {
        for name in ["Disc 1", "CD2", "Disc 1 -", "Now 75 - CD1", "CD-Rom Favourites", "Disc Jockey Anthems",
            "Greatest Hits - Disc 1 of 2 Collection", "Match of the Day - The Album CD1", "Abbey Road", "CD 1 Mono - Live"] {
            assert_eq!(disc_title(Path::new(&format!("/music/{name}"))), None, "{name}");
        }
    }

    #[test]
    fn a_title_loses_the_disc_it_ends_in() {
        for title in ["Box (Disc 2)", "Box [CD2]", "Box - Disc 2", "Box \u{2013} CD 2", "Box Disc2", "Box disk 03", "Box: Disc 2", "Box, CD2", " Box (disc 1) "] {
            assert_eq!(without_disc(title), "Box", "{title}");
        }
        for title in ["Box: Disc 1 of 2", "Box (Disc 1 of 2)", "Box [CD 2/2]", "Box Disc 1/2", "Box - disk 2 de 3", "Box, CD1/2"] {
            assert_eq!(without_disc(title), "Box", "{title}");
        }
        assert_eq!(without_disc("J.S.Bach: The Four Orchestral Suites: Disc 1 of 2"), "J.S.Bach: The Four Orchestral Suites");
        for title in ["Disc 3 of 2 Box", "Box 1 of 2", "Best of 2", "Disc World 1/2", "Box Disc 3 of 2", "1/2", "(1 of 2)"] {
            assert_eq!(without_disc(title), title, "{title}");
        }
    }

    #[test]
    fn a_set_is_read_from_the_folder_its_discs_share() {
        let of = |path: &str| set_folder(path).display().to_string();
        assert_eq!(of("sacd:/m/Box/Disc 1/a.iso#1"), of("sacd:/m/Box/Disc 2/b.iso#1"));
        assert_eq!(of("sacd:/m/Box/a.iso#1"), of("sacd:/m/Box/b.iso#1"));
        assert_ne!(of("sacd:/m/One/a.iso#1"), of("sacd:/m/Two/b.iso#1"), "images in unrelated folders");
        assert_eq!(of("/m/Box/CD1/01.flac"), of("/m/Box/CD 2/01.flac"));
        assert_ne!(of("/m/Box/CD1/01.flac"), of("/m/Other/CD2/01.flac"));
    }

    #[test]
    fn a_disc_is_numbered_by_its_folder_its_image_or_its_title() {
        for (path, number) in [("/m/Box/CD 2/01.flac", Some(2)), ("sacd:/m/Box/Disc 3/a.iso#1", Some(3)), ("sacd:/m/Box/Disc 2.iso#1", Some(2)),
            ("sacd:/m/Box/a.iso#1", None), ("/m/Box/01.flac", None), ("/m/Box/CD 01.flac", None)] {
            assert_eq!(disc_number(path), number, "{path}");
        }
        for (title, number) in [("Box: Disc 2 of 3", Some(2)), ("Box (CD 1/2)", Some(1)), ("Box 7 (Disc 2)", Some(2)), ("Box Disc03", Some(3)),
            ("Box 2", None), ("Box", None), ("", None)] {
            assert_eq!(title_disc(title), number, "{title}");
        }
    }

    #[test]
    fn a_title_that_is_not_numbering_a_disc_stays_whole() {
        for title in ["Box", "CD1", "Discovery", "Box (Live)", "Greatest Hits 2", "Box (2008)", "Rheingold"] {
            assert_eq!(without_disc(title), title, "{title}");
        }
        assert_eq!(without_disc("Disc 2"), "", "a disc and its number are no title at all");
    }

    #[test]
    fn a_space_only_subtitle_is_a_candidate_that_needs_confirmation() {
        for name in ["CD 1 Mono", "Disc 5  live! 1978-1999"] {
            let disc = disc_folder(Path::new(name)).unwrap();
            assert!(disc.needs_confirmation, "{name}");
        }
        assert!(!disc_folder(Path::new("CD 01")).unwrap().needs_confirmation);
    }

    #[test]
    fn numbered_scenes_inside_a_box_are_disc_folders() {
        let path = "/music/Rurouni Kenshin Complete CD-BOX/Scene 02 Character Image Song I/01.flac";
        assert_eq!(folder(path), "/music/Rurouni Kenshin Complete CD-BOX");
        assert_eq!(disc_folder(Path::new(path).parent().unwrap()).unwrap().number, 2);
        assert!(disc_folder(Path::new("/music/Scene 02 Character Image Song I")).is_none());
    }
}
