//! Which tracks are copies of one recording.

use chilpa_library::store::sonic::copies::Recording;
use chilpa_library::Library;
use std::cmp::Reverse;
use std::collections::HashMap;

/// How far apart two copies may be when only their names say they are one.
const SAME_NAMES_MS: i64 = 3_000;
/// And when they share a code. Codes are written wrong often enough, one for
/// a whole record or the studio's on a live take, that the length has to
/// agree as well.
const SAME_CODE_MS: i64 = 10_000;

/// A code or a name two copies can share, and how far apart they may be.
fn marks(recording: &Recording) -> Vec<((u8, String, String), i64)> {
    let mut marks = Vec::with_capacity(3);
    let isrc: String = recording.isrc.as_deref().unwrap_or_default().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    // Two letters of a country, three characters of who registered it, and
    // seven digits: "PMEDIA" on every file of a store is not one.
    if isrc.len() == 12 && isrc[..2].bytes().all(|b| b.is_ascii_alphabetic()) && isrc[5..].bytes().all(|b| b.is_ascii_digit()) {
        marks.push(((0, isrc.to_ascii_uppercase(), String::new()), SAME_CODE_MS));
    }
    let mbid = recording.mbid.as_deref().unwrap_or_default().trim();
    if mbid.len() == 36 {
        marks.push(((1, mbid.to_ascii_lowercase(), String::new()), SAME_CODE_MS));
    }
    let (artist, title) = (recording.artist_key(), recording.title_key());
    if !artist.is_empty() && !title.is_empty() {
        marks.push(((2, artist, title), SAME_NAMES_MS));
    }
    marks
}

/// Recordings, told apart as copies of them come in.
#[derive(Default)]
pub(crate) struct Recordings {
    seen: HashMap<(u8, String, String), Vec<(i64, usize)>>,
    count: usize,
}

impl Recordings {
    /// Which recording this is a copy of, or `None` for one not seen yet.
    pub(crate) fn find(&self, copy: &Recording) -> Option<usize> {
        marks(copy).into_iter().find_map(|(mark, apart)| {
            self.seen.get(&mark)?.iter().find(|(length, _)| (length - copy.duration_ms).abs() <= apart).map(|(_, at)| *at)
        })
    }

    /// The same, making it a new one when it is not. A copy found by one of
    /// its codes lends its others to the next.
    pub(crate) fn place(&mut self, copy: &Recording) -> usize {
        let at = self.find(copy).unwrap_or_else(|| {
            self.count += 1;
            self.count - 1
        });
        for (mark, _) in marks(copy) {
            self.seen.entry(mark).or_default().push((copy.duration_ms, at));
        }
        at
    }
}

/// Sorts copies the best one first.
pub(crate) fn best_first(copies: &mut [Recording]) {
    copies.sort_by_key(|copy| (Reverse(copy.quality), copy.track));
}

/// The copies of a recording on this computer that can play, analyzed or not,
/// the best one first.
pub(crate) fn copies(library: &Library, recording: &Recording) -> crate::Result<Vec<Recording>> {
    let mut one = Recordings::default();
    one.place(recording);
    let mut copies = library.maybe_copies(recording)?;
    copies.retain(|copy| copy.track == recording.track || one.find(copy).is_some());
    best_first(&mut copies);
    Ok(copies)
}
