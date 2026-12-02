//! Decides which album folders need a `cover.jpg`: their first file carries no picture and the
//! library has one, sent as it is when it is a JPEG and as a JPEG of at most 1000 px otherwise.
use super::UiError;
use chilpa_sync::{Cancellation, Cover, ReviewProgress};
use std::path::{Path, PathBuf};

/// One (artist, album) folder of a selection: its lowest-numbered file and the library's cover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Want { pub artist: String, pub album: String, pub first: PathBuf, pub artwork: Option<PathBuf> }
pub(crate) struct Resolved { pub covers: Vec<Cover>, pub missing: Vec<String> }

pub(crate) fn resolve(wants: &[Want], cancel: &Cancellation, progress: &mut dyn FnMut(ReviewProgress)) -> Result<Resolved, UiError> {
    // A file whose tags cannot be read counts as one without a picture.
    resolve_with(wants, cancel, progress, |path| chilpa_tags::read(path).is_ok_and(|info| info.tags.pictures > 0))
}

pub(crate) fn resolve_with(wants: &[Want], cancel: &Cancellation, progress: &mut dyn FnMut(ReviewProgress),
    has_picture: impl Fn(&Path) -> bool) -> Result<Resolved, UiError> {
    let mut resolved = Resolved { covers: Vec::new(), missing: Vec::new() };
    for (index, want) in wants.iter().enumerate() {
        progress(ReviewProgress { stage: "covers", completed: index, total: wants.len(), current_path: want.album.clone(), selected_bytes: 0 });
        cancel.check().map_err(UiError::from)?;
        if want.album.is_empty() || has_picture(&want.first) { continue; }
        let source = want.artwork.as_deref().filter(|path| path.is_file())
            .and_then(|art| if jpeg(art) { Some(art.to_path_buf()) } else { crate::covers::cover_derivative(art, 1000) });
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
    fn a_jpeg_goes_as_it_is_another_format_becomes_a_small_jpeg_and_a_missing_one_is_said() {
        let directory = tempfile::tempdir().unwrap();
        let jpeg = directory.path().join("art.jpg");
        std::fs::write(&jpeg, [0xFF, 0xD8, 0xFF, 0xE0, 0, 16]).unwrap();
        let png = directory.path().join("art.png");
        image::RgbImage::new(1600, 800).save(&png).unwrap();
        let wants = [want(directory.path(), Some(jpeg.clone())), Want { album: "Other".into(), ..want(directory.path(), Some(png)) },
            Want { album: "Bare".into(), ..want(directory.path(), None) }];
        let resolved = resolve_with(&wants, &Cancellation::default(), &mut |_| (), |_| false).unwrap();
        assert_eq!(resolved.covers[0].source, jpeg);
        let converted = &resolved.covers[1].source;
        assert_eq!(image::image_dimensions(converted).unwrap(), (1000, 500));
        assert_eq!(&std::fs::read(converted).unwrap()[..3], &[0xFF, 0xD8, 0xFF]);
        assert_eq!(resolved.missing, ["Bare"]);
    }

    #[test]
    fn files_that_carry_a_picture_need_no_cover() {
        let directory = tempfile::tempdir().unwrap();
        let jpeg = directory.path().join("art.jpg");
        std::fs::write(&jpeg, [0xFF, 0xD8, 0xFF]).unwrap();
        let resolved = resolve_with(&[want(directory.path(), Some(jpeg))], &Cancellation::default(), &mut |_| (), |_| true).unwrap();
        assert!(resolved.covers.is_empty() && resolved.missing.is_empty());
    }
}
