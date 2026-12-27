//! What "Open folder" plays: the audio files under a folder, in order.

/// A folder's audio files, its subfolders' included, in order.
///
/// It used to stop at the folder, as if going deeper were only the
/// library's job, and "Open folder" on a box set -- a disc a subfolder --
/// said there was nothing to play. Numbers in names are compared as
/// numbers, so disc 10 comes after disc 9 and not after disc 1. A folder is
/// visited once, however many links lead back to it.
pub fn audio_files_in(folder: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    let mut visited = std::collections::HashSet::new();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(dir) = pending.pop() {
        if !visited.insert(std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone())) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for path in entries.flatten().map(|e| e.path()) {
            if path.is_dir() {
                pending.push(path);
            } else if is_audio(&path) || is_cue_sheet(&path) {
                files.push(path);
            }
        }
    }
    let mut files = with_sheets(files);
    files.sort_by(|a, b| in_natural_order(a, b));
    files
}

/// A CUE sheet on disk.
pub(crate) fn is_cue_sheet(path: &std::path::Path) -> bool {
    chilpa_core::cue_tracks::is_sheet(path) && path.is_file()
}

/// The files of a folder as they play: a CUE sheet that cuts an audio file
/// stands for its tracks, and the audio it cuts is not listed beside them
/// (a link or a `..` in the sheet cannot dodge that: compared canonical).
/// A sheet that cuts nothing is not music and leaves the list.
pub(crate) fn with_sheets(files: Vec<std::path::PathBuf>) -> Vec<std::path::PathBuf> {
    use chilpa_library::scan::Containers;
    let canonical = |path: &std::path::Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut held: Vec<(std::path::PathBuf, std::collections::BTreeSet<String>)> = Vec::new();
    for sheet in files.iter().filter(|file| chilpa_core::cue_tracks::is_sheet(file)) {
        // A sheet that cuts nothing holds nothing, as in the scan: it does not
        // win the audio over a longer-named sheet that does cut it.
        let said = match chilpa_core::track_containers::TrackContainers.contents(sheet) {
            chilpa_library::scan::Contents::Nothing => Vec::new(),
            _ => chilpa_core::track_containers::TrackContainers.claims(sheet).unwrap_or_default(),
        };
        held.push((sheet.clone(), said.iter().map(|file| canonical(file).display().to_string()).collect()));
    }
    // Two sheets for one audio file list the album once, as the scan does.
    let ignored = chilpa_library::scan_claims::ignored_containers(&held);
    let cutting: std::collections::HashSet<_> = held.iter().filter(|(sheet, files)| !files.is_empty() && !ignored.contains(sheet)).map(|(sheet, _)| sheet.clone()).collect();
    let claimed: std::collections::HashSet<String> = held.iter().filter(|(sheet, _)| cutting.contains(sheet)).flat_map(|(_, files)| files.iter().cloned()).collect();
    files
        .into_iter()
        .filter(|file| if chilpa_core::cue_tracks::is_sheet(file) { cutting.contains(file) } else { claimed.is_empty() || !claimed.contains(&canonical(file).display().to_string()) })
        .collect()
}

/// A file Chilpa knows how to open: what the library scans, or a disc image.
pub(crate) fn is_audio(path: &std::path::Path) -> bool {
    path.is_file() && (chilpa_library::scan_walk::is_audio(path) || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("iso")))
}

