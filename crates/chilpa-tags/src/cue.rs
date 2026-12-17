//! CUE sheets: one audio file described as a list of tracks.
//!
//! Ported from QBZ's `qbz-library/src/cue_parser.rs`, the parser the app was
//! first built on, with the same reading of the format: FILE, TRACK, TITLE,
//! PERFORMER, INDEX 01 as the start of a track, and a sheet with several FILE
//! directives is a description of files that are already split (QBZ's
//! `is_single_file_image`). What differs is the arithmetic. QBZ kept starts as
//! `f64` seconds; here every position is a frame count of the audio file,
//! computed with integers, so two neighbouring tracks share one boundary
//! sample exactly.
//!
//! Beyond QBZ: SONGWRITER, `REM GENRE`, `REM DATE` and `REM DISCNUMBER`,
//! INDEX 00 (the gap before a track stays with the track before it, as it does on a disc
//! player), unquoted file names, UTF-16 sheets and a size bound.

use std::path::Path;

/// A CUE sheet larger than this is not read. Real ones are a few kilobytes.
pub const MAX_BYTES: u64 = 1024 * 1024;

/// Sheets name at most 99 tracks; more than this many is not a sheet.
const MAX_TRACKS: usize = 999;

/// CUE frames per second.
const FRAMES_PER_SECOND: u64 = 75;

#[derive(Debug)]
pub enum CueError {
    /// The sheet is larger than [`MAX_BYTES`].
    TooLarge,
    Open(std::io::Error),
    /// It is not a sheet of audio tracks.
    Malformed(String),
    /// A sheet that names its file and lists no audio track: it reads, and
    /// there is nothing to cut.
    NoTracks,
}

impl std::fmt::Display for CueError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CueError::TooLarge => write!(f, "{}", chilpa_i18n::t("the CUE sheet is too large")),
            CueError::Open(e) => write!(f, "{}", chilpa_i18n::t_args("could not open: {}", &[&e.to_string()])),
            CueError::NoTracks => write!(f, "{}", chilpa_i18n::t_args("the CUE sheet could not be read: {}", &[&chilpa_i18n::t("no audio tracks")])),
            CueError::Malformed(s) => write!(f, "{}", chilpa_i18n::t_args("the CUE sheet could not be read: {}", &[s])),
        }
    }
}

/// A position on a CUE sheet: minutes, seconds and 1/75 s frames.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CueTime {
    pub minutes: u32,
    pub seconds: u32,
    pub frames: u32,
}

impl CueTime {
    /// Reads "MM:SS:FF". Seconds below 60 and frames below 75, or nothing.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split(':');
        let (minutes, seconds, frames) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() || [minutes, seconds, frames].iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
        let time = CueTime { minutes: minutes.parse().ok()?, seconds: seconds.parse().ok()?, frames: frames.parse().ok()? };
        (time.seconds < 60 && u64::from(time.frames) < FRAMES_PER_SECOND).then_some(time)
    }

    /// The frame of an audio file at `rate_hz` this time stands for:
    /// `(mm*60+ss)*rate + ff*rate/75`, in integers. Exact whenever 75
    /// divides the rate (44.1k, 48k, 88.2k, 96k, 176.4k, 192k); where it does
    /// not, the fraction is cut, the same way for every boundary.
    pub fn to_frames(self, rate_hz: u32) -> u64 {
        let rate = u64::from(rate_hz);
        (u64::from(self.minutes) * 60 + u64::from(self.seconds)) * rate + u64::from(self.frames) * rate / FRAMES_PER_SECOND
    }
}

/// One track of a sheet.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CueTrack {
    pub number: u16,
    /// Which of [`CueSheet::files`] the track is in.
    pub file: usize,
    pub title: Option<String>,
    pub performer: Option<String>,
    pub songwriter: Option<String>,
    pub index_zero: Option<CueTime>,
    /// Where the track starts.
    pub start: CueTime,
}

/// A parsed sheet.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct CueSheet {
    /// The distinct names in FILE directives, as written.
    pub files: Vec<String>,
    pub title: Option<String>,
    pub performer: Option<String>,
    pub songwriter: Option<String>,
    pub genre: Option<String>,
    pub date: Option<String>,
    pub disc_number: Option<u16>,
    pub tracks: Vec<CueTrack>,
}

