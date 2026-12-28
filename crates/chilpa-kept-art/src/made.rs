//! What a new cover is made of, and the file it ends as.
use chilpa_cover_maker::{reopened, Palette, Recipe};
use chilpa_library::Library;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The most pictures offered to make a cover of.
pub const OFFERED: usize = 20;
/// The covers of a playlist or a collection looked among for the ones a
/// recipe uses.
pub const READ: usize = 1000;

/// Whose cover it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverOf { Playlist(i64), Album(i64), Collection(i64) }

impl CoverOf {
    /// Whether there is any of its kind: none of a collection shows while
    /// Collections is off.
    pub fn is_on(self) -> bool { !matches!(self, Self::Collection(_)) || chilpa_mixtapes::on() }
}

/// What a new cover has to be made of.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Subject {
    pub title: String,
    /// Whose record it is, for their picture; empty for a playlist.
    pub artist: String,
    /// The pictures, on disk, each once.
    pub covers: Vec<String>,
    /// The recipe of the cover it shows, when it was made here.
    pub recipe: Option<Recipe>,
}

/// Keeps the cover drawn at `drawn` and what it is made of, before anything
/// shows it: the choice it takes the place of may be one of its pictures, and
/// that one goes with the choice when no recipe names it. Gives its path; the
/// error is what the listener reads.
pub fn keep_made(lib: &Library, folder: &Path, drawn: &Path, recipe: &Recipe) -> Result<String, String> {
    let files = crate::held();
    let path = crate::keep(drawn, folder)?;
    let written = chilpa_library::store::kept_files::keep_recipe(&files, lib, folder, &path, &recipe.written());
    drop(files);
    if written.is_err() {
        crate::let_go(lib, folder, &path);
        return Err(chilpa_i18n::t("the library could not be written"));
    }
    Ok(path)
}

/// Whether the picture was made here.
pub fn made_here(lib: &Library, path: &str) -> bool { lib.cover_recipe(path).ok().flatten().is_some() }

/// A record's own cover, one picked for it, and those of its discs.
pub fn record_pictures(lib: &Library, id: i64) -> Vec<String> {
    let own = lib.own_album_artwork(id).ok().flatten();
    let picked = lib.album_artwork(id).ok().flatten();
    let discs = lib.album_discs(id).unwrap_or_default();
    own.into_iter().chain(picked).chain(discs.into_iter().map(|disc| disc.artwork)).collect()
}

/// The recipe of a cover made here.
fn recipe_of(lib: &Library, path: &str) -> Option<Recipe> {
    lib.cover_recipe(path).ok().flatten().and_then(|recipe| Recipe::read(&recipe))
}

/// The pictures one of those found gives: itself, or the ones it was made of.
fn given_by(lib: &Library, path: &str) -> Vec<String> {
    if !made_here(lib, path) { return vec![path.to_string()]; }
    recipe_of(lib, path).map(|recipe| recipe.covers).unwrap_or_default()
}

/// The subject out of the pictures `found` and the one it shows, if one was
/// chosen. A cover made here is never offered, as it would be one inside
/// another: the pictures it was made of are.
pub fn subject(lib: &Library, title: String, artist: String, found: Vec<String>, shown: Option<&str>) -> Subject {
    let mut covers: Vec<String> = Vec::new();
    for path in found.iter().filter(|path| !path.is_empty()) {
        if covers.len() == OFFERED { break; }
        if covers.contains(path) { continue; }
        for path in given_by(lib, path) {
            if covers.len() < OFFERED && !covers.contains(&path) && Path::new(&path).is_file() { covers.push(path); }
        }
    }
    let recipe = shown.and_then(|path| recipe_of(lib, path));
    // What a recipe uses stays among them: a cover of the playlist past the
    // ones offered, or a record's artist, who is found on the web after this.
    if let Some(recipe) = &recipe {
        let given = std::cell::LazyCell::new(|| found.iter().flat_map(|path| given_by(lib, path)).collect::<HashSet<_>>());
        let theirs = |path: &String| !artist.is_empty() || recipe.added.contains(path) || given.contains(path);
        let more: Vec<String> = recipe.covers.iter().filter(|path| !covers.contains(path) && theirs(path) && Path::new(path).is_file()).cloned().collect();
        covers.extend(more);
    }
    let recipe = recipe.map(|recipe| reopened(recipe, &covers));
    Subject { title, artist, covers, recipe }
}

/// The palettes the pictures lend, each read through its small copy.
pub fn palettes(covers: &[String], small: impl Fn(&Path) -> Option<PathBuf>) -> Vec<Palette> {
    let read = |path: &String| Some(image::open(small(Path::new(path))?).ok()?.to_rgb8());
    chilpa_cover_maker::palettes(&covers.iter().filter_map(read).collect::<Vec<_>>())
}

