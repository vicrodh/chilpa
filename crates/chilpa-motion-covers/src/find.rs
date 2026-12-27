//! The moving covers a record's folder has. The two kinds are asked for
//! apart: looking for one never opens a file of the other.
use crate::{mp4, GoOn};
use std::fs::File;
use std::path::{Path, PathBuf};

/// Names a moving cover goes by, the likeliest first.
const NAMES: [&str; 5] = ["cover", "folder", "front", "album", "motion"];

/// The files directly in `folder` that may be an animated picture, the
/// likeliest first. None is opened: a still `cover.webp` is among them.
pub fn pictures(folder: &Path, go_on: GoOn) -> Vec<PathBuf> {
    named(folder, &["webp", "gif"], go_on)
}

/// The video directly in `folder` that hardware decodes.
pub fn video(folder: &Path, go_on: GoOn) -> Option<PathBuf> {
    named(folder, &["mp4"], go_on).into_iter().find(|path| {
        // Asked before opening: opening a pipe waits for somebody to write.
        std::fs::metadata(path).is_ok_and(|about| about.is_file())
            && File::open(path).is_ok_and(|mut file| {
                let length = file.metadata().map_or(0, |about| about.len());
                mp4::plays(&mut file, length, go_on)
            })
    })
}

/// One file for each name and format, however its name is written.
fn named(folder: &Path, formats: &[&str], go_on: GoOn) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut found: Vec<(usize, usize, PathBuf)> = entries
        .take_while(|_| go_on())
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let stem = path.file_stem()?.to_str()?.to_lowercase();
            let extension = path.extension()?.to_str()?.to_lowercase();
            let name = NAMES.iter().position(|known| *known == stem)?;
            let format = formats.iter().position(|known| *known == extension)?;
            Some((name, format, path))
        })
        .collect();
    found.sort();
    found.dedup_by_key(|(name, format, _)| (*name, *format));
    found.into_iter().map(|(_, _, path)| path).collect()
}
