//! Writes what the listener decides about the moods, on a thread that may
//! wait.

use chilpa_library::Library;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

pub struct Editor {
    pub(crate) path: PathBuf,
    pub(crate) revision: Arc<AtomicU64>,
    /// A pass was running, or about to, when this was asked for.
    pub(crate) hearing: bool,
}

impl Editor {
    /// "Not this one": takes the track, and every copy of it, out of the mood
    /// for good. `false` when there is no such mood or track.
    pub fn reject(&self, mood: &str, track: i64) -> Result<bool, String> {
        self.write(|library| chilpa_sonic::reject(library, mood, track))
    }

    /// Takes that back.
    pub fn undo(&self, mood: &str, track: i64) -> Result<bool, String> {
        self.write(|library| chilpa_sonic::undo(library, mood, track))
    }

    /// "Keep as tag": puts the tag of the mood on these tracks, and says how
    /// many had not got it. The tag is the listener's from then on.
    pub fn keep_as_tag(&self, mood: &str, tracks: &[i64]) -> Result<usize, String> {
        let Some((key, name)) = chilpa_sonic::MOODS.iter().find(|(key, _)| *key == mood) else { return Ok(0) };
        let keep = |library: &Library| -> chilpa_sonic::Result<usize> {
            let tag = library.word_tag(key, name, "mood")?;
            let changed = library.tag_tracks(tag, tracks, true, "accepted")?;
            if changed > 0 { library.rebuild_tag_lists(Some(&[tag]))?; }
            Ok(changed)
        };
        Library::open(&self.path).and_then(|library| keep(&library)).map_err(|error| error.to_string())
    }

    /// "Save as playlist": these tracks, in this order, in a playlist that no
    /// longer follows the mood. Gives its id.
    pub fn keep_as_playlist(&self, name: &str, tracks: &[i64]) -> Result<i64, String> {
        let library = Library::open(&self.path).map_err(|error| error.to_string())?;
        chilpa_smart_lists::store::freeze(&library, name, "", tracks).map_err(|error| error.to_string())
    }

    /// Forgets everything Mood learned, but not what was turned down. `false`
    /// while a pass runs: it has to be stopped first. `Moods::forget` does.
    pub fn forget(&self) -> Result<bool, String> {
        if self.hearing {
            return Ok(false);
        }
        self.write(|library| chilpa_sonic::forget(library).map(|()| true))
    }

    fn write(&self, work: impl Fn(&Library) -> chilpa_sonic::Result<bool>) -> Result<bool, String> {
        let done = Library::open(&self.path).and_then(|library| work(&library)).map_err(|error| error.to_string())?;
        if done {
            self.revision.fetch_add(1, Ordering::Relaxed);
        }
        Ok(done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chilpa_library::store::sonic::{Model, VECTOR_LENGTH};

    #[test]
    fn what_the_listener_decides_is_kept_and_raises_the_moods_revision_only() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.db");
        let library = Library::open(&path).unwrap();
        let local = library.source_id("local", "default").unwrap();
        for id in 1..=10 {
            library.connection().execute(
                "INSERT INTO tracks(id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, ?3, ?3, ?1 * 20000, 0)",
                rusqlite::params![id, local, format!("/m/{id}.flac")]).unwrap();
            library.hear_now(id, &Model::new("model", 1), [0.1, id as f32 / 10.0, 0.1, 0.1, 0.1, 0.1], &vec![0.5; VECTOR_LENGTH]).unwrap();
        }
        let editor = Editor { path, revision: Arc::default(), hearing: false };
        let revision = || editor.revision.load(Ordering::Relaxed);
        let sad = || chilpa_sonic::mood(&library, "mood.sad", 1).unwrap().tracks.into_iter().map(|entry| entry.track).collect::<Vec<_>>();
        assert_eq!((sad(), revision()), (vec![10, 9, 8], 0));
        assert_eq!(editor.reject("mood.sad", 9), Ok(true));
        assert_eq!((sad(), revision()), (vec![10, 8], 1));
        assert_eq!(editor.reject("mood.none", 9), Ok(false));
        assert_eq!(editor.undo("mood.sad", 9), Ok(true));
        assert_eq!((sad(), revision()), (vec![10, 9, 8], 2));
        assert_eq!(editor.keep_as_tag("mood.sad", &[10, 9]), Ok(2));
        assert_eq!(editor.keep_as_tag("mood.sad", &[10, 9, 8]), Ok(1), "only what had not got it");
        assert_eq!(library.tags().unwrap().iter().map(|tag| tag.name.as_str()).collect::<Vec<_>>(), ["Melancholic"]);
        assert_eq!(editor.keep_as_tag("mood.none", &[10]), Ok(0));
        let kept = editor.keep_as_playlist("Rainy", &[10, 8, 9]).unwrap();
        assert_eq!(library.playlist_entries(kept).unwrap().iter().map(|entry| entry.track_id).collect::<Vec<_>>(), [Some(10), Some(8), Some(9)]);
        assert_eq!(Editor { path: editor.path.clone(), revision: editor.revision.clone(), hearing: true }.forget(), Ok(false));
        assert_eq!(editor.forget(), Ok(true));
        assert_eq!((sad(), revision()), (vec![], 3));
    }
}
