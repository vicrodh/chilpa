//! Podcast episodes go to a device from their public address, through files
//! that last as long as the review and the sync they are for.
use chilpa_sync::{Cancellation, Input};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Why the episodes are not here: the sync itself stopped, or in words.
pub enum Unstaged { Sync(chilpa_sync::Error), Said(String) }
fn said(message: &str) -> Unstaged { Unstaged::Said(message.to_owned()) }

impl std::fmt::Debug for Episode {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Episode")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Episode {
    pub id: String,
    pub title: String,
    pub show: String,
    pub publisher: String,
    pub url: String,
    pub format: String,
}
impl Episode {
    pub fn valid(&self) -> bool {
        !self.id.is_empty()
            && self.id.len() <= 256
            && !self.title.is_empty()
            && [&self.title, &self.show, &self.publisher]
                .iter()
                .all(|s| s.len() <= 1024)
            && Self::public_audio(&self.url, &self.format)
    }
    pub fn public_audio(url: &str, format: &str) -> bool {
        url.len() <= 8192 && chilpa_core::download::allowed(url)
            && ["mp3", "m4a", "aac", "ogg", "opus", "flac", "wav"].contains(&format)
    }
}

/// I keep at most 2 GiB of task-owned temporary audio, 512 MiB per episode, until review/apply ends.
pub fn stage(
    episodes: &[&Episode],
    inputs: &mut Vec<Input>,
    cancel: &Cancellation,
) -> Result<Option<tempfile::TempDir>, Unstaged> {
    if episodes.is_empty() {
        return Ok(None);
    }
    let directory = tempfile::tempdir().map_err(|_| {
        said(chilpa_i18n::mark("Temporary episode storage is unavailable."))
    })?;
    let mut remaining = 2u64 * 1024 * 1024 * 1024;
    for episode in episodes {
        cancel.check().map_err(Unstaged::Sync)?;
        if !episode.valid() {
            return Err(said(chilpa_i18n::mark("This episode does not have a supported public audio file.")));
        }
        if inputs.iter().any(|input| input.id == episode.id) {
            continue;
        }
        let path = directory.path().join(format!(
            "{:x}.{}",
            Sha256::digest(&episode.id),
            episode.format
        ));
        let mut output = std::fs::File::create(&path).map_err(|_| {
            said(chilpa_i18n::mark("Temporary episode storage is unavailable."))
        })?;
        let bytes = chilpa_core::download::download(
            &episode.url,
            &mut output,
            remaining.min(512 * 1024 * 1024),
            || cancel.check().is_err(),
        )
        .map_err(said)?;
        remaining -= bytes;
        inputs.push(Input {
            id: episode.id.clone(),
            source: path,
            artist: episode.publisher.clone(),
            album: episode.show.clone(),
            title: episode.title.clone(),
            track_number: 0,
            position: None,
        });
        if inputs.len() > chilpa_sync::MAX_ASSETS {
            return Err(said(chilpa_i18n::mark(
                    "A device selection can contain at most 50,000 files and playlists.",
                )));
        }
    }
    Ok(Some(directory))
}
