//! A random mix of the songs of a mixtape: which of them are the same song,
//! how many can be asked for, and which ones play.

use chilpa_collate::natural_folded;
use chilpa_library::is_various;
use chilpa_models::inside::container_of;
use rand::seq::{IndexedRandom, SliceRandom};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::ops::Range;

/// The sizes offered are this many songs apart.
const STEP: usize = 50;

/// How much of a mix one record may give, in tenths of the songs asked for,
/// and the fewest it may give whatever that comes to.
const SHARE: usize = 3;
const LEAST: usize = 2;

/// A track with what is known of it. What nobody knows is empty, or 0.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Song {
    /// Its queue entry.
    pub path: String,
    pub title: String,
    pub artist: String,
    /// The name of its record, for one that has no `record`.
    pub album: String,
    /// Its record's id for whoever keeps it: the library's are above zero
    /// and those of a source's memory below.
    pub record: i64,
}

/// Each song once: of the tracks that are the same song, any one of them.
/// They keep the order they had.
///
/// They are the same when the artist and the title agree, in any case and
/// with or without accents. Guests do not count, nor that it was remastered.
/// Anything else does: a movement, a live take or a demo is another song.
/// One that nobody named is only itself.
pub fn distinct(songs: Vec<Song>, rng: &mut impl rand::Rng) -> Vec<Song> {
    let names: Vec<_> = songs.iter().map(name_of).collect();
    let compared = |a: usize, b: usize| match (&names[a], &names[b]) {
        (Some((artist, title)), Some((other, another))) => natural_folded(artist, other).then_with(|| natural_folded(title, another)),
        (None, None) => songs[a].path.cmp(&songs[b].path),
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
    };
    let mut order: Vec<usize> = (0..songs.len()).collect();
    order.sort_by(|a, b| compared(*a, *b));
    let mut stays = vec![false; songs.len()];
    for same in order.chunk_by(|a, b| compared(*a, *b).is_eq()) {
        if let Some(one) = same.choose(rng) { stays[*one] = true; }
    }
    songs.into_iter().zip(stays).filter(|(_, stays)| *stays).map(|(song, _)| song).collect()
}

/// How many songs can be asked for, of so many: every fifty of them, and all.
pub fn sizes(distinct: usize) -> Vec<usize> {
    (1..=distinct / STEP).map(|times| times * STEP).chain((distinct % STEP > 0).then_some(distinct)).collect()
}

/// So many of these songs in any order, or all of them.
///
/// No record gives more than its share of what is asked for, and they take
/// turns, so a long one does not fill the mix. Where few records are left
/// with songs to give, that makes fewer songs than were asked for. All of
/// them is all of them, whatever records they are in.
pub fn sample(mut songs: Vec<Song>, wanted: usize, rng: &mut impl rand::Rng) -> Vec<Song> {
    if wanted >= songs.len() {
        songs.shuffle(rng);
        return songs;
    }
    let share = (wanted * SHARE).div_ceil(10).max(LEAST);
    let mut known = HashMap::new();
    let mut records = Vec::<Vec<usize>>::new();
    for (at, song) in songs.iter().enumerate() {
        let record = *known.entry(Record::of(song)).or_insert(records.len());
        if record == records.len() { records.push(Vec::new()); }
        records[record].push(at);
    }
    for record in &mut records {
        record.shuffle(rng);
        record.truncate(share);
    }
    let mut picked = Vec::with_capacity(wanted);
    while picked.len() < wanted && !records.is_empty() {
        records.shuffle(rng);
        for record in &mut records {
            if picked.len() < wanted { picked.extend(record.pop()); }
        }
        records.retain(|record| !record.is_empty());
    }
    let mut songs: Vec<Option<Song>> = songs.into_iter().map(Some).collect();
    picked.into_iter().filter_map(|at| songs[at].take()).collect()
}

