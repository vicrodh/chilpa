//! I turn an episode into a row, a track and the staged input of a sync.
use super::{catalog::Pick, failure, selection::OptionRow, UiError};
pub use chilpa_device_sources::Episode;
use chilpa_device_sources::{stage, Unstaged};
use chilpa_sync::{Cancellation, Input};

pub(super) fn row(episode: Episode) -> OptionRow {
    let id = episode.id.clone();
    OptionRow {
        id: id.clone(),
        name: episode.title.clone(),
        description: episode.show.clone(),
        checked: true,
        art: String::new(),
        pick: Pick::Episode {
            id,
            name: episode.title.clone(),
            episode,
        },
    }
}
pub(super) fn track(episode: &Episode) -> chilpa_library::ExportTrack {
    chilpa_library::ExportTrack {
        id: 0,
        key: episode.id.clone(),
        path: None,
        title: episode.title.clone(),
        artist: episode.publisher.clone(),
        album: episode.show.clone(),
        number: 0,
        position: None,
        disc: 1,
        available: true,
        artwork: None,
    }
}

pub(super) fn resolve(picks: &[Pick], inputs: &mut Vec<Input>, cancel: &Cancellation) -> Result<Option<tempfile::TempDir>, UiError> {
    let episodes: Vec<_> = picks.iter().filter_map(|pick| if let Pick::Episode { episode, .. } = pick { Some(episode) } else { None }).collect();
    stage(&episodes, inputs, cancel).map_err(|stopped| match stopped {
        Unstaged::Sync(error) => error.into(),
        Unstaged::Said(message) => failure(&message, ""),
    })
}
