//! The moving covers a record's folder has.
use crate::{probe_within, Allowance, Kind, Motion};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Names a moving cover goes by, the likeliest first.
const NAMES: [&str; 5] = ["cover", "folder", "front", "album", "motion"];
const FRAMES: [&str; 2] = ["webp", "gif"];

/// What was found: one kept as frames, and one played as video. A folder may
/// have both, and each place that shows a cover takes the one it can afford.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Beside {
    pub frames: Option<(PathBuf, Motion)>,
    pub video: Option<(PathBuf, Motion)>,
}

/// The moving covers directly in `folder`. A still `cover.webp` is not one.
pub fn beside(folder: &Path) -> Beside {
    let mut allowance = Allowance::new();
    let until = allowance.until;
    let Ok(entries) = std::fs::read_dir(folder) else { return Beside::default() };
    let mut named: Vec<(usize, usize, PathBuf)> = entries
        .take_while(|_| Instant::now() < until)
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let stem = path.file_stem()?.to_str()?.to_lowercase();
            let extension = path.extension()?.to_str()?.to_lowercase();
            let name = NAMES.iter().position(|known| *known == stem)?;
            let format = if extension == "mp4" { FRAMES.len() } else { FRAMES.iter().position(|known| *known == extension)? };
            Some((name, format, path))
        })
        .collect();
    named.sort();
    let mut found = Beside::default();
    for (_, format, path) in named {
        let filled = if format == FRAMES.len() { found.video.is_some() } else { found.frames.is_some() };
        if filled {
            continue;
        }
        if allowance.spent() {
            break;
        }
        let Some(motion) = probe_within(&path, &mut allowance) else { continue };
        let place = if motion.kind == Kind::Mp4 { &mut found.video } else { &mut found.frames };
        place.get_or_insert((path, motion));
    }
    found
}
