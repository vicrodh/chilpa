//! The A-Z bar: the letter a name is filed under, in Rust and in SQL, and
//! where each letter starts in a list of tracks.

use super::Library;

/// The letters that are filed under another: an accent does not make a
/// letter of its own.
const UNDER: &[(char, &str)] = &[
    ('A', "ÁÀÂÄÃÅáàâäãå"),
    ('E', "ÉÈÊËéèêë"),
    ('I', "ÍÌÎÏíìîï"),
    ('O', "ÓÒÔÖÕóòôöõ"),
    ('U', "ÚÙÛÜúùûü"),
    ('N', "Ññ"),
    ('C', "Çç"),
];

/// The letter a name is filed under: its first, from A to Z, without its
/// accent, and "#" for anything else.
pub fn letter_of(name: &str) -> String {
    let Some(first) = name.trim().chars().next() else { return "#".to_string() };
    let plain = UNDER.iter().find(|(_, accented)| accented.contains(first)).map_or(first, |(letter, _)| *letter).to_ascii_uppercase();
    if plain.is_ascii_uppercase() { plain.to_string() } else { "#".to_string() }
}

/// The same letter, worked out by the database for the text of a column, so
/// a list can be ordered by it. "#" sorts before "A".
pub fn letter_in_sql(column: &str) -> String {
    let first = format!("substr(ltrim({column}), 1, 1)");
    let accents: String = UNDER
        .iter()
        .map(|(letter, accented)| {
            let list: Vec<String> = accented.chars().map(|c| format!("'{c}'")).collect();
            format!(" WHEN {first} IN ({}) THEN '{letter}'", list.join(", "))
        })
        .collect();
    format!("CASE{accents} WHEN upper({first}) BETWEEN 'A' AND 'Z' THEN upper({first}) ELSE '#' END")
}

impl Library {
    /// Where each letter starts in a list of tracks: the first track whose
    /// record ("album"), artist ("artist") or title (anything else) begins
    /// with it. An artist is filed by its sort key (`artist_sort`). What
    /// does not begin with a letter from A to Z goes under "#". The list
    /// has to be in the order of what is asked about.
    pub fn letters(&self, ids: &[i64], by: &str) -> rusqlite::Result<Vec<(String, usize)>> {
        const FROM: &str = "FROM tracks t LEFT JOIN albums a ON a.id = t.album_id WHERE t.present = 1";
        let mut initial: std::collections::HashMap<i64, String> = std::collections::HashMap::new();
        if by == "artist" {
            let mut stmt = self.db.prepare(&format!("SELECT t.id, t.artist, t.artist_sort {FROM}"))?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default(), r.get::<_, String>(2)?)))?;
            for row in rows {
                let (id, artist, sort) = row?;
                initial.insert(id, crate::artist_sort::artist_letter_of(&artist, &sort));
            }
        } else {
            let named = if by == "album" { "a.title" } else { "t.title" };
            let mut stmt = self.db.prepare(&format!("SELECT t.id, substr(trim({named}), 1, 1) {FROM}"))?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default())))?;
            for row in rows {
                let (id, first) = row?;
                initial.insert(id, letter_of(&first));
            }
        }
        let mut out: Vec<(String, usize)> = Vec::new();
        for (at, id) in ids.iter().enumerate() {
            let letter = initial.get(id).cloned().unwrap_or_else(|| "#".into());
            if !out.iter().any(|(seen, _)| *seen == letter) {
                out.push((letter, at));
            }
        }
        Ok(out)
    }
}
