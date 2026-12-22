//! The check a save waits for when it writes a release's identity: the
//! album the library will put the record's files in once saved, judged the
//! way the batch judges it. It runs on a thread of its own, which reads the
//! library; the window's thread only asks and polls.

use super::draft::Draft;
use super::fields::{self, ALBUM, TRACK};
use super::save::goes;
use super::Mode;
use chilpa_meta::identity::{self, Offer, Verdict};
use chilpa_meta::{Provider, Release};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

/// A check under way.
pub(crate) struct Check {
    stop: Arc<AtomicBool>,
    done: Receiver<Result<(), String>>,
}

impl Check {
    /// Starts judging the album `draft` leaves once saved, reading the
    /// library at `library`. `None` when no thread could be started.
    pub(crate) fn start(library: PathBuf, draft: &Draft, release: Option<&Release>) -> Option<Self> {
        let (saved, offer, named) = (saved(draft), offer(draft, release), named(draft));
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let (finished, done) = channel();
        std::thread::Builder::new()
            .name("chilpa-metadata-check".into())
            .spawn(move || {
                let _ = finished.send(judge(&library, &saved, &offer, &named, &cancel));
            })
            .ok()?;
        Some(Self { stop, done })
    }

    /// What it found, once it is over: nothing in the way, or why not.
    pub(crate) fn finished(&self) -> Option<Result<(), String>> {
        match self.done.try_recv() {
            Ok(outcome) => Some(outcome),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(chilpa_i18n::t("the editor could not be started"))),
        }
    }
}

impl Drop for Check {
    /// A check nobody waits for stops at its next step.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// Whether a save of `draft` to `mode` writes a release's identity: a
/// field of MusicBrainz.
pub(crate) fn writes_identity(draft: &Draft, mode: Mode) -> bool {
    let identity = |name: &str| name.starts_with("musicbrainz_");
    ALBUM.iter().zip(&draft.album).any(|(field, cell)| identity(field.name) && goes(cell, mode))
        || draft.rows.iter().any(|row| TRACK.iter().zip(&row.cells).any(|(field, cell)| identity(field.name) && goes(cell, mode)))
}

/// What each file of `draft` will say once saved, by the path the library
/// names it and with the batch's names for the fields: what puts it in an
/// album, and who it says it is.
fn saved(draft: &Draft) -> Vec<(String, Map<String, Value>)> {
    draft
        .rows
        .iter()
        .enumerate()
        .map(|(at, row)| {
            let cell = |name: &str| fields::track(name).map_or(String::new(), |field| row.cells[field].now.trim().to_string());
            let number = |name: &str| cell(name).parse::<u64>().map_or(Value::Null, Value::from);
            let mut values = Map::new();
            for (name, field) in [("album", "title"), ("album_artist", "album_artist"),
                ("musicbrainz_release_id", "musicbrainz_release_id"), ("musicbrainz_release_group_id", "musicbrainz_release_group_id")] {
                values.insert(name.into(), Value::from(draft.album_value(at, field)));
            }
            for name in ["artist_credit", "musicbrainz_recording_id", "musicbrainz_track_id"] {
                values.insert(name.into(), Value::from(cell(name)));
            }
            values.insert("disc_number".into(), number("disc_number"));
            values.insert("track_number".into(), number("track_number"));
            values.insert("disc_total".into(), Value::from(row.disc_total));
            values.insert("track_total".into(), Value::from(row.track_total));
            (row.track.external_id.clone(), values)
        })
        .collect()
}

/// The release the record names once saved, as the batch offers one: the
/// release loaded when it is that one, or else the ids the form holds.
fn offer(draft: &Draft, release: Option<&Release>) -> Offer {
    let named = (0..draft.rows.len()).map(|row| (row, draft.album_value(row, "musicbrainz_release_id"))).find(|(_, id)| !id.is_empty());
    let (row, id) = named.unwrap_or_default();
    match release.filter(|release| release.provider == Provider::MusicBrainz && identity::same_id(&release.id, &id)) {
        Some(release) => Offer::from(release),
        None if draft.rows.is_empty() => Offer::default(),
        None => Offer::new(&id, &draft.album_value(row, "musicbrainz_release_group_id"), 0, Vec::new()),
    }
}

/// The file a refusal names: the first whose album the save changes, or
/// the first.
fn named(draft: &Draft) -> String {
    let record = ["title", "album_artist"].iter().any(|name| draft.album_cell(name).dirty());
    let changed = |row: &super::draft::Row| ["artist_credit", "disc_number"].iter().any(|name| fields::track(name).is_some_and(|at| row.cells[at].dirty()));
    let at = if record { 0 } else { draft.rows.iter().position(changed).unwrap_or(0) };
    draft.rows.get(at).map(|row| file_name(&row.track.external_id)).unwrap_or_default()
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Judges the album the files of `saved` will be in once saved: a file the
/// save brings into it that names another release than `offer` refuses
/// the save, as an album too big to read or a file of it that cannot be
/// read do. `named` is the file a refusal names.
fn judge(library: &Path, saved: &[(String, Map<String, Value>)], offer: &Offer, named: &str, cancel: &AtomicBool) -> Result<(), String> {
    let scope = crate::metadata_batch::album_of(library, saved, cancel)?;
    if scope.over {
        return Err(chilpa_i18n::t("This album has too many files to check, so nothing is filled from this match."));
    }
    if let Some(path) = &scope.unreadable {
        return Err(chilpa_i18n::t_args("{} could not be read, so nothing is filled from this match.", &[&file_name(path)]));
    }
    let (decision, _) = crate::metadata_batch::decide(&scope, &HashMap::new(), offer);
    // What is judged here is what the save brings into the album.
    let joins = scope.files.iter().zip(&decision.verdicts).any(|(file, verdict)| file.entry.is_none() && *verdict == Verdict::OtherRelease);
    if joins {
        return Err(chilpa_i18n::t_args("{} would join another album once saved, so nothing is filled from this match.", &[named]));
    }
    Ok(())
}