/// Two paths compared name by name in the natural order, "Disc 2" before
/// "Disc 10" and case ignored; two names that differ only in case keep a
/// fixed order.
fn in_natural_order(a: &std::path::Path, b: &std::path::Path) -> std::cmp::Ordering {
    let names = |p: &std::path::Path| -> Vec<String> {
        p.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect()
    };
    let (names_a, names_b) = (names(a), names(b));
    for (x, y) in names_a.iter().zip(names_b.iter()) {
        let order = chilpa_collate::natural(x, y).then_with(|| x.cmp(y));
        if order != std::cmp::Ordering::Equal {
            return order;
        }
    }
    names_a.len().cmp(&names_b.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_yields_audio_files_only_and_in_order() {
        let mut dir = std::env::temp_dir();
        dir.push("chilpa-api-folder");
        let _ = std::fs::create_dir_all(&dir);
        for name in ["b.flac", "a.wav", "notes.txt", "c.MP3", "d.AAC"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let found: Vec<String> = audio_files_in(&dir)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(found, vec!["a.wav", "b.flac", "c.MP3", "d.AAC"], "without the .txt and in order");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_video_cover_is_not_played_with_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let of = |name: &[u8], body: &[u8]| [&(body.len() as u32 + 8).to_be_bytes(), name, body].concat();
        let film = |kind: &[u8]| of(b"moov", &of(b"trak", &of(b"mdia", &of(b"hdlr", &[&[0; 8], kind, &[0; 12]].concat()))));
        std::fs::write(dir.path().join("cover.mp4"), film(b"vide")).unwrap();
        std::fs::write(dir.path().join("album.mp4"), film(b"soun")).unwrap();
        assert_eq!(audio_files_in(dir.path()), [dir.path().join("album.mp4")]);
    }

    #[test]
    fn files_list_in_natural_order_whatever_their_case() {
        let mut dir = std::env::temp_dir();
        dir.push("chilpa-api-folder-natural");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        for name in ["C.flac", "b.flac", "a10.flac", "a9.flac"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let found: Vec<String> = audio_files_in(&dir)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(found, vec!["a9.flac", "a10.flac", "b.flac", "C.flac"], "numbers by value, case ignored");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn two_sheets_for_one_audio_file_list_the_album_once() {
        let dir = tempfile::tempdir().unwrap();
        let rate = 8_000u32;
        let frames = rate * 3;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + frames * 2).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(rate.to_le_bytes());
        wav.extend((rate * 2).to_le_bytes());
        wav.extend(2u16.to_le_bytes());
        wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend((frames * 2).to_le_bytes());
        wav.extend(vec![0u8; (frames * 2) as usize]);
        std::fs::write(dir.path().join("album.wav"), wav).unwrap();
        let sheet = "FILE \"album.wav\" WAVE\n TRACK 01 AUDIO\n  INDEX 01 00:00:00\n TRACK 02 AUDIO\n  INDEX 01 00:01:00\n";
        std::fs::write(dir.path().join("album.cue"), sheet).unwrap();
        std::fs::write(dir.path().join("album (UTF-8).cue"), sheet).unwrap();
        let found: Vec<String> = audio_files_in(dir.path()).iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(found, vec!["album.cue"], "one sheet stands for the album and the audio is not listed");
        let queued = chilpa_core::track_containers::expand(&audio_files_in(dir.path()));
        assert_eq!(queued.len(), 2, "two tracks, not four");
    }

    #[test]
    fn a_sheet_that_cuts_nothing_does_not_win_the_audio_from_one_that_does() {
        let dir = tempfile::tempdir().unwrap();
        let rate = 8_000u32;
        let frames = rate * 3;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + frames * 2).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(rate.to_le_bytes());
        wav.extend((rate * 2).to_le_bytes());
        wav.extend(2u16.to_le_bytes());
        wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend((frames * 2).to_le_bytes());
        wav.extend(vec![0u8; (frames * 2) as usize]);
        std::fs::write(dir.path().join("album.wav"), wav).unwrap();
        // The shorter name starts every track after the end of the audio.
        let past = "FILE \"album.wav\" WAVE\n TRACK 01 AUDIO\n  INDEX 01 50:00:00\n";
        let good = "FILE \"album.wav\" WAVE\n TRACK 01 AUDIO\n  INDEX 01 00:00:00\n TRACK 02 AUDIO\n  INDEX 01 00:01:00\n";
        std::fs::write(dir.path().join("a.cue"), past).unwrap();
        std::fs::write(dir.path().join("album (UTF-8).cue"), good).unwrap();
        let found: Vec<String> = audio_files_in(dir.path()).iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(found, vec!["album (UTF-8).cue"], "the sheet that cuts the audio stands for it");
    }

    #[test]
    fn the_rows_of_a_sheet_say_the_format_of_the_audio_it_cuts() {
        let dir = tempfile::tempdir().unwrap();
        let rate = 8_000u32;
        let frames = rate * 3;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + frames * 2).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(rate.to_le_bytes());
        wav.extend((rate * 2).to_le_bytes());
        wav.extend(2u16.to_le_bytes());
        wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend((frames * 2).to_le_bytes());
        wav.extend(vec![0u8; (frames * 2) as usize]);
        std::fs::write(dir.path().join("album.wav"), wav).unwrap();
        let sheet = dir.path().join("album.cue");
        std::fs::write(&sheet, "FILE \"album.wav\" WAVE\n TRACK 01 AUDIO\n  INDEX 01 00:00:00\n TRACK 02 AUDIO\n  INDEX 01 00:01:00\n").unwrap();
        let rows = image_rows(&sheet);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.quality.format == "WAV"), "{:?}", rows.iter().map(|r| r.quality.format.clone()).collect::<Vec<_>>());
    }

    #[test]
    fn a_box_set_folder_yields_every_disc_in_order() {
        // "Open folder" on a box set -- a disc a subfolder -- found nothing to
        // play. Disc 10 goes after disc 9, not after disc 1.
        let dir = std::env::temp_dir().join("chilpa-api-box-set");
        let _ = std::fs::remove_dir_all(&dir);
        for disc in ["Disc 10", "Disc 2", "Disc 1"] {
            std::fs::create_dir_all(dir.join(disc)).unwrap();
            for track in ["02.flac", "01.flac"] {
                std::fs::write(dir.join(disc).join(track), b"x").unwrap();
            }
        }
        std::fs::write(dir.join("cover.jpg"), b"x").unwrap();
        // A link back to the box does not send the listing round in circles.
        #[cfg(unix)]
        std::os::unix::fs::symlink(&dir, dir.join("Disc 2").join("back")).unwrap();
        let found: Vec<String> = audio_files_in(&dir)
            .iter()
            .map(|p| p.strip_prefix(&dir).unwrap().display().to_string())
            .collect();
        assert_eq!(
            found,
            [
                "Disc 1/01.flac",
                "Disc 1/02.flac",
                "Disc 2/01.flac",
                "Disc 2/02.flac",
                "Disc 10/01.flac",
                "Disc 10/02.flac"
            ]
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A folder outside the library, read from the disk as it is: its
/// subfolders, by name, and the audio files that sit in it. Nothing goes into
/// the library; this is for opening a folder, not for adding one.
pub(crate) fn disk_folder(dir: &std::path::Path) -> crate::FolderView {
    let mut folders = Vec::new();
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            // Hidden folders are the system's, not the music's.
            if !name.starts_with('.') {
                folders.push(crate::FolderItem {
                    name,
                    path: path.display().to_string(),
                    ..crate::FolderItem::default()
                });
            }
        } else if is_audio(&path) || is_cue_sheet(&path) {
            files.push(path);
        }
    }
    let mut files = with_sheets(files);
    folders.sort_by(|a, b| in_natural_order(std::path::Path::new(&a.name), std::path::Path::new(&b.name)));
    files.sort_by(|a, b| in_natural_order(a, b));
    let tracks: Vec<crate::TrackRow> = files.iter().flat_map(|path| {
        if chilpa_core::sacd_tracks::is_image(path) || chilpa_core::cue_tracks::is_sheet(path) {
            image_rows(path)
        } else {
            vec![crate::browse::file_row(&path.display().to_string())]
        }
    }).collect();
    let total = tracks.len();
    crate::FolderView { folders, tracks, in_library: false, total }
}

