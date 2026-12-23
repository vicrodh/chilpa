//! A playlist written to a file another player reads, and what a name may
//! lose on its way to a source.
//!
//! M3U8 lists the tracks that are files on this computer; XSPF and JSON
//! also keep, by title, artist and album, the ones that are not (a server's,
//! a source's), so the importer can find them again elsewhere. The JSON is
//! the importer's own playlist: a name, a description and tracks with title,
//! artist, album, `duration_ms` and ISRC.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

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

/// The file a row plays from, when it is one on this computer: not a
/// server's, not a source's, not a track inside a disc image or a CUE sheet.
fn file_of(row: &TrackRow) -> Option<PathBuf> {
    let path = Path::new(&row.path);
    let file = path.is_absolute()
        && !chilpa_models::RemoteEntry::is_remote(&row.path)
        && !chilpa_models::inside::is_inside(&row.path);
    file.then(|| path.to_path_buf())
}

/// A file path as M3U writes it: relative to the list's folder when it is
/// inside it, so the list moves with the music.
fn relative(base: &Path, track: &Path) -> PathBuf {
    track.strip_prefix(base).map(Path::to_path_buf).unwrap_or_else(|_| track.to_path_buf())
}

/// The line a player shows for a track: "Artist - Title", or the title.
fn shown(row: &TrackRow) -> String {
    let line = if row.artist.is_empty() { row.title.clone() } else { format!("{} - {}", row.artist, row.title) };
    // A line break would start a line of its own and read as a path.
    line.replace(['\r', '\n'], " ")
}