/// Turns the drawing at `drawn` into the file that is kept: a photograph of
/// its size is a tenth as a JPEG.
pub fn finished(drawn: &Path) -> Option<PathBuf> {
    let picture = image::open(drawn).ok()?.to_rgb8();
    let done = drawn.with_extension("jpg");
    let written = std::fs::File::create(&done).map_err(image::ImageError::from).and_then(|file| {
        let mut file = std::io::BufWriter::new(file);
        picture.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 93))?;
        // Said here: dropped, a full disk would pass for a whole file.
        Ok(std::io::Write::flush(&mut file)?)
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&done);
        return None;
    }
    Some(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chilpa_cover_maker::{fallback, first};

    fn picture(dir: &Path, name: &str) -> String {
        let path = dir.join(name);
        image::RgbImage::from_pixel(4, 4, image::Rgb([90, 30, 200])).save(&path).unwrap();
        path.display().to_string()
    }

    #[test]
    fn a_picture_is_offered_once_and_never_one_that_is_gone_or_made_here() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::in_memory().unwrap();
        let (a, b, made) = (picture(dir.path(), "a.png"), picture(dir.path(), "b.png"), picture(dir.path(), "made.png"));
        lib.keep_cover_recipe(&made, &first("Mine", &[a.clone()], &fallback()).written()).unwrap();
        let found = vec![a.clone(), String::new(), b.clone(), a.clone(), made.clone(), "/not/there.png".into()];
        let subject = subject(&lib, "Mine".into(), String::new(), found, Some(&made));
        assert_eq!(subject.covers, [a.clone(), b]);
        assert_eq!(subject.recipe.unwrap().covers, [a]);
    }

    #[test]
    fn a_picture_the_listener_brought_is_there_when_the_cover_opens_again() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::in_memory().unwrap();
        let [a, mine, gone, made] = ["a.png", "mine.png", "gone.png", "made.png"].map(|name| picture(dir.path(), name));
        let mut recipe = chilpa_cover_maker::with_picture(first("List", &[a.clone(), gone.clone()], &fallback()), &mine);
        recipe.finish = chilpa_cover_maker::Finish::Mono;
        lib.keep_cover_recipe(&made, &recipe.written()).unwrap();
        let subject = subject(&lib, "List".into(), String::new(), vec![a.clone()], Some(&made));
        assert_eq!(subject.covers, [a.clone(), mine.clone()], "and not one of a record that left the playlist");
        assert_eq!(subject.recipe.unwrap().covers, [mine, a]);
    }

    #[test]
    fn one_made_here_gives_the_pictures_it_was_made_of() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::in_memory().unwrap();
        let [a, b, c, list] = ["a.png", "b.png", "c.png", "list.png"].map(|name| picture(dir.path(), name));
        lib.keep_cover_recipe(&list, &first("List", &[a.clone(), b.clone()], &fallback()).written()).unwrap();
        let found = vec![c.clone(), list, a.clone()];
        assert_eq!(subject(&lib, "Mix".into(), String::new(), found.clone(), None).covers, [c, a, b.clone()]);
        // One it uses, past the ones offered, is still its own.
        let mut many: Vec<String> = (0..OFFERED).map(|n| picture(dir.path(), &format!("{n}.png"))).collect();
        many.extend(found);
        lib.keep_cover_recipe("/made.jpg", &first("Mix", &[b.clone()], &fallback()).written()).unwrap();
        assert_eq!(subject(&lib, "Mix".into(), String::new(), many, Some("/made.jpg")).recipe.unwrap().covers, [b]);
    }

    #[test]
    fn a_portrait_a_record_s_cover_uses_is_offered_again_and_a_playlist_s_lost_cover_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::in_memory().unwrap();
        let (own, portrait) = (picture(dir.path(), "own.png"), picture(dir.path(), "band.png"));
        let recipe = first("Record", &[own.clone(), portrait.clone()], &fallback());
        lib.keep_cover_recipe("/made.jpg", &recipe.written()).unwrap();
        let record = subject(&lib, "Record".into(), "Band".into(), vec![own.clone()], Some("/made.jpg"));
        assert_eq!((record.covers, record.recipe), (vec![own.clone(), portrait], Some(recipe)));
        let list = subject(&lib, "List".into(), String::new(), vec![own.clone()], Some("/made.jpg"));
        assert_eq!((list.recipe.unwrap().covers, list.covers), (vec![own.clone()], vec![own]));
    }

    #[test]
    fn a_cover_past_the_ones_offered_stays_in_the_recipe_that_uses_it() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::in_memory().unwrap();
        let found: Vec<String> = (0..OFFERED + 5).map(|n| picture(dir.path(), &format!("{n}.png"))).collect();
        let last = found.last().unwrap().clone();
        lib.keep_cover_recipe("/made.jpg", &first("Long", &[last.clone()], &fallback()).written()).unwrap();
        let subject = subject(&lib, "Long".into(), String::new(), found, Some("/made.jpg"));
        assert_eq!((subject.recipe.unwrap().covers, subject.covers.len()), (vec![last], OFFERED + 1));
    }

    #[test]
    fn the_file_is_a_jpeg_as_large_as_the_drawing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(finished(&dir.path().join("missing.png")), None);
        let done = finished(Path::new(&picture(dir.path(), "drawn.png"))).unwrap();
        assert_eq!(done.extension().unwrap(), "jpg");
        assert_eq!(image::open(done).unwrap().width(), 4);
    }

    #[test]
    fn covers_that_cannot_be_read_still_have_palettes() {
        assert_eq!(palettes(&["/not/there.png".into()], |path| Some(path.to_path_buf())), fallback());
    }
}
