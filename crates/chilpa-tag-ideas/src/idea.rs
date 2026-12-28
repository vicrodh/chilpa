//! One line of the page: a tag, why it is offered and the tracks it is
//! offered for.

use crate::Result;
use chilpa_library::store::recordings::{RecordingId, Recordings};
use chilpa_library::store::tags::{Accepted, Offered, Tag, TagId};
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
    pub tag: Option<TagId>,
    /// The tag's name as it is kept. One of Chilpa's words is in English, to
    /// be translated by whoever shows it.
    pub name: String,
    /// Which of Chilpa's words the tag is, or would be. A mood whose tag is
    /// the listener's own has none.
    pub word: Option<String>,
    pub reason: Reason,
    /// The tracks to play and to add, and none else. A mood comes in the
    /// order Play takes it, the ones that sound alike with the closest first
    /// and copies in shelf order.
    pub tracks: Vec<i64>,
    /// Up to four, of different records.
    pub covers: Vec<String>,
}

impl Reason {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Mood => "mood",
            Self::Similar => "similar",
            Self::Copy => "copy",
        }
    }
}

impl Idea {
    /// Its name as the listener reads it.
    pub fn label(&self) -> String {
        crate::shown(self.word.as_deref(), &self.name)
    }

    pub(crate) fn of(library: &Library, tag: &Tag, reason: Reason, tracks: Vec<i64>) -> Result<Self> {
        let key = format!("{}:{}", reason.key(), tag.id);
        let covers = covers(library, &tracks)?;
        Ok(Self { key, tag: Some(tag.which()), name: tag.name.clone(), word: tag.word_key.clone(), reason, tracks, covers })
    }

    /// The key it is turned down under.
    pub(crate) fn offered_as(&self) -> String {
        self.tag.map_or_else(|| self.key.clone(), |tag| tag_key(tag.number))
    }
}

pub(crate) fn tag_key(tag: i64) -> String {
    format!("tag:{tag}")
}

pub(crate) fn covers(library: &Library, tracks: &[i64]) -> Result<Vec<String>> {
    library.sonic_covers(&tracks[..tracks.len().min(LOOKED)], COVERS)
}

/// The best copy of each recording that can be heard here and the blacklist
/// does not hide. One with no such copy is left out.
pub(crate) fn best_copies(library: &Library, recordings: &Recordings, ids: &[RecordingId]) -> Result<Vec<i64>> {
    let here = |id: &RecordingId| recordings.copies(*id).iter().filter(|copy| copy.playable_here).map(|copy| copy.track);
    let mut hidden = library.blacklist_hidden_tracks(&ids.iter().filter_map(|id| here(id).next()).collect::<Vec<_>>())?;
    if !hidden.is_empty() {
        let next: Vec<i64> = ids.iter().filter(|id| here(id).next().is_some_and(|best| hidden.contains(&best))).flat_map(|id| here(id).skip(1)).collect();
        hidden.extend(library.blacklist_hidden_tracks(&next)?);
    }
    Ok(ids.iter().filter_map(|id| here(id).find(|track| !hidden.contains(track))).collect())
}

/// "B2" before "B10".
pub(crate) fn by_name(a: &Idea, b: &Idea) -> Ordering {
    chilpa_collate::natural(&a.name.to_lowercase(), &b.name.to_lowercase()).then_with(|| a.key.cmp(&b.key))
}

/// Puts the tag on the tracks of the idea, those and no others, and makes it
/// when it is a mood that was no tag. What comes back is for [`undo`]. `None`
/// when the tag is gone: nothing is written, and it is not made again.
pub fn take(library: &Library, idea: &Idea) -> Result<Option<Accepted>> {
    let offered = idea.tag.map_or(Offered::Word { key: &idea.key, name: &idea.name, group: MOOD }, Offered::Tag);
    library.accept_offer(offered, &idea.tracks)
}

/// Takes that back: the tag comes off the tracks that got it then and goes
/// itself if it was made for them, unless something else has it by now or it
/// was renamed. `false` when it is gone already, and nothing is written.
pub fn undo(library: &Library, taken: &Accepted) -> Result<bool> {
    library.take_back_offer(taken)
}