/// An extended M3U8 list for the folder `base`, and how many rows it left
/// out for not being files here.
pub fn m3u8(name: &str, rows: &[TrackRow], base: &Path) -> (String, usize) {
    let mut text = String::from("#EXTM3U\n");
    if !name.is_empty() {
        let _ = writeln!(text, "#PLAYLIST:{}", name.replace(['\r', '\n'], " "));
    }
    let mut left_out = 0;
    for row in rows {
        let Some(file) = file_of(row) else {
            left_out += 1;
            continue;
        };
        let seconds = if row.duration_ms == 0 { -1 } else { ((row.duration_ms + 500) / 1000) as i64 };
        let _ = writeln!(text, "#EXTINF:{seconds},{}", shown(row));
        let _ = writeln!(text, "{}", relative(base, &file).display());
    }
    (text, left_out)
}

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // XML 1.0 has no place for most control characters.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// A file path as a `file://` URI, each byte outside the unreserved set
/// percent-encoded.
fn file_uri(path: &Path) -> String {
    let text = path.to_string_lossy();
    // C:\a\b is written /C:/a/b, the drive's colon kept as it is.
    #[cfg(windows)]
    let text = format!("/{}", text.trim_start_matches(r"\\?\").replace('\\', "/"));
    let mut uri = String::from("file://");
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) || (cfg!(windows) && byte == b':') {
            uri.push(byte as char);
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// An XSPF list: every row, with its file when it is one here and the list
/// is not plain data.
pub fn xspf(name: &str, description: &str, rows: &[TrackRow], plain: bool) -> String {
    let mut text = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<playlist version=\"1\" xmlns=\"http://xspf.org/ns/0/\">\n");
    if !name.is_empty() {
        let _ = writeln!(text, "  <title>{}</title>", escaped(name));
    }
    if !description.is_empty() {
        let _ = writeln!(text, "  <annotation>{}</annotation>", escaped(description));
    }
    text.push_str("  <trackList>\n");
    for row in rows {
        text.push_str("    <track>\n");
        if let Some(file) = file_of(row).filter(|_| !plain) {
            let _ = writeln!(text, "      <location>{}</location>", escaped(&file_uri(&file)));
        }
        for (tag, value) in [("title", &row.title), ("creator", &row.artist), ("album", &row.album)] {
            if !value.is_empty() {
                let _ = writeln!(text, "      <{tag}>{}</{tag}>", escaped(value));
            }
        }
        if row.duration_ms > 0 {
            let _ = writeln!(text, "      <duration>{}</duration>", row.duration_ms);
        }
        text.push_str("    </track>\n");
    }
    text.push_str("  </trackList>\n</playlist>\n");
    text
}

/// The playlist as the importer reads it back: every row, with the ISRC
/// the library knows for it.
pub fn json(name: &str, description: &str, rows: &[TrackRow], isrcs: &HashMap<i64, String>) -> String {
    let tracks: Vec<serde_json::Value> = rows.iter().map(|row| {
        let mut track = serde_json::json!({"title": row.title, "artist": row.artist});
        if !row.album.is_empty() {
            track["album"] = row.album.clone().into();
        }
        if row.duration_ms > 0 {
            track["duration_ms"] = row.duration_ms.into();
        }
        if let Some(isrc) = isrcs.get(&row.id) {
            track["isrc"] = isrc.clone().into();
        }
        track
    }).collect();
    let mut document = serde_json::json!({"name": name, "tracks": tracks});
    if !description.is_empty() {
        document["description"] = description.into();
    }
    serde_json::to_string_pretty(&document).unwrap_or_default() + "\n"
}

/// The format a file's extension names; M3U8 for any other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    M3u,
    M3u8,
    Xspf,
    Json,
}

/// Plain data has no files to list, so it is never M3U or M3U8.
fn format_of(path: &Path, plain: bool) -> Format {
    match path.extension().map(|ext| ext.to_ascii_lowercase()) {
        Some(ext) if ext == "xspf" => Format::Xspf,
        Some(ext) if ext == "json" => Format::Json,
        _ if plain => Format::Json,
        Some(ext) if ext == "m3u" => Format::M3u,
        _ => Format::M3u8,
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

/// The place with the format's extension when the name came without one.
fn with_extension(path: &Path, plain: bool) -> PathBuf {
    if path.extension().is_some() {
        return path.to_path_buf();
    }
    path.with_extension(if plain { "json" } else { "m3u8" })
}

/// Writes the text whole or not at all: a list cut in half by a full disk
/// would still open, short.
fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    let dir = path.parent().filter(|dir| !dir.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(text.as_bytes())?;
    file.persist(path).map(|_| ()).map_err(|error| error.error)
}

/// A character a source may refuse in a name: emoji, pictographs and the
/// symbol blocks (arrows, shapes, dingbats, technical and math signs), the
/// joiners and selectors emoji are built with, private-use characters and
/// controls. Letters, marks and punctuation of every script are ordinary.
fn unusual(c: char) -> bool {
    matches!(c as u32,
        0x0000..=0x001F | 0x007F..=0x009F
        | 0x200D | 0x20E3 | 0xFE00..=0xFE0F
        | 0x2190..=0x21FF | 0x2200..=0x22FF | 0x2300..=0x23FF | 0x2460..=0x24FF
        | 0x2500..=0x25FF | 0x2600..=0x27BF | 0x2900..=0x297F | 0x2B00..=0x2BFF
        | 0xE000..=0xF8FF | 0x1F000..=0x1FAFF | 0xE0000..=0xE007F | 0xF0000..=0x10FFFF)
}

/// Whether a name carries a character a source may refuse, so that the
/// name field says it may be cut short there.
pub fn name_is_unusual(name: &str) -> bool {
    name.chars().any(unusual)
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
    pub(crate) fn export_rows(&mut self, (name, description, rows): (String, String, Vec<TrackRow>), path: &Path, plain: bool) -> Exported {
        let path = with_extension(path, plain);
        let (text, left_out) = match format_of(&path, plain) {
            Format::Xspf => (xspf(&name, &description, &rows, plain), 0),
            Format::Json => {
                let ids: Vec<i64> = rows.iter().map(|row| row.id).filter(|id| *id > 0).collect();
                let mut isrcs = HashMap::new();
                if let Some(lib) = self.library() {
                    for chunk in ids.chunks(500) {
                        for (id, (isrc, _)) in lib.fingerprints_for(chunk).unwrap_or_default() {
                            if let Some(isrc) = isrc.filter(|isrc| !isrc.is_empty()) {
                                isrcs.insert(id, isrc);
                            }
                        }
                    }
                }
                (json(&name, &description, &rows, &isrcs), 0)
            }
            Format::M3u | Format::M3u8 => m3u8(&name, &rows, path.parent().unwrap_or(Path::new("."))),
        };
        match write_whole(&path, &text) {
            Ok(()) => Exported { written: rows.len() - left_out, left_out, error: String::new() },
            Err(error) => Exported { error: chilpa_i18n::t_args("the list could not be saved: {}", &[&error.to_string()]), ..Default::default() },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where an absolute path starts here, and how its address starts.
    const ROOT: &str = if cfg!(windows) { "C:" } else { "" };
    const URI_ROOT: &str = if cfg!(windows) { "file:///C:" } else { "file://" };

    fn row(path: &str, title: &str, artist: &str, duration_ms: u64) -> TrackRow {
        let mut row = crate::browse::file_row(path);
        row.title = title.into();
        row.artist = artist.into();
        row.album = "Album & Co".into();
        row.duration_ms = duration_ms;
        row
    }

    #[test]
    fn m3u8_writes_files_relative_to_its_folder_and_leaves_out_the_rest() {
        let rows = [
            row(&format!("{ROOT}/music/a/One.flac"), "One", "Band", 61_400),
            row("remote:plugin/source/7", "Streamed", "Band", 200_000),
            row(&format!("{ROOT}/elsewhere/Two.flac"), "Two", "", 0),
        ];
        let (text, left_out) = m3u8("Mix\nnew", &rows, Path::new(&format!("{ROOT}/music")));
        assert_eq!(left_out, 1);
        assert_eq!(text, format!("#EXTM3U\n#PLAYLIST:Mix new\n#EXTINF:61,Band - One\na/One.flac\n#EXTINF:-1,Two\n{ROOT}/elsewhere/Two.flac\n"));
    }

    #[test]
    fn xspf_keeps_every_track_escaped_with_its_file_when_it_has_one() {
        let rows = [row(&format!("{ROOT}/music/a b/Ünö.flac"), "<One>", "Band", 61_400), row("remote:plugin/source/7", "Streamed", "Band & Co", 0)];
        let text = xspf("Mix 🎸", "for \"now\"", &rows, false);
        assert!(text.contains("<title>Mix 🎸</title>"), "{text}");
        assert!(text.contains("<annotation>for &quot;now&quot;</annotation>"), "{text}");
        assert!(text.contains(&format!("<location>{URI_ROOT}/music/a%20b/%C3%9Cn%C3%B6.flac</location>")), "{text}");
        assert!(text.contains("<title>&lt;One&gt;</title>"), "{text}");
        assert!(text.contains("<creator>Band &amp; Co</creator>"), "{text}");
        assert_eq!(text.matches("<track>").count(), 2);
        assert_eq!(text.matches("<location>").count(), 1, "the streamed track has no file");
        assert_eq!(text.matches("<duration>").count(), 1, "an unknown length is not written");
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_path_goes_out_as_a_file_address() {
        assert_eq!(file_uri(Path::new(r"C:\music\a b.flac")), "file:///C:/music/a%20b.flac");
        assert_eq!(file_uri(Path::new(r"\\?\D:\x.flac")), "file:///D:/x.flac");
    }

    #[test]
    fn a_name_with_emoji_or_symbols_is_unusual_and_any_script_s_words_are_not() {
        for name in ["Road trip", "Zoë’s «best» – vol. 2", "日本の「歌」、夏", "Nr. 5 (live) & more!", "Ñandú’s mix…", "हिन्दी गाने", "Песни №1", "Ελληνικά"] {
            assert!(!name_is_unusual(name), "{name}");
        }
        for name in ["Road trip 🚗", "Love ♥", "★ Favourites", "Chill ✌️", "Up ↑"] {
            assert!(name_is_unusual(name), "{name}");
        }
    }

    #[test]
    fn the_format_follows_the_file_s_extension() {
        assert_eq!(format_of(Path::new("/tmp/list.XSPF"), false), Format::Xspf);
        assert_eq!(format_of(Path::new("/tmp/list.json"), false), Format::Json);
        assert_eq!(format_of(Path::new("/tmp/list.m3u8"), false), Format::M3u8);
        assert_eq!(format_of(Path::new("/tmp/list.m3u8"), true), Format::Json, "plain data has no files for an M3U8");
        assert_eq!(with_extension(Path::new("/tmp/list"), false), Path::new("/tmp/list.m3u8"));
        assert_eq!(with_extension(Path::new("/tmp/list"), true), Path::new("/tmp/list.json"));
        assert_eq!(with_extension(Path::new("/tmp/list.xspf"), true), Path::new("/tmp/list.xspf"));
    }

    #[test]
    fn m3u_maps_explicitly_and_writes_utf8_extended_m3u() {
        assert_eq!(format_of(Path::new("/tmp/list.m3u"), false), Format::M3u);
        assert_eq!(format_of(Path::new("/tmp/list.M3U"), false), Format::M3u);
        assert_eq!(format_of(Path::new("/tmp/list.m3u"), true), Format::Json, "plain data has no files for an M3U");
        assert_eq!(with_extension(Path::new("/tmp/list.m3u"), false), Path::new("/tmp/list.m3u"));

        let rows = [row(&format!("{ROOT}/music/Ünö.flac"), "Café", "Zoë", 61_400)];
        let (text, left_out) = m3u8("Mix — café", &rows, Path::new(&format!("{ROOT}/music")));
        assert_eq!(left_out, 0);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mix.m3u");
        write_whole(&path, &text).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), "#EXTM3U\n#PLAYLIST:Mix — café\n#EXTINF:61,Zoë - Café\nÜnö.flac\n".as_bytes());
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

    #[test]
    fn plain_data_names_every_track_and_no_file() {
        let rows = [row("/music/a/One.flac", "One", "Band", 61_400), row("remote:plugin/source/7", "Streamed", "Band", 0)];
        let text = xspf("Mix", "", &rows, true);
        assert_eq!(text.matches("<track>").count(), 2);
        assert!(!text.contains("<location>"), "{text}");
    }

    #[test]
    fn json_is_the_importer_s_playlist_with_every_track_and_its_isrc() {
        let mut one = row("/music/a/One.flac", "One", "Band", 61_400);
        one.id = 12;
        let rows = [one, row("remote:plugin/source/7", "Streamed \"live\"", "Band", 0)];
        let isrcs = HashMap::from([(12, "USRC17607839".to_string())]);
        let text = json("Mix 🎸", "", &rows, &isrcs);
        let document: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(document["name"], "Mix 🎸");
        assert!(document.get("description").is_none(), "an empty description is left out");
        let tracks = document["tracks"].as_array().unwrap();
        assert_eq!(tracks.len(), 2, "a track that is no file here is kept by name");
        assert_eq!(tracks[0], serde_json::json!({"title": "One", "artist": "Band", "album": "Album & Co", "duration_ms": 61_400, "isrc": "USRC17607839"}));
        assert_eq!(tracks[1], serde_json::json!({"title": "Streamed \"live\"", "artist": "Band", "album": "Album & Co"}));
    }

    #[test]
    fn a_list_is_written_whole_where_it_was_asked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mix.m3u8");
        write_whole(&path, "#EXTM3U\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "#EXTM3U\n");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "no temporary file is left");
    }
}
