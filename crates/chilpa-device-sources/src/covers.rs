//! Decides which album folders need a `cover.jpg`: their first file carries no picture and the
//! library has one, sent as it is when it is a JPEG and as a JPEG of at most 1000 px otherwise.
use chilpa_sync::{Cancellation, Cover, Result, ReviewProgress};
use std::path::{Path, PathBuf};

/// One (artist, album) folder of a selection: its lowest-numbered file and the library's cover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Want { pub artist: String, pub album: String, pub first: PathBuf, pub artwork: Option<PathBuf> }
pub struct Covers { pub covers: Vec<Cover>, pub missing: Vec<String> }

/// `converted` gives a picture as a JPEG of at most that many pixels a side.
pub fn covers(wants: &[Want], cancel: &Cancellation, progress: &mut dyn FnMut(ReviewProgress),
    converted: impl Fn(&Path, u32) -> Option<PathBuf>) -> Result<Covers> {
    // A file whose tags cannot be read counts as one without a picture.
    resolve_with(wants, cancel, progress, converted, |path| chilpa_tags::read(path).is_ok_and(|info| info.tags.pictures > 0))
}

fn resolve_with(wants: &[Want], cancel: &Cancellation, progress: &mut dyn FnMut(ReviewProgress),
    converted: impl Fn(&Path, u32) -> Option<PathBuf>, has_picture: impl Fn(&Path) -> bool) -> Result<Covers> {
    let mut resolved = Covers { covers: Vec::new(), missing: Vec::new() };
    for (index, want) in wants.iter().enumerate() {
        progress(ReviewProgress { stage: "covers", completed: index, total: wants.len(), current_path: want.album.clone(), selected_bytes: 0 });
        cancel.check()?;
        if want.album.is_empty() || has_picture(&want.first) { continue; }
        let source = want.artwork.as_deref().filter(|path| path.is_file())
            .and_then(|art| if jpeg(art) { Some(art.to_path_buf()) } else { converted(art, 1000) });
        match source {
            Some(source) => resolved.covers.push(Cover { artist: want.artist.clone(), album: want.album.clone(), source }),
            None => resolved.missing.push(want.album.clone()),
        }
    }
    Ok(resolved)
}

fn jpeg(path: &Path) -> bool {
    use std::io::Read;
    let mut magic = [0u8; 3];
    std::fs::File::open(path).and_then(|mut file| file.read_exact(&mut magic)).is_ok() && magic == [0xFF, 0xD8, 0xFF]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn want(directory: &Path, artwork: Option<PathBuf>) -> Want {
        Want { artist: "Artist".into(), album: "Record".into(), first: directory.join("track.flac"), artwork }
    }

    #[test]
    fn a_jpeg_goes_as_it_is_another_format_is_converted_and_a_missing_one_is_said() {
        let directory = tempfile::tempdir().unwrap();
        let jpeg = directory.path().join("art.jpg");
        std::fs::write(&jpeg, [0xFF, 0xD8, 0xFF, 0xE0, 0, 16]).unwrap();
        let png = directory.path().join("art.png");
        std::fs::write(&png, b"\x89PNG").unwrap();
        let small = directory.path().join("small.jpg");
        let wants = [want(directory.path(), Some(jpeg.clone())), Want { album: "Other".into(), ..want(directory.path(), Some(png.clone())) },
            Want { album: "Bare".into(), ..want(directory.path(), None) }];
        let resolved = resolve_with(&wants, &Cancellation::default(), &mut |_| (), |art, side| (art == png && side == 1000).then(|| small.clone()), |_| false).unwrap();
        assert_eq!(resolved.covers[0].source, jpeg);
        assert_eq!(resolved.covers[1].source, small);
        assert_eq!(resolved.missing, ["Bare"]);
    }

    #[test]
    fn files_that_carry_a_picture_need_no_cover() {
        let directory = tempfile::tempdir().unwrap();
        let jpeg = directory.path().join("art.jpg");
        std::fs::write(&jpeg, [0xFF, 0xD8, 0xFF]).unwrap();
        let resolved = resolve_with(&[want(directory.path(), Some(jpeg))], &Cancellation::default(), &mut |_| (), |_, _| None, |_| true).unwrap();
        assert!(resolved.covers.is_empty() && resolved.missing.is_empty());
    }
}
