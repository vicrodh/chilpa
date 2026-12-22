//! From 70 to 71: a track found by its address alone.
//!
//! A queue, a playlist or a shuffle names its tracks by address, without
//! the source. The unique `(source_id, external_id)` index cannot serve
//! that lookup on its own: without statistics SQLite read every track once
//! per batch of 500 addresses, and with them it walked the index once per
//! source, slower with each source added. Nothing is rewritten, and the
//! SQL run on a library that has the index already does nothing. That
//! holds for the SQL, not for the number: a library already stamped 71
//! never runs another step numbered 71, so the step can only move to
//! another number while no library has been upgraded past it.
//!
//! The index is analyzed on its own as it is built. A library analyzed by
//! an earlier scan would otherwise carry statistics for every index but
//! this one until its next scan, and with them the planner guesses ten
//! tracks per address and reads the whole table instead.
pub(crate) const MIGRATION_V71: &str = r#"
CREATE INDEX IF NOT EXISTS tracks_external_id ON tracks(external_id);
ANALYZE tracks_external_id;
"#;

#[cfg(test)]
mod tests {
    #[test]
    fn the_step_runs_again_on_a_library_that_has_the_index() {
        let lib = crate::store::Library::in_memory().unwrap();
        let db = lib.connection();
        db.execute_batch(super::MIGRATION_V71).unwrap();
        db.execute_batch(super::MIGRATION_V71).unwrap();
        let count: i64 = db
            .query_row("SELECT count(*) FROM sqlite_master WHERE type = 'index' AND name = 'tracks_external_id'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }
}