/// Read an image or a CUE sheet once for the whole list, including metadata
/// and playable addresses. A virtual track is available when its file can be
/// read.
pub(crate) fn image_rows(path: &std::path::Path) -> Vec<crate::TrackRow> {
    chilpa_core::track_containers::track_containers().tracks(path).unwrap_or_default().into_iter().map(|track| {
        let info = track.info;
        let (codec, own) = (track.codec, track.path.clone());
        crate::TrackRow {
            id: 0, path: track.path, title: info.tags.title.clone().unwrap_or_default(),
            artist: info.tags.artist_line(), album: info.tags.album.clone().unwrap_or_default(),
            album_id: 0, disc: info.tags.disc_number.unwrap_or(0),
            number: info.tags.track_number.unwrap_or(0), position: String::new(), duration_ms: info.duration.as_millis() as u64,
            plays: 0, artwork_path: String::new(), available: true, composer: String::new(),
            disc_subtitle: info.tags.disc_subtitle.unwrap_or_default(), work: info.tags.work.unwrap_or_default(),
            section: info.tags.section.unwrap_or_default(), root_work_id: 0,
            composer_target: String::new(),
            groups: None,
            ai_generated: None,
            explicit: info.tags.explicit,
            credits: None,
            bit_depth: info.bit_depth,
            quality: match &codec {
                Some(codec) => crate::Quality::of_track(&own, Some(codec), info.bit_depth, info.sample_rate_hz),
                None => crate::Quality::of_file(&path.to_string_lossy(), info.bit_depth, info.sample_rate_hz),
            },
        }
    }).collect()
}
