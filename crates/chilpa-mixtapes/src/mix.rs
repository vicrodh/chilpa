//! A random mix of the songs of a mixtape: which of them are the same song,
//! how many can be asked for, and which ones play.

use chilpa_collate::natural_folded;
use chilpa_library::is_various;
use chilpa_library::store::shuffle_facts::ShuffleTrack;
use chilpa_models::inside::container_of;
use rand::seq::{IndexedRandom, SliceRandom};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

/// The sizes offered are this many songs apart.
const STEP: usize = 50;

/// How much of a mix one record may give, in tenths of the songs asked for,
/// and the fewest it may give whatever that comes to.
const SHARE: usize = 3;
const LEAST: usize = 2;

/// How far apart, in milliseconds, the lengths of one recording may be: a
/// source that counts whole seconds, and the silence a format adds.
const APART: u64 = 1_000;

/// A track with what is known of it. What nobody knows is empty, or 0.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Song {
    /// Its queue entry.
    pub path: String,
    pub title: String,
    pub artist: String,
    /// The work it is a part of, and who wrote it, with commas between them.
    pub work: String,
    pub composers: String,
    pub length_ms: u64,
    /// It is marked as explicit. The clean version of a song has its name and
    /// its length.
    pub explicit: bool,
    /// The name of its record, for one that has no `record`.
    pub album: String,
    /// Its record's id for whoever keeps it: the library's are above zero
    /// and those of a source's memory below.
    pub record: i64,
}

impl Song {
    /// One track by what its source said of it and what the library keeps of
    /// it: its name, its artist and its length by the library, and its record
    /// by its source.
    pub fn known(path: String, said: Option<Song>, kept: Option<ShuffleTrack>) -> Self {
        let (said, kept) = (said.unwrap_or_default(), kept.unwrap_or_default());
        let known = |kept: String, said: String| if kept.is_empty() { said } else { kept };
        let record = if said.record != 0 { said.record } else { kept.album_id.unwrap_or_default() };
        Song { path, title: known(kept.title, said.title), artist: known(kept.artist, said.artist), album: said.album, record,
            work: kept.work.unwrap_or_default(), composers: kept.composers,
            length_ms: if kept.duration_ms != 0 { kept.duration_ms } else { said.length_ms },
            explicit: kept.explicit.unwrap_or(said.explicit) }
    }
}

/// Each song once: of the tracks that are the same song, any one of them.
/// They keep the order they had.
///
/// Two songs taken for one would leave one out without a word, and one song
/// taken for two only plays twice. So wherever there is a doubt, they are two:
/// see `name_of` and `are_one`.
pub fn distinct(songs: Vec<Song>, rng: &mut impl rand::Rng) -> Vec<Song> {
    let mut paths = HashSet::new();
    let songs: Vec<Song> = songs.into_iter().filter(|song| paths.insert(song.path.clone())).collect();
    let mut names: Vec<(usize, Name)> = songs.iter().enumerate().filter_map(|(at, song)| Some((at, name_of(song)?))).collect();
    names.sort_by(|(_, a), (_, b)| a.against(b));
    let mut stays = vec![true; songs.len()];
    for alike in names.chunk_by(|(_, a), (_, b)| a.against(b).is_eq()) {
        if !are_one(alike, &songs) { continue; }
        let one = alike.choose(rng).map(|(at, _)| *at);
        for (at, _) in alike { stays[*at] = Some(*at) == one; }
    }
    songs.into_iter().zip(stays).filter(|(_, stays)| *stays).map(|(song, _)| song).collect()
}

/// Whether all the tracks of one name are the same recording. If any of them
/// may be another, the name does not tell which is which, and all of them
/// stay: a live album seldom says so in its titles, and any record has an
/// "Allegro" or a "Dialogue".
fn are_one(alike: &[(usize, Name)], songs: &[Song]) -> bool {
    let lengths = || alike.iter().map(|(at, _)| songs[*at].length_ms);
    let (Some(shortest), Some(longest)) = (lengths().min(), lengths().max()) else { return false };
    // No record has the same song twice.
    let mut records = HashSet::new();
    shortest > 0 && longest - shortest <= APART
        && alike.iter().all(|(at, _)| records.insert(Record::of(&songs[*at])))
        && agree(alike.iter().map(|(_, name)| &name.guests))
        && agree(alike.iter().map(|(_, name)| &name.year))
}