/// The part of an audio file a track is, in frames of that file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Span {
    pub number: u16,
    pub start: u64,
    /// Where it ends: where the next track starts, or the end of the file
    /// for the last one. `None` when the file's length is not known.
    pub end: Option<u64>,
}

impl CueSheet {
    /// The one audio file every track is in. A sheet that names several is
    /// metadata for files that are already split, not an image to cut.
    pub fn single_file(&self) -> Option<&str> {
        match self.files.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }

    /// The tracks as frame ranges of an audio file at `rate_hz` with
    /// `total` frames. A track starts at INDEX 01 and ends where the next
    /// one starts, so the gap before a track (INDEX 00) belongs to the track before it, as
    /// a disc player plays it; the last ends at `total`. Tracks that would
    /// be empty or start past the end are left out.
    pub fn spans(&self, rate_hz: u32, total: Option<u64>) -> Vec<Span> {
        let mut spans = Vec::with_capacity(self.tracks.len());
        for (i, track) in self.tracks.iter().enumerate() {
            let start = track.start.to_frames(rate_hz);
            let next = self.tracks.get(i + 1).map(|next| next.start.to_frames(rate_hz));
            let end = match (next, total) {
                (Some(next), Some(total)) => Some(next.min(total)),
                (Some(next), None) => Some(next),
                (None, total) => total,
            };
            if end.is_some_and(|end| end <= start) {
                continue;
            }
            spans.push(Span { number: track.number, start, end });
        }
        spans
    }
}

/// Reads a sheet from a file, refusing one over [`MAX_BYTES`].
pub fn read(path: &Path) -> Result<CueSheet, CueError> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(CueError::Open)?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(CueError::Open)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(CueError::TooLarge);
    }
    parse(&bytes)
}

/// The text of a sheet: its own byte-order mark, else UTF-8, else
/// Windows-1252, which is what the tools that wrote the old sheets used.
fn decode(bytes: &[u8]) -> String {
    if let Some((encoding, _)) = encoding_rs::Encoding::for_bom(bytes) {
        return encoding.decode_with_bom_removal(bytes).0.into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => encoding_rs::WINDOWS_1252.decode_without_bom_handling(bytes).0.into_owned(),
    }
}

/// A value that may be in quotes: `"a b"`, or the bare rest of the line.
fn unquoted(rest: &str) -> Option<String> {
    let rest = rest.trim();
    let inner = match rest.strip_prefix('"') {
        // The last quote closes it: a title can hold quotes of its own.
        Some(tail) => tail.rfind('"').map_or(tail, |end| &tail[..end]),
        None => rest,
    };
    let inner = inner.trim();
    (!inner.is_empty()).then(|| inner.to_owned())
}

