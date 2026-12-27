//! Which folders of a record may be looked in for what moves.
use std::path::{Path, PathBuf};

/// The folders of `files` that `own` says are only this record's, `set`
/// giving the one a whole set of discs is in; and the cover it shows, empty
/// when that one is from a folder that other records share.
pub fn places(files: impl Iterator<Item = PathBuf>, set: impl Fn(&Path) -> PathBuf, own: impl Fn(&Path) -> bool, shown: String) -> (Vec<PathBuf>, String) {
    let mut folders: Vec<PathBuf> = Vec::new();
    for file in files.filter(|file| file.is_absolute()) {
        for folder in [Some(set(&file)), file.parent().map(Path::to_path_buf)].into_iter().flatten() {
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        }
    }
    let (folders, shared): (Vec<_>, Vec<_>) = folders.into_iter().partition(|folder| own(folder));
    // The cover may be from the folder itself, or from one of pictures in it.
    let above = Path::new(&shown).ancestors().skip(1).take(2).find(|above| folders.iter().chain(&shared).any(|folder| folder == above));
    let borrowed = above.is_some_and(|above| shared.iter().any(|folder| folder == above));
    (folders, if borrowed { String::new() } else { shown })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn found(files: &[&str], shown: &str) -> (Vec<PathBuf>, String) {
        // Only what is under `/own` is this record's.
        places(files.iter().map(PathBuf::from), |_| "/own/set".into(), |folder| folder.starts_with("/own"), shown.into())
    }

    #[test]
    fn each_folder_is_there_once_and_only_when_it_is_the_records() {
        let folders = found(&["/own/set/CD1/1.flac", "/own/set/CD1/2.flac", "/shared/3.flac", "beside.flac"], "").0;
        assert_eq!(folders, [Path::new("/own/set"), Path::new("/own/set/CD1")]);
    }

    #[test]
    fn a_cover_from_a_shared_folder_is_left_out() {
        for (shown, kept) in [("/shared/cover.gif", false), ("/shared/Covers/a.gif", false), ("/own/set/cover.gif", true), ("/kept/server.webp", true)] {
            assert_eq!(!found(&["/own/set/1.flac", "/shared/2.flac"], shown).1.is_empty(), kept, "{shown}");
        }
    }
}