/// What tells the record of a song from any other. Its name alone does not:
/// many are called the same.
#[derive(PartialEq, Eq, Hash)]
enum Record<'s> {
    Known(i64),
    Named(&'s str, &'s str),
    /// The disc image or the sheet it is in.
    Inside(&'s str),
    /// No record, which is one of its own.
    Alone(&'s str),
}

impl<'s> Record<'s> {
    fn of(song: &'s Song) -> Self {
        if song.record != 0 { return Self::Known(song.record); }
        if !song.album.is_empty() { return Self::Named(&song.album, &song.artist); }
        container_of(&song.path).map_or(Self::Alone(&song.path), Self::Inside)
    }
}

/// The artist and the title a song is told by, or none where one of them is
/// not known.
fn name_of(song: &Song) -> Option<(String, String)> {
    let artist = without_guests(plain(&song.artist));
    let title = without_remaster(without_guests(plain(&song.title)));
    // What stands for an artist nobody knows says nothing of the song.
    let unknown = is_various(&artist) || artist.trim_matches(['[', ']', '<', '>']) == "unknown artist";
    (!artist.is_empty() && !title.is_empty() && !unknown).then_some((artist, title))
}

/// In small letters, with single spaces, and with the quotes and dashes a
/// keyboard writes.
fn plain(text: &str) -> String {
    let written: String = text.to_lowercase().chars().map(|c| match c {
        '\u{2018}' | '\u{2019}' => '\'',
        '\u{201c}' | '\u{201d}' => '"',
        '\u{2010}' | '\u{2011}' | '\u{2013}' | '\u{2014}' => '-',
        c => c,
    }).collect();
    spaced(&written)
}

fn spaced(text: &str) -> String { text.split_whitespace().collect::<Vec<_>>().join(" ") }

const OPEN: [char; 3] = ['(', '[', '{'];
const CLOSE: [char; 3] = [')', ']', '}'];

fn without_guests(mut text: String) -> String {
    while let Some(guests) = guests(&text) { text.replace_range(guests, ""); }
    spaced(&text)
}

/// Where a text names its guests: from "feat." to the end of its bracket, or
/// outside of one to the next bracket or dash. What comes after them says
/// something else, as that it is live.
fn guests(text: &str) -> Option<Range<usize>> {
    let words = text.char_indices().filter(|(_, c)| *c == ' ' || OPEN.contains(c)).map(|(at, c)| at + c.len_utf8());
    for at in words {
        let (before, rest) = (text[..at].trim_end(), &text[at..]);
        let opened = before.ends_with(OPEN);
        // Without its dot it is also a word, unless a bracket begins with it.
        let names = ["feat.", "ft.", "featuring "].iter().any(|mark| rest.starts_with(mark))
            || opened && ["feat ", "ft "].iter().any(|mark| rest.starts_with(mark));
        if !names || before.is_empty() { continue; }
        let inside = before.chars().fold(0, |depth, c| depth + i32::from(OPEN.contains(&c)) - i32::from(CLOSE.contains(&c))) > 0;
        let mut depth = 0;
        let end = rest.char_indices().find(|(at, c)| {
            if !inside && (OPEN.contains(c) || rest[*at..].starts_with(" - ")) { return true; }
            depth += i32::from(OPEN.contains(c)) - i32::from(CLOSE.contains(c));
            depth < 0
        }).map_or(rest.len(), |(end, _)| end);
        // A bracket with nothing else in it goes too.
        if opened { return Some(before.len() - 1..(at + end + 1).min(text.len())); }
        return Some(before.len()..at + rest[..end].trim_end().len());
    }
    None
}

/// A title without the endings that say it was remastered, in brackets or
/// not. Whatever else an ending says stays: that it is live, or a movement.
fn without_remaster(mut text: String) -> String {
    // A title can begin with a bracket, and that is no ending.
    let mut from = text.chars().next().map_or(0, char::len_utf8);
    while let Some(open) = text.get(from..).and_then(|rest| rest.find(OPEN)).map(|at| from + at) {
        let Some(close) = text[open..].find(CLOSE).map(|at| open + at) else { break };
        let kept = before_remaster(&text[open + 1..close]).to_string();
        if kept.is_empty() {
            text.replace_range(open..=close, "");
            from = open;
        } else {
            text.replace_range(open + 1..close, &kept);
            from = open + 1;
        }
    }
    let kept = before_remaster(&text);
    // A song can be called that.
    if kept.is_empty() { spaced(&text) } else { spaced(kept) }
}

/// What comes before the words that say it was remastered, and when or how.
/// All of it when it does not end so.
fn before_remaster(text: &str) -> &str {
    let (mut cut, mut says, mut after) = (text.len(), false, "");
    while cut > 0 {
        let left = text[..cut].trim_end();
        let at = left.rfind(' ').map_or(0, |at| at + 1);
        let word = &left[at..];
        let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
        // Nothing before a dash is part of how it was done.
        if says && (bare.is_empty() || word.ends_with([',', ';', ':', '/'])) { break; }
        let remaster = bare.starts_with("remast");
        if !(remaster || bare.is_empty() || tells_which(bare, after)) { break; }
        says |= remaster;
        (cut, after) = (at, bare);
    }
    if says { text[..cut].trim_end_matches([' ', '-', ',', ';', ':', '/']) } else { text }
}

/// Whether a word beside "remaster" only tells which one it is. A number
/// does when it is a year, or says so by the word `after` it.
fn tells_which(word: &str, after: &str) -> bool {
    let digits = |word: &str| !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit());
    word.len() == 4 && digits(word) && (word.starts_with("19") || word.starts_with("20"))
        || matches!(word, "digital" | "digitally" | "version" | "edition" | "mono" | "stereo" | "anniversary" | "24-bit" | "bit")
        || after == "bit" && digits(word)
        || after == "anniversary" && ["st", "nd", "rd", "th"].iter().any(|end| word.strip_suffix(end).is_some_and(digits))
}

#[cfg(test)]
mod tests;
