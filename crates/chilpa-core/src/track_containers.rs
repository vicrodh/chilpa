//! The files that hold tracks, as one reader for the scan: disc images and
//! CUE sheets.

use crate::cue_tracks::{is_sheet, CueSheets};
use crate::sacd_tracks::DiscImages;
use chilpa_library::scan::{Containers, Contents, ContainedTrack};
use std::path::{Path, PathBuf};

/// Each file goes to the reader its extension names; a disc image is read
/// exactly as `DiscImages` reads it.
pub struct TrackContainers;

impl TrackContainers {
    fn reader(path: &Path) -> &'static (dyn Containers + Send + Sync) {
        if is_sheet(path) { &CueSheets } else { &DiscImages }
    }
}

impl Containers for TrackContainers {
    fn may_hold(&self, path: &Path) -> bool {
        DiscImages.may_hold(path) || CueSheets.may_hold(path)
    }

    fn tracks(&self, path: &Path) -> Option<Vec<ContainedTrack>> {
        Self::reader(path).tracks(path)
    }

    fn contents(&self, path: &Path) -> Contents {
        Self::reader(path).contents(path)
    }

    fn evidence_stamp(&self, path: &Path) -> u64 {
        Self::reader(path).evidence_stamp(path)
    }

    fn claims(&self, path: &Path) -> Option<Vec<PathBuf>> {
        Self::reader(path).claims(path)
    }

    fn cover_from(&self, path: &Path) -> Option<PathBuf> {
        Self::reader(path).cover_from(path)
    }
}

/// The reader for everything that holds tracks, for a scan that runs on its
/// own thread.
pub fn track_containers() -> std::sync::Arc<dyn Containers + Send + Sync> {
    std::sync::Arc::new(TrackContainers)
}

/// Paths as the tracks they hold: a SACD image or a CUE sheet that cuts an
/// audio file as one path per track, anything else as it is.
pub fn expand(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::with_capacity(paths.len());
    for path in paths {
        if is_sheet(path) {
            match crate::cue_tracks::expand_sheet(path) {
                Some(tracks) => out.extend(tracks),
                None => out.push(path.clone()),
            }
        } else {
            out.extend(crate::sacd_tracks::expand(std::slice::from_ref(path)));
        }
    }
    out
}

/// True for a file that holds tracks: a disc image or a CUE sheet.
pub fn holds_tracks(path: &Path) -> bool {
    crate::sacd_tracks::is_image(path) || is_sheet(path)
}