/// The file name of a FILE line: quoted up to the next quote, or what comes
/// before the type word.
fn file_name(rest: &str) -> Option<String> {
    let rest = rest.trim();
    let name = match rest.strip_prefix('"') {
        Some(tail) => &tail[..tail.find('"')?],
        None => rest.rsplit_once(char::is_whitespace).map_or(rest, |(name, _type)| name),
    };
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Parses a sheet. Only audio tracks that have an INDEX 01 are kept.
pub fn parse(bytes: &[u8]) -> Result<CueSheet, CueError> {
    let text = decode(bytes);
    let mut sheet = CueSheet::default();
    // The track being read, and whether it is audio.
    let mut open: Option<(CueTrack, bool, bool)> = None;
    let mut current_file: Option<usize> = None;
    let finish = |open: &mut Option<(CueTrack, bool, bool)>, tracks: &mut Vec<CueTrack>| {
        if let Some((track, audio, started)) = open.take() {
            // A number that came before is kept; the second one is a mistake
            // that would give two tracks one path.
            if audio && started && !tracks.iter().any(|kept| kept.number == track.number) {
                tracks.push(track);
            }
        }
    };
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        match word.to_ascii_uppercase().as_str() {
            "FILE" => {
                // A FILE ends the track before it: its indexes are above.
                finish(&mut open, &mut sheet.tracks);
                let Some(name) = file_name(rest) else { continue };
                let at = match sheet.files.iter().position(|f| *f == name) {
                    Some(at) => at,
                    None => {
                        sheet.files.push(name);
                        sheet.files.len() - 1
                    }
                };
                current_file = Some(at);
            }
            "TRACK" => {
                finish(&mut open, &mut sheet.tracks);
                if sheet.tracks.len() >= MAX_TRACKS {
                    return Err(CueError::Malformed(chilpa_i18n::t("too many tracks")));
                }
                let mut words = rest.split_whitespace();
                let number = words.next().and_then(|n| n.parse::<u16>().ok());
                let words_ok = number.is_some();
                let audio = words.next().is_some_and(|kind| kind.eq_ignore_ascii_case("AUDIO"));
                // A TRACK that cannot be used (no number, or before any FILE) is
                // still a track: what follows it is its own and never the
                // album's.
                let (number, file) = (number.unwrap_or(0), current_file.unwrap_or(0));
                let usable = words_ok && current_file.is_some();
                open = Some((
                    CueTrack { number, file, title: None, performer: None, songwriter: None, index_zero: None, start: CueTime { minutes: 0, seconds: 0, frames: 0 } },
                    audio && usable,
                    false,
                ));
            }
            "TITLE" | "PERFORMER" | "SONGWRITER" => {
                let value = unquoted(rest);
                match (&mut open, word.to_ascii_uppercase().as_str()) {
                    (Some((track, ..)), "TITLE") => track.title = value,
                    (Some((track, ..)), "PERFORMER") => track.performer = value,
                    (Some((track, ..)), _) => track.songwriter = value,
                    (None, "TITLE") => sheet.title = value,
                    (None, "PERFORMER") => sheet.performer = value,
                    (None, _) => sheet.songwriter = value,
                }
            }
            "INDEX" => {
                let Some((track, _, started)) = &mut open else { continue };
                let mut words = rest.split_whitespace();
                let (Some(number), Some(time)) = (words.next(), words.next()) else { continue };
                let Some(time) = CueTime::parse(time) else { continue };
                match number.parse::<u8>() {
                    Ok(0) => track.index_zero = Some(time),
                    Ok(1) => {
                        track.start = time;
                        *started = true;
                    }
                    _ => {}
                }
            }
            "REM" if open.is_none() => {
                let (key, value) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                let value = unquoted(value);
                match key.to_ascii_uppercase().as_str() {
                    "GENRE" => sheet.genre = value,
                    "DATE" => sheet.date = value,
                    "DISCNUMBER" => sheet.disc_number = value.and_then(|v| v.parse().ok()),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    finish(&mut open, &mut sheet.tracks);
    if sheet.files.is_empty() {
        return Err(CueError::Malformed(chilpa_i18n::t("no FILE directive")));
    }
    if sheet.tracks.is_empty() {
        return Err(CueError::NoTracks);
    }
    // A track is taken from where its INDEX 01 is; a sheet that goes back in
    // time inside one file is not one an image can be cut by.
    for pair in sheet.tracks.windows(2) {
        if pair[0].file == pair[1].file && pair[1].start.to_frames(FRAMES_PER_SECOND as u32) < pair[0].start.to_frames(FRAMES_PER_SECOND as u32) {
            return Err(CueError::Malformed(chilpa_i18n::t("tracks out of order")));
        }
    }
    Ok(sheet)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str = "REM GENRE Jazz\nREM DATE 1959\nREM DISCNUMBER 2\nPERFORMER \"Miles Davis\"\nTITLE \"Kind of Blue\"\nFILE \"Kind of Blue.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"So What\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"Freddie Freeloader\"\n    PERFORMER \"Miles Davis Sextet\"\n    SONGWRITER \"M. Davis\"\n    INDEX 00 09:01:50\n    INDEX 01 09:03:00\n";

    #[test]
    fn a_sheet_gives_its_album_and_tracks() {
        let sheet = parse(SHEET.as_bytes()).unwrap();
        assert_eq!(sheet.files, ["Kind of Blue.flac"]);
        assert_eq!(sheet.single_file(), Some("Kind of Blue.flac"));
        assert_eq!((sheet.title.as_deref(), sheet.performer.as_deref()), (Some("Kind of Blue"), Some("Miles Davis")));
        assert_eq!((sheet.genre.as_deref(), sheet.date.as_deref(), sheet.disc_number), (Some("Jazz"), Some("1959"), Some(2)));
        assert_eq!(sheet.tracks.len(), 2);
        let second = &sheet.tracks[1];
        assert_eq!((second.number, second.title.as_deref(), second.performer.as_deref(), second.songwriter.as_deref()),
            (2, Some("Freddie Freeloader"), Some("Miles Davis Sextet"), Some("M. Davis")));
        assert_eq!(second.index_zero, Some(CueTime { minutes: 9, seconds: 1, frames: 50 }));
        assert_eq!(second.start, CueTime { minutes: 9, seconds: 3, frames: 0 });
    }

    #[test]
    fn a_byte_order_mark_is_not_part_of_the_first_word() {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(SHEET.as_bytes());
        assert_eq!(parse(&bytes).unwrap().title.as_deref(), Some("Kind of Blue"));
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend(SHEET.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(parse(&utf16).unwrap(), parse(SHEET.as_bytes()).unwrap());
    }

    #[test]
    fn utf8_is_kept_and_windows_1252_is_the_fallback() {
        let utf8 = "FILE \"a.wav\" WAVE\n TRACK 01 AUDIO\n  TITLE \"Caf\u{e9} \u{65e5}\"\n  INDEX 01 00:00:00\n";
        assert_eq!(parse(utf8.as_bytes()).unwrap().tracks[0].title.as_deref(), Some("Caf\u{e9} \u{65e5}"));
        // 0xE9 alone is not UTF-8; in Windows-1252 it is e-acute, and 0x80 the euro sign.
        let mut old = b"FILE \"a.wav\" WAVE\n TRACK 01 AUDIO\n  TITLE \"Caf".to_vec();
        old.extend_from_slice(&[0xE9, b' ', 0x80, b'"', b'\n']);
        old.extend_from_slice(b"  INDEX 01 00:00:00\n");
        assert_eq!(parse(&old).unwrap().tracks[0].title.as_deref(), Some("Caf\u{e9} \u{20ac}"));
    }

    #[test]
    fn time_becomes_frames_exactly() {
        let time = CueTime::parse("03:25:37").unwrap();
        assert_eq!(time.to_frames(44_100), (3 * 60 + 25) * 44_100 + 37 * 588);
        assert_eq!(time.to_frames(48_000), (3 * 60 + 25) * 48_000 + 37 * 640);
        for rate in [44_100u32, 48_000, 88_200, 96_000, 176_400, 192_000] {
            assert_eq!(rate % 75, 0);
            assert_eq!(CueTime::parse("00:00:74").unwrap().to_frames(rate), u64::from(rate) / 75 * 74);
        }
        assert_eq!(CueTime::parse("00:01:00").unwrap().to_frames(44_100), 44_100);
        assert_eq!(CueTime::parse("79:59:74").unwrap().to_frames(192_000), (79 * 60 + 59) * 192_000 + 74 * 2_560);
    }

    #[test]
    fn bad_times_are_not_times() {
        for text in ["", "1:2", "00:60:00", "00:00:75", "00:00:00:00", "a:b:c", "-1:00:00", "00:00:+1", "00::00"] {
            assert_eq!(CueTime::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_track_ends_where_the_next_starts_and_the_gap_stays_with_the_one_before() {
        let sheet = parse(SHEET.as_bytes()).unwrap();
        let spans = sheet.spans(44_100, Some(30_000_000));
        let second_start = (9 * 60 + 3) * 44_100;
        assert_eq!(spans[0], Span { number: 1, start: 0, end: Some(second_start) });
        assert_eq!(spans[1], Span { number: 2, start: second_start, end: Some(30_000_000) });
        // The index_zero at 09:01:50 is inside the first track, not the second.
        assert!(spans[0].end.unwrap() > (9 * 60 + 1) * 44_100 + 50 * 588);
        assert_eq!(sheet.spans(48_000, None)[1].end, None);
        assert_eq!(sheet.spans(44_100, Some(1_000))[1..], [], "a track past the end of the file is left out");
    }

    #[test]
    fn several_files_are_not_one_image() {
        let sheet = parse(b"FILE \"1.flac\" WAVE\n TRACK 01 AUDIO\n  INDEX 01 00:00:00\nFILE \"2.flac\" WAVE\n TRACK 02 AUDIO\n  INDEX 01 00:00:00\n").unwrap();
        assert_eq!(sheet.files.len(), 2);
        assert_eq!(sheet.single_file(), None);
        assert_eq!(sheet.tracks.iter().map(|t| t.file).collect::<Vec<_>>(), [0, 1]);
        // The same name twice is still one file.
        let again = parse(b"FILE \"a.flac\" WAVE\n TRACK 01 AUDIO\n  INDEX 01 00:00:00\nFILE \"a.flac\" WAVE\n TRACK 02 AUDIO\n  INDEX 01 01:00:00\n").unwrap();
        assert_eq!(again.single_file(), Some("a.flac"));
    }

    #[test]
    fn unquoted_names_and_case_are_read() {
        let sheet = parse(b"file my disc.flac WAVE\n track 1 audio\n  title Song\n  index 01 00:00:00\n").unwrap();
        assert_eq!(sheet.files, ["my disc.flac"]);
        assert_eq!(sheet.tracks[0].title.as_deref(), Some("Song"));
    }

    #[test]
    fn data_tracks_and_tracks_without_a_start_are_left_out() {
        let sheet = parse(b"FILE \"a.bin\" BINARY\n TRACK 01 MODE1/2352\n  INDEX 01 00:00:00\n TRACK 02 AUDIO\n  TITLE \"none\"\n TRACK 03 AUDIO\n  INDEX 01 05:00:00\n").unwrap();
        assert_eq!(sheet.tracks.iter().map(|t| t.number).collect::<Vec<_>>(), [3]);
    }

    #[test]
    fn a_track_that_cannot_be_used_does_not_write_over_the_albums_words() {
        // No number, and a TRACK before any FILE: their TITLE and PERFORMER
        // are theirs, not the album's.
        let text = "TITLE \"The Album\"\nPERFORMER \"The Band\"\n TRACK 01 AUDIO\n  TITLE \"Orphan\"\n  PERFORMER \"Nobody\"\nFILE \"a.wav\" WAVE\n TRACK xx AUDIO\n  TITLE \"No number\"\n  PERFORMER \"Somebody\"\n  INDEX 01 00:05:00\n TRACK 02 AUDIO\n  TITLE \"Two\"\n  INDEX 01 00:10:00\n";
        let sheet = parse(text.as_bytes()).unwrap();
        assert_eq!((sheet.title.as_deref(), sheet.performer.as_deref()), (Some("The Album"), Some("The Band")));
        assert_eq!(sheet.tracks.iter().map(|t| t.number).collect::<Vec<_>>(), vec![2]);
    }

    #[test]
    fn a_track_number_given_twice_keeps_the_first() {
        let text = "FILE \"a.wav\" WAVE\n TRACK 01 AUDIO\n  TITLE \"First\"\n  INDEX 01 00:00:00\n TRACK 01 AUDIO\n  TITLE \"Again\"\n  INDEX 01 00:10:00\n TRACK 02 AUDIO\n  INDEX 01 00:20:00\n";
        let sheet = parse(text.as_bytes()).unwrap();
        let numbers: Vec<u16> = sheet.tracks.iter().map(|t| t.number).collect();
        assert_eq!(numbers, vec![1, 2], "one row for each path");
        assert_eq!(sheet.tracks[0].title.as_deref(), Some("First"));
    }

    #[test]
    fn malformed_input_is_refused_without_a_panic() {
        for bytes in [&b""[..], b"garbage", b"TRACK 01 AUDIO\n INDEX 01 00:00:00\n", b"FILE \"a.wav\" WAVE\n", b"\xff\xfe\x00", &[0u8; 64],
                      b"FILE \"a.wav\" WAVE\n TRACK 01 AUDIO\n  INDEX 01 05:00:00\n TRACK 02 AUDIO\n  INDEX 01 01:00:00\n",
                      b"FILE \"\" WAVE\n TRACK xx AUDIO\n INDEX 01 zz\n", b"FILE \"unterminated"] {
            assert!(parse(bytes).is_err(), "{bytes:?}");
        }
        let mut huge = String::from("FILE \"a.wav\" WAVE\n");
        for n in 0..1_200 {
            huge.push_str(&format!(" TRACK {n} AUDIO\n  INDEX 01 00:00:00\n"));
        }
        assert!(parse(huge.as_bytes()).is_err(), "more tracks than a sheet can hold");
    }

    #[test]
    fn a_sheet_over_a_megabyte_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let big = dir.path().join("big.cue");
        let mut text = SHEET.to_owned();
        text.push_str(&"REM padding\n".repeat(100_000));
        std::fs::write(&big, &text).unwrap();
        assert!(matches!(read(&big), Err(CueError::TooLarge)));
        let ok = dir.path().join("ok.cue");
        std::fs::write(&ok, SHEET).unwrap();
        assert_eq!(read(&ok).unwrap().tracks.len(), 2);
        assert!(matches!(read(&dir.path().join("none.cue")), Err(CueError::Open(_))));
    }
}
