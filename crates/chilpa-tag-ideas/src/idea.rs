//! One line of the page: a tag, why it is offered and the tracks it is
//! offered for.

use crate::Result;
use chilpa_library::store::tags::{Accepted, Offered, Tag};
use chilpa_library::Library;
use std::cmp::Ordering;

/// The group a mood's tag goes in.
const MOOD: &str = "mood";
const COVERS: usize = 4;
/// How many tracks the covers are looked for in.
const LOOKED: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    /// They are in the mood the tag is named after.
    Mood,
    /// They sound like the tracks that have it.
    Similar,
    /// They are the same recording as one that has it.
    Copy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Idea {
    /// Tells it from any other on the page: `mood.sad`, `similar:7`, `copy:7`.
    pub key: String,
    /// `None` while the mood is no tag.
    pub tag: Option<i64>,
    /// The tag's name as it is kept. One of Chilpa's words is in English, to
    /// be translated by whoever shows it.
    pub name: String,
    /// Which of Chilpa's words it is, if it is one.
    pub word: Option<String>,
    pub reason: Reason,
    /// The tracks to play and to add, and none else. A mood comes in the
    /// order Play takes it, the ones that sound alike with the closest first
    /// and copies in shelf order.
    pub tracks: Vec<i64>,
    /// Up to four, of different records.
    pub covers: Vec<String>,
}

impl Idea {
    pub(crate) fn of(library: &Library, tag: &Tag, reason: Reason, tracks: Vec<i64>) -> Result<Self> {
        let key = match reason {
            Reason::Mood => tag.word_key.clone().unwrap_or_default(),
            Reason::Similar => format!("similar:{}", tag.id),
            Reason::Copy => format!("copy:{}", tag.id),
        };
        let covers = covers(library, &tracks)?;
        Ok(Self { key, tag: Some(tag.id), name: tag.name.clone(), word: tag.word_key.clone(), reason, tracks, covers })
    }

    /// The key it is turned down under.
    pub(crate) fn offered_as(&self) -> String {
        match (self.reason, self.tag) {
            (Reason::Similar | Reason::Copy, Some(tag)) => tag_key(tag),
            _ => self.key.clone(),
        }
    }
}

pub(crate) fn tag_key(tag: i64) -> String {
    format!("tag:{tag}")
}

pub(crate) fn covers(library: &Library, tracks: &[i64]) -> Result<Vec<String>> {
    library.sonic_covers(&tracks[..tracks.len().min(LOOKED)], COVERS)
}

/// "B2" before "B10".
pub(crate) fn by_name(a: &Idea, b: &Idea) -> Ordering {
    chilpa_collate::natural(&a.name.to_lowercase(), &b.name.to_lowercase()).then_with(|| a.key.cmp(&b.key))
}

/// Puts the tag on the tracks of the idea, those and no others, and makes it
/// when it is a mood that was no tag. What comes back is for [`undo`]. It
/// fails when the tag is gone.
pub fn take(library: &Library, idea: &Idea) -> Result<Accepted> {
    let offered = match (idea.reason, &idea.word, idea.tag) {
        (Reason::Mood, Some(key), _) => Offered::Word { key, name: &idea.name, group: MOOD },
        (_, _, Some(tag)) => Offered::Tag(tag),
        (_, Some(key), None) => Offered::Word { key, name: &idea.name, group: MOOD },
        (_, None, None) => return Ok(Accepted::default()),
    };
    library.accept_offer(offered, &idea.tracks)
}

/// Takes that back: the tag comes off the tracks that got it then and goes
/// itself if it was made for them, unless something else has it by now.
pub fn undo(library: &Library, taken: &Accepted) -> Result<()> {
    library.take_back_offer(taken)
}
