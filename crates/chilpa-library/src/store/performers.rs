//! Who conducts, plays and sings the library's classical works, for the
//! page of performers and the lists it opens. Read-only.
use super::Library;
use rusqlite::params;

/// The tracks that credit the person at `name`, a parameter, as conductor,
/// group, soloist or player.
pub(crate) fn credited(name: &str) -> String {
    format!("SELECT track_id FROM track_credits WHERE role IN ('conductor', 'orchestra', 'ensemble', 'choir', 'soloist', 'performer') AND entity_key = chilpa_fold({name})")
}

/// A credit of one track of a classical work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credit {
    /// One person or group, however the name is written.
    pub key: String,
    pub name: String,
    pub role: String,
    /// What a player's credit says they play, lowercase; empty when nothing.
    pub detail: String,
    pub track: i64,
    /// The album, or the track itself, negated, when it has none.
    pub recording: i64,
    /// The key of the work, as the compositions have it.
    pub work: String,
}

/// Which other credit the works of a list must have.
#[derive(Clone, Copy, Debug)]
pub enum Beside<'a> {
    /// An orchestra, an ensemble or a choir by name; empty asks for nothing.
    Group(&'a str),
    /// One of these tracks: the ones a soloist plays on.
    Tracks(&'a [i64]),
}

impl<'a> From<&'a str> for Beside<'a> {
    fn from(name: &'a str) -> Self { Beside::Group(name) }
}

impl Default for Beside<'_> {
    fn default() -> Self { Beside::Group("") }
}

impl Beside<'_> {
    pub fn is_empty(self) -> bool { matches!(self, Beside::Group(name) if name.trim().is_empty()) }

    /// Its condition on `id`, with ?5 for the value it goes with.
    pub(super) fn condition(self) -> (&'static str, String) {
        match self {
            Beside::Group(name) => ("(?5 = '' OR EXISTS (SELECT 1 FROM track_credits tc WHERE tc.track_id = id AND tc.role IN ('orchestra', 'ensemble', 'choir') AND tc.entity_key = chilpa_fold(?5)))", name.trim().to_string()),
            Beside::Tracks(ids) => ("id IN (SELECT value FROM json_each(?5))", serde_json::to_string(ids).unwrap_or_else(|_| "[]".into())),
        }
    }
}

impl Library {
    /// The credits under `roles` on the tracks of classical works: those with
    /// a track of the `classical` genres. A performer counts only when the
    /// credit says one of `details`.
    pub fn classical_credits(&self, roles: &[&str], classical: &[String], details: &[String], mut visit: impl FnMut(Credit)) -> rusqlite::Result<()> {
        let shown = self.blacklist_shown()?;
        let sql = format!("{}, kinds AS (SELECT work_key FROM identified GROUP BY 1 HAVING max(classical) = 1)
            SELECT c.entity_key, c.name, c.role, lower(c.role_detail), i.id, coalesce(i.album_id, -i.id), i.work_key
            FROM identified i JOIN track_credits c ON c.track_id = i.id
            WHERE ?1 = ?2 AND i.work_key IN (SELECT work_key FROM kinds) AND c.role IN (SELECT value FROM json_each(?4))
                AND (c.role <> 'performer' OR c.role_detail IN (SELECT value FROM json_each(?5))){}",
            self.works_in(Default::default())?, shown.name("c.name"));
        let list = |names: &[String]| serde_json::to_string(names).unwrap_or_else(|_| "[]".into());
        let mut statement = self.db.prepare(&sql)?;
        let rows = statement.query_map(params!["", "", list(classical), serde_json::to_string(roles).unwrap_or_default(), list(details)], |row| Ok(Credit {
            key: row.get(0)?, name: row.get(1)?, role: row.get(2)?, detail: row.get(3)?, track: row.get(4)?, recording: row.get(5)?, work: row.get(6)?,
        }))?;
        for row in rows { visit(row?); }
        Ok(())
    }

    /// The tracks that credit `name` under one of `roles`.
    pub fn role_tracks(&self, roles: &[&str], name: &str) -> rusqlite::Result<Vec<i64>> {
        let mut statement = self.db.prepare_cached("SELECT DISTINCT track_id FROM track_credits WHERE role IN (SELECT value FROM json_each(?1)) AND entity_key = chilpa_fold(?2) ORDER BY 1")?;
        let rows = statement.query_map(params![serde_json::to_string(roles).unwrap_or_default(), name.trim()], |row| row.get(0))?.collect();
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::blacklist::{BlacklistEntry, BlacklistKind};
    use chilpa_tags::{RoleCredit, Tags};

    /// A work per album, conducted by the person named; 1 and 2 are classical.
    fn library(conductors: &[&str]) -> Library {
        let lib = Library::in_memory().unwrap();
        let source = lib.source_id("local", "default").unwrap();
        for (id, name) in (1..).zip(conductors) {
            let album = lib.source_edition(source, &id.to_string(), &format!("Record {id}"), "Somebody", None).unwrap();
            lib.db.execute("INSERT INTO tracks(id, source_id, external_id, title, album_id, added_at) VALUES(?1, ?2, ?3, 'Track', ?4, 1)", params![id, source, format!("/m/{id}"), album]).unwrap();
            lib.set_track_genres(id, &[if id < 3 { "Classical" } else { "Soundtrack" }.to_string()]).unwrap();
            let tags = Tags { work: Some(format!("Work {id}")), composers: vec!["Somebody Else".into()], roles: vec![RoleCredit { role: "conductor", name: name.to_string() }], ..Default::default() };
            lib.save_track_classical_records(id, Some(album), &tags, "tag").unwrap();
        }
        lib.rebuild_composers().unwrap();
        lib
    }
    fn names(lib: &Library) -> Vec<String> {
        let mut found = Vec::new();
        lib.classical_credits(&["conductor"], &["Classical".into()], &[], |credit| found.push(credit.name)).unwrap();
        found.sort();
        found
    }

    #[test]
    fn only_the_credits_of_classical_works_count() {
        assert_eq!(names(&library(&["Ann", "Bea", "Cy"])), ["Ann", "Bea"]);
    }

    #[test]
    fn a_disabled_source_and_a_blocked_name_are_left_out_of_the_page_and_of_the_list() {
        let lib = library(&["Ann", "Bea"]);
        lib.set_blacklist_enabled(true).unwrap();
        lib.blacklist_add(&BlacklistEntry { kind: BlacklistKind::Artist, key: "bea".into(), name: "Bea".into(), artist: String::new(), artwork: String::new(), origin: String::new(), added_at: 1 }).unwrap();
        lib.refresh_blacklist(&[]).unwrap();
        assert_eq!(names(&lib), ["Ann"]);
        assert_eq!(lib.facet_conductors("", 0).unwrap().1, 1);
        lib.db.execute("UPDATE sources SET enabled = 0", []).unwrap();
        assert_eq!(names(&lib), [""; 0]);
    }

    #[test]
    fn a_name_in_other_capitals_has_the_same_tracks() {
        let lib = library(&["Ann", "ANN", "Bea"]);
        assert_eq!(lib.role_tracks(&["conductor"], " ann ").unwrap(), [1, 2]);
        assert_eq!(lib.role_tracks(&["soloist"], "Ann").unwrap(), [0i64; 0]);
    }
}