/// Whether those that say something say the same.
fn agree<'s>(said: impl Iterator<Item = &'s String>) -> bool {
    let mut said = said.filter(|said| !said.is_empty());
    said.next().is_none_or(|first| said.all(|other| natural_folded(first, other).is_eq()))
}

/// How many songs can be asked for: every fifty that the records can fill
/// with no more than the share of each, and all of them.
pub fn sizes(songs: &[Song]) -> Vec<usize> {
    let mut records = HashMap::<_, usize>::new();
    for song in songs { *records.entry(Record::of(song)).or_default() += 1; }
    // How many records have so many songs.
    let mut alike = BTreeMap::<usize, usize>::new();
    for songs in records.into_values() { *alike.entry(songs).or_default() += 1; }
    let fills = |size: &usize| alike.iter().map(|(songs, records)| songs.min(&share(*size)) * records).sum::<usize>() >= *size;
    (STEP..songs.len()).step_by(STEP).filter(fills).chain((!songs.is_empty()).then_some(songs.len())).collect()
}

/// How many songs one record may give to a mix of so many.
fn share(size: usize) -> usize { (size * SHARE).div_ceil(10).max(LEAST) }

/// So many of these songs in any order, or all of them.
///
/// No record gives more than its share of what is asked for, and they take
/// turns, so a long one does not fill the mix. That fills any size `sizes`
/// offers of these songs, and may leave another short. All of them is all of
/// them, whatever records they are in.
pub fn sample(mut songs: Vec<Song>, wanted: usize, rng: &mut impl rand::Rng) -> Vec<Song> {
    if wanted >= songs.len() {
        songs.shuffle(rng);
        return songs;
    }
    let share = share(wanted);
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

/// What a song is told by, and what was left out of it.
struct Name {
    artist: String,
    title: String,
    work: String,
    composers: String,
    explicit: bool,
    /// Who else is in it, and the year it was remastered in.
    guests: String,
    year: String,
}

impl Name {
    /// In any case, and with or without accents.
    fn against(&self, other: &Self) -> Ordering {
        natural_folded(&self.artist, &other.artist)
            .then_with(|| natural_folded(&self.title, &other.title))
            .then_with(|| natural_folded(&self.work, &other.work))
            .then_with(|| natural_folded(&self.composers, &other.composers))
            .then_with(|| self.explicit.cmp(&other.explicit))
    }
}

/// `None` for a song that nobody named, or whose title is only its place in
/// something: that one is only itself.
fn name_of(song: &Song) -> Option<Name> {
    let (artist, with) = without_guests(&plain(&song.artist));
    let (title, mut guests, year) = without_endings(plain(&song.title));
    // What stands for an artist nobody knows says nothing of the song.
    let unknown = is_various(&artist) || artist.trim_matches(['[', ']', '<', '>']) == "unknown artist";
    if artist.is_empty() || unknown || title.is_empty() || is_a_place(&title) { return None; }
    if guests.is_empty() { guests = with; }
    let composers = plain(&song.composers);
    let mut composers: Vec<&str> = composers.split(", ").collect();
    composers.sort_unstable();
    Some(Name { artist, title, work: plain(&song.work), composers: composers.join(", "), explicit: song.explicit, guests, year })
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
    written.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The first words of titles that many tracks have.
const PLACES: [&str; 48] = [
    "act", "chapter", "disc", "movement", "part", "scene", "side", "track",
    "bonus", "closing", "coda", "credits", "end", "ending", "epilogue", "finale", "hidden", "interlude", "intermezzo", "intro",
    "introduction", "opening", "outro", "overture", "prelude", "prologue", "reprise", "skit", "theme", "untitled",
    "adagio", "allegretto", "allegro", "andante", "aria", "chorus", "largo", "lento", "menuetto", "minuet", "presto", "recitative",
    "recitativo", "rondo", "scherzo", "vivace", "kyrie", "gloria",
];

/// Whether a title says where a track goes, and not which song it is: it
/// begins as many others do, or it has a number. A number may be that of a
/// movement, a chapter, a take or a year.
fn is_a_place(title: &str) -> bool {
    let mut words = title.split(' ').peekable();
    let bare = |word: &str| word.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    if title.chars().any(char::is_numeric) || words.peek().is_some_and(|first| PLACES.contains(&bare(first).as_str())) { return true; }
    while let Some(word) = words.next() {
        let numeral = bare(word);
        if numeral.is_empty() || !numeral.chars().all(|c| "ivxlc".contains(c)) { continue; }
        // A letter with a word after it is that letter, or whoever sings.
        let alone = word.ends_with(char::is_alphanumeric) && words.peek().is_some_and(|next| next.starts_with(char::is_alphanumeric));
        if numeral.len() > 1 || !alone { return true; }
    }
    false
}

/// An artist without the guests, and the guests.
fn without_guests(artist: &str) -> (String, String) {
    let mark = ["feat. ", "ft. ", "featuring "].iter().filter_map(|mark| {
        artist.match_indices(mark).map(|(at, _)| at).find(|at| *at > 0 && artist[..*at].ends_with([' ', '(', '['])).map(|at| (at, mark.len()))
    }).min();
    let Some((at, mark)) = mark else { return (artist.to_string(), String::new()) };
    let left = artist[..at].trim_end_matches([' ', '(', '[', ',']);
    (left.to_string(), artist[at + mark..].trim_end_matches([')', ']']).to_string())
}

/// A title without the endings that only name its guests or say that it was
/// remastered; then those guests, and the year. Such an ending is all of a
/// bracket, or what follows the last dash. Where a guest's name ends outside
/// of a bracket nobody can tell, so that stays in the title.
fn without_endings(mut title: String) -> (String, String, String) {
    let (mut guests, mut year) = (String::new(), String::new());
    while let Some((at, ending)) = ending(&title) {
        if let Some(said) = remastered(ending) { if year.is_empty() { year = said.to_string(); } }
        else if let Some(named) = ["feat. ", "featuring "].iter().find_map(|mark| ending.strip_prefix(mark)).filter(|names| !names.contains([',', ';', ':', '/'])) {
            if guests.is_empty() { guests = named.to_string(); }
        } else { break; }
        title.truncate(at);
    }
    (title, guests, year)
}

/// The last bracket of a title that ends with one, or what follows its last
/// dash, and where the title ends without it.
fn ending(title: &str) -> Option<(usize, &str)> {
    let (at, ending) = if title.ends_with([')', ']']) {
        let mut depth = 0;
        let (open, _) = title.char_indices().rev().find(|(_, c)| {
            depth += i32::from(matches!(c, ')' | ']')) - i32::from(matches!(c, '(' | '['));
            depth == 0
        })?;
        (open, &title[open + 1..title.len() - 1])
    } else {
        let dash = title.rfind(" - ")?;
        (dash, &title[dash + 3..])
    };
    let left = title[..at].trim_end().len();
    (left > 0).then_some((left, ending.trim()))
}

/// The year, if these words only say that it was remastered, or an empty one
/// if they do not tell it. "1968 version remastered" says which take it is.
fn remastered(words: &str) -> Option<&str> {
    let is_year = |word: &&str| word.len() == 4 && word.bytes().all(|b| b.is_ascii_digit());
    let mut said: Vec<&str> = words.split(' ').filter(|word| !is_year(word)).collect();
    if said.len() > 1 && matches!(said[0], "digital" | "digitally") { said.remove(0); }
    if said.len() > 1 && said[1] == "version" { said.remove(1); }
    let mut years = words.split(' ').filter(is_year);
    let year = years.next().unwrap_or_default();
    (said.len() == 1 && said[0].starts_with("remast") && years.next().is_none()).then_some(year)
}

#[cfg(test)]
mod tests;
