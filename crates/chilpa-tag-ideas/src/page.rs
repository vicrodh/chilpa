//! Which of its four faces the page has, and what goes in it.

use crate::dismiss::Refused;
use crate::idea::Idea;
use crate::{copies::copies, heard::heard, ready, similar::{near, similar}, Result};
use chilpa_library::store::recordings::Recordings;
use chilpa_library::store::tags::HeardAlbum;
use chilpa_library::Library;
use chilpa_sonic::Learned;
use std::collections::HashMap;

/// What the listener chose elsewhere, and the page goes by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Given {
    /// Moods is on.
    pub moods: bool,
    /// "Suggest tags" is on. Off, the page is as without Moods.
    pub suggest: bool,
    /// Moods may be mentioned where it is off: "Don't show again" was not
    /// pressed, and there is one for this system.
    pub mention: bool,
    /// What a mood is shuffled by.
    pub seed: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// The cloud and the lists, and what Moods has for them.
    TagsWithMoods,
    /// The cloud and the lists, and copies without a tag.
    Tags,
    /// No tag yet: the moods, and then what was heard.
    NewWithMoods,
    /// No tag yet: what was heard.
    New,
}

impl State {
    /// Whether there are tags, and so a cloud and lists to show.
    pub fn has_tags(self) -> bool {
        matches!(self, Self::TagsWithMoods | Self::Tags)
    }
}

/// A part of the page. One with nothing in it is not there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Section {
    /// "Ready to become tags", three at most.
    Ready(Vec<Idea>),
    /// "Same recording, no tag yet", one for each tag, by name.
    Copies(Vec<Idea>),
    /// "Start with your moods", in the order of the moods.
    Moods(Vec<Idea>),
    /// "Start with what you've been playing", or "Or with …" when it is not
    /// `first`.
    Heard { albums: Vec<HeardAlbum>, first: bool },
}

impl Section {
    fn is_empty(&self) -> bool {
        match self {
            Self::Ready(ideas) | Self::Copies(ideas) | Self::Moods(ideas) => ideas.is_empty(),
            Self::Heard { albums, .. } => albums.is_empty(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub state: State,
    /// What goes under the cloud, or under the explanation when there are no
    /// tags, from top to bottom.
    pub sections: Vec<Section>,
    /// The one line that says what Moods would add goes at the end.
    pub mention_moods: bool,
}

/// Which face the page has. Quick, for what is drawn before [`page`] comes.
pub fn state(library: &Library, given: &Given) -> Result<State> {
    Ok(match (library.has_tags()?, given.moods && given.suggest) {
        (true, true) => State::TagsWithMoods,
        (true, false) => State::Tags,
        (false, true) => State::NewWithMoods,
        (false, false) => State::New,
    })
}

/// The whole page. A large library is read by several threads for the good
/// part of a second it takes one, but not from inside a transaction.
pub fn page(library: &Library, given: &Given) -> Result<Page> {
    let state = state(library, given)?;
    let mut sections = Vec::new();
    match state {
        State::TagsWithMoods => {
            let (tags, tagged, refused) = (library.tag_words()?, library.tagged_tracks()?, Refused::read(library)?);
            let (near, (recordings, moods)) = both(library, |library| near(library, &tags, &tagged), |library| {
                let (recordings, learned) = read(library)?;
                let moods = ready::moods(library, learned, &tags, &tagged, &recordings, &refused)?;
                Ok((recordings, moods))
            })?;
            let mut ideas = similar(library, &tags, near, &tagged, &recordings, &refused)?;
            ideas.extend(moods);
            let mut ideas = ready::ready(ideas);
            ready::shuffle(&mut ideas, &recordings, given.seed);
            sections.push(Section::Ready(ideas));
        }
        State::Tags => {
            let ((tags, tagged), recordings) = both(library, |library| Ok((library.tag_words()?, library.tagged_tracks()?)), Library::recordings_at_once)?;
            sections.push(Section::Copies(copies(library, &tags, &tagged, &recordings, &Refused::read(library)?)?));
        }
        State::NewWithMoods => {
            let (recordings, learned) = read(library)?;
            let mut ideas = ready::moods(library, learned, &[], &HashMap::new(), &recordings, &Refused::read(library)?)?;
            ready::shuffle(&mut ideas, &recordings, given.seed);
            sections.push(Section::Moods(ideas));
        }
        State::New => {}
    }
    sections.retain(|section| !section.is_empty());
    if !state.has_tags() {
        let first = sections.is_empty();
        sections.push(Section::Heard { albums: heard(library)?, first });
    }
    sections.retain(|section| !section.is_empty());
    Ok(Page { state, sections, mention_moods: !given.moods && given.mention })
}

/// The recordings and what the moods are told from.
fn read(library: &Library) -> Result<(Recordings, Learned)> {
    both(library, Library::recordings_at_once, Learned::read)
}

/// Does both, at the same time when the library is large.
fn both<A, B: Send>(library: &Library, one: impl FnOnce(&Library) -> Result<A>, other: impl FnOnce(&Library) -> Result<B> + Send) -> Result<(A, B)> {
    let Some(beside) = library.beside()? else { return Ok((one(library)?, other(library)?)) };
    std::thread::scope(|scope| {
        let other = scope.spawn(move || other(&beside));
        let one = one(library);
        let other = other.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        Ok((one?, other?))
    })
}
