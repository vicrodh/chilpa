//! Whether a folder is one record's, so that what lies in it is about that
//! record and no other.
use super::browse::{under, LOCAL};
use super::Library;

impl Library {
    /// Whether no other record has a file under `dir`, all the way down. One
    /// of the same name is another edition of it, and a file that is on no
    /// record, or is away, does not count: this is for showing. What is
    /// about to be written asks `folder_is_shared`, which is stricter.
    pub fn folder_is_of(&self, dir: &str, album: i64) -> rusqlite::Result<bool> {
        let (from, to, _) = under(dir);
        let other = "t.present = 1 AND t.album_id <> ?3
            AND a.title <> (SELECT title FROM albums WHERE id = ?3) COLLATE NOCASE";
        self.db.query_row(
            &format!(
                "SELECT NOT EXISTS (SELECT 1 FROM tracks t JOIN albums a ON a.id = t.album_id
                    WHERE {LOCAL} AND t.external_id >= ?1 AND t.external_id < ?2 AND {other})
                 AND NOT EXISTS (SELECT 1 FROM scanned_files sf JOIN tracks t ON t.id = sf.track_id JOIN albums a ON a.id = t.album_id
                    WHERE {LOCAL} AND sf.container >= ?1 AND sf.container < ?2 AND {other})"
            ),
            rusqlite::params![from, to, album],
            |row| row.get(0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_of_a_record_while_no_other_has_a_file_in_it() {
        let lib = Library::in_memory().unwrap();
        let source = lib.source_id("local", "default").unwrap();
        lib.db.execute("INSERT INTO albums (id, title, album_artist) VALUES (1, 'Box', 'X'), (2, 'Single', 'Y'), (3, 'Other', 'Z'), (4, 'BOX', 'X and Y')", []).unwrap();
        let add = |path: &str, album: Option<i64>, present: bool| {
            lib.db.execute("INSERT INTO tracks (source_id, external_id, title, album_id, added_at, present) VALUES (?1, ?2, 'T', ?3, 1, ?4)",
                rusqlite::params![source, path, album, present]).unwrap();
        };
        add("/m/Box/Disc 1/01.flac", Some(1), true);
        add("/m/Box/Disc 1/01.mp3", Some(4), true);
        add("/m/Box/Disc 2/extra.flac", None, true);
        add("/m/Box/gone.flac", Some(3), false);
        add("/m/Box 2/01.flac", Some(3), true);
        add("/m/Loose/a.flac", Some(2), true);
        add("/m/Loose/b.flac", Some(3), true);
        for (dir, album, own) in [("/m/Box", 1, true), ("/m/Box/Disc 1/", 1, true), ("/m/Loose", 2, false), ("/m/Loose", 3, false), ("/m", 1, false)] {
            assert_eq!(lib.folder_is_of(dir, album).unwrap(), own, "{dir} of {album}");
        }
    }
}
