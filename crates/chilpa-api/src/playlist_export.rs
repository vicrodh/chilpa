//! A list of the library or of a source written to a playlist file. The
//! formats are `chilpa-playlist-files`'s; here a list's rows and their
//! ISRCs are read for it.

use std::collections::HashMap;
use std::path::Path;

pub use chilpa_playlist_files::name_is_unusual;
use chilpa_playlist_files::{format_of, json, m3u8, with_extension, write_whole, xspf, Format, Line};

use crate::TrackRow;

/// What writing a playlist left: how many tracks went in, how many had no
/// place in the format, and the reason it failed, empty when it did not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exported {
    pub written: usize,
    pub left_out: usize,
    pub error: String,
}

impl Exported {
    pub fn json(&self) -> String {
        serde_json::json!({"written": self.written, "left_out": self.left_out, "error": self.error}).to_string()
    }
}

/// What a playlist file says of a row.
fn line_of(row: &TrackRow) -> Line {
    Line {
        id: row.id,
        path: row.path.clone(),
        title: row.title.clone(),
        artist: row.artist.clone(),
        album: row.album.clone(),
        duration_ms: row.duration_ms,
    }
}

/// What the save dialog offers, as a label and its extensions. M3U8 and M3U
/// list files, so plain data and a source's playlist (`id` below 0), which
/// have none here, are offered JSON and XSPF alone.
fn export_filters(id: i64, plain: bool) -> Vec<(String, Vec<String>)> {
    let filter = |label: String, extension: &str| (label, vec![extension.to_string()]);
    let mut filters = Vec::new();
    if !plain && id > 0 {
        filters.push(filter(chilpa_i18n::t("M3U8 playlist"), "m3u8"));
        filters.push(filter(chilpa_i18n::t("M3U playlist"), "m3u"));
    }
    filters.push(filter(chilpa_i18n::t("JSON playlist"), "json"));
    filters.push(filter(chilpa_i18n::t("XSPF playlist"), "xspf"));
    filters
}

impl crate::Chilpa {
    /// A list's name, tracks and description: a playlist of the library
    /// (`id` above 0) or a source's playlist as its record shows it (below).
    fn list_to_export(&mut self, id: i64) -> Option<(String, String, Vec<TrackRow>)> {
        if id > 0 {
            let list = self.playlist(id)?;
            Some((list.name, list.description, self.playlist_rows(id)))
        } else {
            let page = self.cached_album_page(id)?;
            let rows = page.entries.into_iter().filter_map(|entry| match entry { crate::TrackEntry::Track(row) => Some(row), _ => None }).collect();
            Some((page.detail.album.title, String::new(), rows))
        }
    }

    /// The name the save dialog suggests for a list.
    pub fn export_file_name(&mut self, id: i64, plain: bool) -> String {
        let name = self.list_to_export(id).map(|(name, _, _)| name).filter(|name| !name.trim().is_empty()).unwrap_or_else(|| chilpa_i18n::t("Playlist"));
        format!("{name}.{}", if plain || id < 0 { "json" } else { "m3u8" })
    }

    /// The kinds of file the save dialog offers for a list.
    pub fn export_filters(&self, id: i64, plain: bool) -> Vec<(String, Vec<String>)> {
        export_filters(id, plain)
    }

    /// Writes a list to `path`: XSPF for a `.xspf` file, JSON for a `.json`
    /// one, and extended M3U in UTF-8 for a `.m3u`, a `.m3u8` or any other.
    /// Plain data leaves every file out and is never M3U; a source's
    /// playlist has no file here and goes out plain.
    pub fn export_list(&mut self, id: i64, path: &Path, plain: bool) -> Exported {
        let Some(list) = self.list_to_export(id) else {
            return Exported { error: chilpa_i18n::t("that list is gone"), ..Default::default() };
        };
        self.export_rows(list, path, plain || id < 0)
    }

    /// Writes a list's name, description and rows to `path`.
    pub(crate) fn export_rows(&mut self, list: (String, String, Vec<TrackRow>), path: &Path, plain: bool) -> Exported {
        write_rows(self.library(), list, path, plain)
    }
}

/// The same for whoever has the library in hand, on any thread.
pub(crate) fn write_rows(lib: Option<&chilpa_library::Library>, (name, description, rows): (String, String, Vec<TrackRow>), path: &Path, plain: bool) -> Exported {
    let path = with_extension(path, plain);
    let lines: Vec<Line> = rows.iter().map(line_of).collect();
    let (text, left_out) = match format_of(&path, plain) {
        Format::Xspf => (xspf(&name, &description, &lines, plain), 0),
        Format::Json => {
            let ids: Vec<i64> = rows.iter().map(|row| row.id).filter(|id| *id > 0).collect();
            let mut isrcs = HashMap::new();
            if let Some(lib) = lib {
                for chunk in ids.chunks(500) {
                    for (id, (isrc, _)) in lib.fingerprints_for(chunk).unwrap_or_default() {
                        if let Some(isrc) = isrc.filter(|isrc| !isrc.is_empty()) {
                            isrcs.insert(id, isrc);
                        }
                    }
                }
            }
            (json(&name, &description, &lines, &isrcs), 0)
        }
        Format::M3u | Format::M3u8 => m3u8(&name, &lines, path.parent().unwrap_or(Path::new("."))),
    };
    if left_out > 0 && left_out == rows.len() {
        return Exported { error: chilpa_i18n::t("None of these tracks is a file on this computer, so there is nothing to write. An XSPF or JSON file keeps them by name."), ..Default::default() };
    }
    match write_whole(&path, &text) {
        Ok(()) => Exported { written: rows.len() - left_out, left_out, error: String::new() },
        Err(error) => Exported { error: chilpa_i18n::t_args("the list could not be saved: {}", &[&error.to_string()]), ..Default::default() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_carries_what_the_row_says() {
        let mut row = crate::browse::file_row("/music/a/One.flac");
        (row.id, row.duration_ms) = (12, 61_400);
        (row.title, row.artist, row.album) = ("One".into(), "Band".into(), "Album".into());
        let line = Line { id: 12, path: "/music/a/One.flac".into(), title: "One".into(), artist: "Band".into(), album: "Album".into(), duration_ms: 61_400 };
        assert_eq!(line_of(&row), line);
    }

    #[test]
    fn the_save_dialog_offers_m3u_next_to_m3u8_only_for_a_list_with_files() {
        let extensions = |filters: Vec<(String, Vec<String>)>| filters.into_iter().map(|(_, extensions)| extensions.join(",")).collect::<Vec<_>>();
        assert_eq!(extensions(export_filters(21, false)), ["m3u8", "m3u", "json", "xspf"]);
        let labels: Vec<String> = export_filters(21, false).into_iter().map(|(label, _)| label).collect();
        assert_eq!(labels, ["M3U8 playlist", "M3U playlist", "JSON playlist", "XSPF playlist"].map(chilpa_i18n::t));
        assert_eq!(extensions(export_filters(21, true)), ["json", "xspf"], "plain data lists no files");
        assert_eq!(extensions(export_filters(-5, false)), ["json", "xspf"], "a source's playlist has no files here");
    }
}
