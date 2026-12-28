//! What the listener turned down. A no is for the recording, whichever of its
//! copies it was said of and whichever comes later, and for the tag, whatever
//! it was offered for.
//!
//! It is kept by track, never by recording: which tracks are one recording
//! changes with the library.

use crate::idea::{tag_key, Idea};
use crate::Result;
use chilpa_library::store::recordings::{RecordingId, Recordings};
use chilpa_library::store::tags::{Tag, TurnedDown};
use chilpa_library::Library;
use std::collections::{HashMap, HashSet};

/// Turns an idea down for good: its tracks and every copy of them. What
/// comes back is for [`offer_again`]. `None` when its tag is gone, and
/// nothing is written.
pub fn dismiss(library: &Library, idea: &Idea) -> Result<Option<TurnedDown>> {
    let recordings = library.recordings()?;
    let mut tracks: HashSet<i64> = idea.tracks.iter().copied().collect();
    for track in &idea.tracks {
        tracks.extend(recordings.copies(recordings.of(*track)).iter().map(|copy| copy.track));
    }
    let mut tracks: Vec<i64> = tracks.into_iter().collect();
    tracks.sort_unstable();
    library.turn_down_offer(idea.tag, &idea.offered_as(), &tracks)
}

/// Takes that back. `false` when the tag is gone, and nothing is written.
pub fn offer_again(library: &Library, refused: &TurnedDown) -> Result<bool> {
    library.take_back_refusal(refused)
}

/// The tracks each tag was turned down for, by the key it was offered under.
pub(crate) struct Refused(HashMap<String, HashSet<i64>>);

impl Refused {
    pub(crate) fn read(library: &Library) -> Result<Self> {
        library.dismissed_tracks().map(Self)
    }

    /// The recordings a tag was turned down for.
    pub(crate) fn of_tag(&self, tag: &Tag, recordings: &Recordings) -> HashSet<RecordingId> {
        let mut found = self.of(&tag_key(tag.id), recordings);
        if let Some(word) = &tag.word_key {
            found.extend(self.of(word, recordings));
        }
        found
    }

    pub(crate) fn of(&self, key: &str, recordings: &Recordings) -> HashSet<RecordingId> {
        self.0.get(key).into_iter().flatten().map(|track| recordings.of(*track)).collect()
    }
}
