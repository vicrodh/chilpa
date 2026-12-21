//! The A-Z bar: the letter a name is filed under, in Rust and in SQL, and
//! where each letter starts in a list of tracks.

use super::Library;

/// The letter a name is filed under: the first of its key, from A to Z,
/// so an accent files with its letter ("Ángel" under A, "Ñu" under N), and
/// "#" for anything else.
pub fn letter_of(name: &str) -> String {
    crate::artist_sort::letter_of_key(&crate::sort_keys::title_key(name))
}

impl Library {
    /// Where each letter starts in a list of tracks: the first track whose
    /// record ("album"), artist ("artist") or title (anything else) begins
    /// with it, read from the key the list is ordered by, so an artist is
    /// filed where its sort key puts it. What does not begin with a letter
    /// from A to Z goes under "#". The list has to be in the order of what
    /// is asked about.
    pub fn letters(&self, ids: &[i64], by: &str) -> rusqlite::Result<Vec<(String, usize)>> {
        self.settle_keys_for_reading();
        let (key, join) = match by {
            "album" => ("a.title_key", " LEFT JOIN albums a ON a.id = t.album_id"),
            "artist" => ("t.artist_key", ""),
            _ => ("t.title_key", ""),
        };
        // The first character of each key, as a number: a key starts with
        // its letter in lower case and without its accent.
        let mut stmt = self.db.prepare(&format!("SELECT t.id, unicode({key}) FROM tracks t{join} WHERE t.present = 1"))?;
        let mut initial: std::collections::HashMap<i64, u8> = std::collections::HashMap::with_capacity(ids.len());
        for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?)))? {
            let (id, first) = row?;
            initial.insert(id, match first { Some(c @ 0x61..=0x7a) => c as u8 - 0x20, _ => b'#' });
        }
        let mut out: Vec<(String, usize)> = Vec::new();
        let mut seen = [false; 128];
        for (at, id) in ids.iter().enumerate() {
            let letter = initial.get(id).copied().unwrap_or(b'#');
            if !std::mem::replace(&mut seen[usize::from(letter)], true) {
                out.push((char::from(letter).to_string(), at));
            }
        }
        Ok(out)
    }
}
