//! The passes that were asked for and have not gone through everything. What
//! became of each time one ran is in the history, `analysis_runs`.

use super::pending::Scope;
use super::Library;
use crate::store::now_unix;
use rusqlite::params;

/// A pass over a folder or over everything, still to be ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub scope: Scope,
    /// The listener stopped it, so it waits for them.
    pub paused: bool,
    /// Tracks that could not be reached the last time it ran, when they are
    /// all it has left. 0 otherwise.
    pub away: usize,
}

fn folder_of(scope: &Scope) -> &str {
    scope.folder.as_deref().unwrap_or_default()
}

impl Library {
    /// Writes down that it was asked for, in place of any other over the same
    /// folder.
    pub fn ask_sonic_pass(&self, scope: &Scope) -> rusqlite::Result<()> {
        self.db.execute("INSERT OR REPLACE INTO sonic_passes (folder, only_played, paused, asked_at) VALUES (?1, ?2, 0, ?3)",
            params![folder_of(scope), scope.only_played, now_unix()])?;
        Ok(())
    }

    /// The listener stops them all: to them it is one task.
    pub fn pause_sonic_passes(&self) -> rusqlite::Result<()> {
        self.db.execute("UPDATE sonic_passes SET paused = 1 WHERE paused = 0", [])?;
        Ok(())
    }

    /// It is heard now, so what it waited for is told again when it ends.
    pub fn begin_sonic_pass(&self, scope: &Scope) -> rusqlite::Result<()> {
        self.leave_sonic_pass(scope, 0)
    }

    /// It heard what it could, and waits for `away` tracks.
    pub fn leave_sonic_pass(&self, scope: &Scope, away: usize) -> rusqlite::Result<()> {
        self.db.execute("UPDATE sonic_passes SET away = ?2 WHERE folder = ?1", params![folder_of(scope), away as i64])?;
        Ok(())
    }

    /// It went through everything. One over the whole library went through
    /// what any other was asked for as well.
    pub fn end_sonic_pass(&self, scope: &Scope) -> rusqlite::Result<()> {
        let whole = *scope == Scope::default();
        self.db.execute("DELETE FROM sonic_passes WHERE folder = ?1 OR ?2", params![folder_of(scope), whole])?;
        Ok(())
    }

    /// Each one, the first asked for first.
    pub fn sonic_passes(&self) -> rusqlite::Result<Vec<Asked>> {
        let mut stmt = self.db.prepare("SELECT folder, only_played, paused, away FROM sonic_passes ORDER BY asked_at, folder")?;
        let rows = stmt.query_map([], |row| {
            let folder: String = row.get(0)?;
            Ok(Asked { scope: Scope { folder: (!folder.is_empty()).then_some(folder), only_played: row.get(1)? }, paused: row.get(2)?, away: row.get::<_, i64>(3)? as usize })
        })?;
        rows.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_asked_for_stays_until_it_ends_and_the_whole_library_ends_the_rest() {
        let lib = Library::in_memory().unwrap();
        let under = |folder: &str| Scope { folder: Some(folder.into()), only_played: false };
        let played = Scope { folder: None, only_played: true };
        let of = |lib: &Library| lib.sonic_passes().unwrap().into_iter().map(|asked| (asked.scope, asked.paused)).collect::<Vec<_>>();
        for scope in [&under("/a"), &under("/b"), &played] {
            lib.ask_sonic_pass(scope).unwrap();
        }
        lib.db.execute("UPDATE sonic_passes SET asked_at = 7", []).unwrap();
        assert_eq!(of(&lib), [(played.clone(), false), (under("/a"), false), (under("/b"), false)]);
        lib.end_sonic_pass(&under("/b")).unwrap();
        lib.pause_sonic_passes().unwrap();
        lib.ask_sonic_pass(&under("/b")).unwrap();
        lib.db.execute("UPDATE sonic_passes SET asked_at = 7", []).unwrap();
        assert_eq!(of(&lib), [(played.clone(), true), (under("/a"), true), (under("/b"), false)]);
        lib.end_sonic_pass(&under("/b")).unwrap();
        lib.end_sonic_pass(&played).unwrap();
        assert_eq!(of(&lib), [(under("/a"), true)], "only what was played says nothing of a folder");
        lib.ask_sonic_pass(&under("/a")).unwrap();
        assert_eq!(of(&lib), [(under("/a"), false)], "asked for again");
        lib.end_sonic_pass(&Scope::default()).unwrap();
        assert!(of(&lib).is_empty());
    }

    #[test]
    fn what_a_pass_waits_for_is_told_until_it_runs_again() {
        let lib = Library::in_memory().unwrap();
        let away = |lib: &Library| lib.sonic_passes().unwrap()[0].away;
        lib.ask_sonic_pass(&Scope::default()).unwrap();
        lib.leave_sonic_pass(&Scope::default(), 5).unwrap();
        assert_eq!(away(&lib), 5);
        lib.begin_sonic_pass(&Scope::default()).unwrap();
        assert_eq!(away(&lib), 0);
        lib.leave_sonic_pass(&Scope::default(), 5).unwrap();
        lib.ask_sonic_pass(&Scope::default()).unwrap();
        assert_eq!(away(&lib), 0, "asked for again");
    }
}
