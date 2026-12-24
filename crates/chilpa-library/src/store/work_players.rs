//! Who is credited as playing what in the library's works, for the page of
//! instruments. Read-only; which credit is an instrument is the caller's.
use super::{compositions::works, Library};
use rusqlite::params;

/// A credit of one recording of a work: on how many of its tracks there it
/// stands, and whether an orchestra, a choir, an ensemble or more than one singer is
/// credited there too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Played {
    /// The key of the work, as the compositions have it.
    pub work: String,
    /// The album, or the track itself, negated, when it has none.
    pub recording: i64,
    /// "soloist" or "performer".
    pub role: String,
    /// What the credit says they play, lowercase.
    pub detail: String,
    pub tracks: usize,
    pub of: usize,
    pub grouped: bool,
}

impl Library {
    /// What the credits of soloists and performers say they play.
    pub fn player_details(&self) -> rusqlite::Result<Vec<String>> {
        let mut statement = self.db.prepare("SELECT DISTINCT role_detail FROM track_credits WHERE role IN ('soloist', 'performer') AND role_detail <> ''")?;
        let rows = statement.query_map([], |row| row.get(0))?.collect();
        rows
    }

    /// The works with a player credited as one of `details`, one row per
    /// recording and credit. Only the records that have one are read.
    pub fn work_players(&self, classical: &[String], details: &[String]) -> rusqlite::Result<Vec<Played>> {
        let shown = self.blacklist_shown()?;
        let sql = format!("{}, credited_players AS (
                SELECT track_id, role, lower(role_detail) AS detail FROM track_credits
                WHERE role IN ('soloist', 'performer') AND role_detail IN (SELECT value FROM json_each(?4))
            ), casts AS (
                SELECT i.work_key, coalesce(i.album_id, -i.id) AS recording FROM identified i JOIN track_credits v ON v.track_id = i.id
                WHERE v.role IN ('soloist', 'performer') AND (lower(v.role_detail) LIKE '%vocal%'
                    OR lower(v.role_detail) IN ('soprano', 'mezzo-soprano', 'mezzo soprano', 'contralto', 'countertenor', 'tenor', 'baritone', 'bass-baritone', 'bass baritone', 'singer', 'voice'))
                GROUP BY 1, 2 HAVING count(DISTINCT v.name) > 1
            ), sizes AS (
                SELECT work_key, coalesce(album_id, -id) AS recording, count(*) AS tracks,
                    max(EXISTS (SELECT 1 FROM track_credits g WHERE g.track_id = id AND g.role IN ('orchestra', 'ensemble', 'choir'))) AS grouped
                FROM identified GROUP BY 1, 2
            )
            SELECT w.work_key, s.recording, p.role, p.detail, count(DISTINCT w.id), s.tracks,
                s.grouped OR EXISTS (SELECT 1 FROM casts c WHERE c.work_key = w.work_key AND c.recording = s.recording)
            FROM identified w JOIN credited_players p ON p.track_id = w.id
            JOIN sizes s ON s.work_key = w.work_key AND s.recording = coalesce(w.album_id, -w.id)
            WHERE (?1 = ?2)
            GROUP BY w.work_key, s.recording, p.role, p.detail",
            works(shown).replacen("WHERE t.present = 1", "WHERE coalesce(t.album_id, -t.id) IN (
                SELECT coalesce(c.album_id, -c.id) FROM track_credits k JOIN tracks c ON c.id = k.track_id
                WHERE k.role IN ('soloist', 'performer') AND k.role_detail IN (SELECT value FROM json_each(?4))) AND t.present = 1", 1));
        let list = |names: &[String]| serde_json::to_string(names).unwrap_or_else(|_| "[]".into());
        let mut statement = self.db.prepare(&sql)?;
        let rows = statement.query_map(params!["", "", list(classical), list(details)], |row| Ok(Played {
            work: row.get(0)?, recording: row.get(1)?, role: row.get(2)?, detail: row.get(3)?,
            tracks: row.get::<_, i64>(4)? as usize, of: row.get::<_, i64>(5)? as usize, grouped: row.get(6)?,
        }))?.collect();
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chilpa_tags::{RoleCredit, Tags};

    fn library(tracks: &[(i64, &str, &[&str], bool)]) -> Library {
        let lib = Library::in_memory().unwrap();
        let source = lib.source_id("local", "default").unwrap();
        let album = lib.source_edition(source, "one", "One", "Somebody", None).unwrap();
        for (id, work, performers, orchestra) in tracks {
            lib.connection().execute(
                "INSERT INTO tracks(id, source_id, external_id, title, album_id, track_number, added_at) VALUES(?1, ?2, ?3, 'Track', ?4, ?1, 1)",
                params![id, source, format!("/m/{id}.flac"), album],
            ).unwrap();
            let tags = Tags {
                work: (!work.is_empty()).then(|| work.to_string()), composers: vec!["Erik Satie".into()],
                performers: performers.iter().map(|name| name.to_string()).collect(),
                roles: if *orchestra { vec![RoleCredit { role: "orchestra", name: "Town Orchestra".into() }] } else { Vec::new() },
                ..Default::default()
            };
            lib.save_track_classical_records(*id, Some(album), &tags, "tag").unwrap();
        }
        lib.rebuild_composers().unwrap();
        lib
    }

    #[test]
    fn a_credit_says_on_how_many_of_the_works_tracks_it_stands() {
        let lib = library(&[(1, "Night Music", &["Ann (Piano)", "Bob (vocals)"], false), (2, "Night Music", &["Ann (Piano)"], true), (3, "Night Music", &[], false), (4, "", &["Cy (Piano)"], false)]);
        let details = lib.player_details().unwrap();
        assert!(details.contains(&"Piano".to_string()), "{details:?}");
        let rows = lib.work_players(&[], &["Piano".into()]).unwrap();
        assert_eq!(rows.len(), 1, "a track with no work says nothing: {rows:?}");
        assert_eq!((rows[0].role.as_str(), rows[0].detail.as_str(), rows[0].tracks, rows[0].of, rows[0].grouped), ("performer", "piano", 2, 3, true));
        assert_eq!(rows[0].work, lib.compositions("", "", 0).unwrap().0[0].key);
    }

    #[test]
    fn several_singers_are_a_group_and_one_with_a_pianist_is_not() {
        let grouped = |first: &[&str], second: &[&str]| library(&[(1, "Giulio Cesare", first, false), (2, "Giulio Cesare", second, false)]).work_players(&[], &["harpsichord".into()]).unwrap()[0].grouped;
        assert!(grouped(&["Ann (harpsichord)", "Bea (soprano vocals)"], &["Ann (harpsichord)", "Cy (Baritone)"]), "a cast, each on their own track");
        assert!(!grouped(&["Ann (harpsichord)", "Bea (soprano vocals)"], &["Ann (harpsichord)", "Bea (soprano vocals)"]));
    }

    #[test]
    fn a_disabled_source_says_nothing() {
        let lib = library(&[(1, "Night Music", &["Ann (piano)"], false)]);
        lib.connection().execute("UPDATE sources SET enabled = 0", []).unwrap();
        assert_eq!(lib.work_players(&[], &["piano".into()]).unwrap(), []);
    }
}
