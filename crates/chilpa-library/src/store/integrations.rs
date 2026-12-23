//! Library visibility for collections explicitly imported from a source.
use super::Library;
use rusqlite::params;

impl Library {
    pub fn imported_source_state(&self, source: i64) -> rusqlite::Result<(usize, bool)> {
        self.db.query_row("SELECT count(*), coalesce(max(present = 1), 0) FROM tracks WHERE source_id = ?1 AND sync_generation IS NOT NULL AND present IN (1, 2)", [source], |row| Ok((row.get::<_, i64>(0)? as usize, row.get(1)?)))
    }

    /// Hidden imports retain their stable IDs, ratings and playlist membership.
    pub fn show_imported_source(&self, source: i64, show: bool) -> rusqlite::Result<()> {
        self.db.execute("UPDATE tracks SET present = ?2 WHERE source_id = ?1 AND sync_generation IS NOT NULL AND present IN (1, 2)", params![source, if show {1} else {2}])?;
        Ok(())
    }

    /// Keeps which plugins are on in `sources.enabled`, the one mark every
    /// listing and count already reads for a server that is off. Nothing of
    /// the source is touched: on again, all of it is back. A plugin that is
    /// not named keeps its mark. Returns whether anything changed.
    pub fn set_plugins_enabled(&self, states: &[(String, bool)]) -> rusqlite::Result<bool> {
        // A source of its own (`plugin:<id>`) or a compatibility one (`<id>:default`).
        const NAMED: &str = "kind = 'service' AND enabled <> ?2
            AND ((provider = 'plugin' AND instance = ?1) OR (provider = ?1 AND instance = 'default'))";
        // Read first: a write waits for a scan, and there is seldom one to make.
        let mut differs = self.db.prepare(&format!("SELECT 1 FROM sources WHERE {NAMED}"))?;
        let mut moved = Vec::new();
        for state in states {
            if differs.exists(params![state.0, state.1])? { moved.push(state); }
        }
        if moved.is_empty() { return Ok(false); }
        let tx = self.own_transaction()?;
        for (plugin, enabled) in moved {
            tx.execute(&format!("UPDATE sources SET enabled = ?2 WHERE {NAMED}"), params![plugin, enabled])?;
        }
        tx.finish()?;
        Ok(true)
    }

    /// The sources that are off, servers and plugins alike: what is theirs
    /// stays in the library and is listed nowhere.
    pub fn disabled_sources(&self) -> rusqlite::Result<std::collections::HashSet<i64>> {
        self.db.prepare("SELECT id FROM sources WHERE enabled = 0")?.query_map([], |row| row.get(0))?.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hiding_imports_preserves_identity_and_does_not_promote_incidental_tracks() {
        let lib = Library::in_memory().unwrap();
        let source = lib.source_id("guest", "account").unwrap();
        for (id, generation) in [("imported", Some(1)), ("incidental", None)] {
            lib.db.execute("INSERT INTO tracks(source_id, external_id, title, added_at, present, sync_generation) VALUES (?1, ?2, ?2, 0, 2, ?3)", params![source, id, generation]).unwrap();
        }
        lib.show_imported_source(source, true).unwrap();
        assert_eq!(lib.imported_source_state(source).unwrap(), (1, true));
        let incidental: i64 = lib.db.query_row("SELECT present FROM tracks WHERE external_id = 'incidental'", [], |r| r.get(0)).unwrap();
        assert_eq!(incidental, 2);
        lib.show_imported_source(source, false).unwrap();
        assert_eq!(lib.imported_source_state(source).unwrap(), (1, false));
        let count: i64 = lib.db.query_row("SELECT count(*) FROM tracks", [], |r| r.get(0)).unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn a_plugin_that_is_off_leaves_every_listing_and_comes_back_whole() {
        let lib = Library::in_memory().unwrap();
        let (guest, other) = (lib.source_id("plugin", "guest").unwrap(), lib.source_id("plugin", "other").unwrap());
        let (compat, local) = (lib.source_id("compat", "default").unwrap(), lib.source_id("local", "default").unwrap());
        for source in [guest, other, local] {
            lib.db.execute("INSERT INTO albums(title, album_artist, folder) VALUES ('Record ' || ?1, 'Artist ' || ?1, ?1)", [source]).unwrap();
            lib.db.execute("INSERT INTO tracks(source_id, external_id, title, artist, label, album_id, added_at, present)
                VALUES (?1, 'song ' || ?1, 'Song', 'Artist ' || ?1, 'Label ' || ?1, last_insert_rowid(), 0, 1)", [source]).unwrap();
        }
        let folder = lib.create_playlist_folder("Folder", "accent").unwrap();
        let theirs = lib.create_playlist(guest, "Theirs", "list").unwrap();
        lib.move_playlist_to_folder(theirs, Some(folder)).unwrap();
        let mixed = lib.create_playlist(local, "Mixed", "").unwrap();
        let ids: Vec<i64> = lib.db.prepare("SELECT id FROM tracks ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        lib.set_playlist_entries(mixed, &lib.playlist_entries_for_tracks(&ids).unwrap()).unwrap();
        let read = || {
            let filter = crate::Filter::default();
            let keys = |rows: Vec<crate::FacetEntry>| rows.into_iter().map(|row| row.key).collect::<Vec<_>>();
            (keys(lib.facet_sources().unwrap()), keys(lib.facet_labels(&filter).unwrap()), keys(lib.facet_artists(&filter).unwrap()),
                lib.browse_tracks(&filter, crate::TrackOrder::Title, 10).unwrap().len(), lib.find("Record", 10).unwrap().albums.len(),
                lib.playlist_folders().unwrap()[0].playlist_count, lib.playlist_entries(mixed).unwrap(), lib.playlists().unwrap().len())
        };
        let before = read();
        assert!(!lib.set_plugins_enabled(&[("guest".into(), true), ("absent".into(), false)]).unwrap(), "nothing to change");
        assert!(lib.set_plugins_enabled(&[("guest".into(), false), ("other".into(), true), ("compat".into(), false), ("local".into(), false)]).unwrap());
        assert_eq!(lib.disabled_sources().unwrap(), [guest, compat].into(), "the plugins named, and never the library's own files");
        let off = read();
        assert!(before.0.iter().any(|key| key == "plugin:guest") && !off.0.iter().any(|key| key == "plugin:guest"), "{:?}", off.0);
        assert_eq!((off.0.len(), off.1.len(), off.2.len(), off.3, off.4, off.5), (2, 2, 2, 2, 2, 0));
        assert_eq!((&off.6, off.7), (&before.6, before.7), "a mixed playlist keeps its rows, and no playlist is deleted");
        lib.set_plugins_enabled(&[("guest".into(), true), ("compat".into(), true)]).unwrap();
        assert_eq!(read(), before);
    }
}
