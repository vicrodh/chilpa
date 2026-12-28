//! The cover the listener chose for a playlist, whoever keeps the playlist,
//! and the recipe of a cover made here.
use super::Library;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};

impl Library {
    /// The cover chosen for a playlist, if one was.
    pub fn playlist_artwork(&self, playlist_id: i64) -> rusqlite::Result<Option<String>> {
        self.db.query_row("SELECT path FROM playlist_artwork WHERE playlist_id = ?1", params![playlist_id], |r| r.get(0)).optional()
    }

    /// Gives the playlist that cover, or with `None` takes the chosen one
    /// away: the one its source gives comes back. Says whether anything
    /// changed.
    pub fn set_playlist_artwork(&self, playlist_id: i64, path: Option<&str>) -> rusqlite::Result<bool> {
        let changed = match path {
            Some(path) => self.db.execute(
                "INSERT INTO playlist_artwork(playlist_id, path) SELECT id, ?2 FROM playlists WHERE id = ?1
                 ON CONFLICT(playlist_id) DO UPDATE SET path = excluded.path WHERE path IS NOT excluded.path",
                params![playlist_id, path],
            )?,
            None => self.db.execute("DELETE FROM playlist_artwork WHERE playlist_id = ?1", params![playlist_id])?,
        };
        Ok(changed > 0)
    }

    /// Takes the picture off one of our own playlists, where an earlier
    /// version kept the one chosen for it.
    pub fn clear_own_playlist_artwork(&self, playlist_id: i64) -> rusqlite::Result<bool> {
        let changed = self.db.execute(
            "UPDATE playlists SET artwork_path = NULL WHERE id = ?1 AND artwork_path IS NOT NULL
                AND source_id IN (SELECT id FROM sources WHERE provider = 'local')",
            params![playlist_id],
        )?;
        Ok(changed > 0)
    }

    /// The covers chosen for the playlists of a source, to know which files
    /// are left with nobody once it goes.
    pub fn playlist_artworks_of(&self, source_id: i64) -> rusqlite::Result<Vec<String>> {
        self.db
            .prepare("SELECT c.path FROM playlist_artwork c JOIN playlists p ON p.id = c.playlist_id WHERE p.source_id = ?1")?
            .query_map(params![source_id], |r| r.get(0))?
            .collect()
    }

    /// The cover a record's own files give, whatever was chosen over it.
    pub fn own_album_artwork(&self, album_id: i64) -> rusqlite::Result<Option<String>> {
        self.db.query_row("SELECT artwork_path FROM albums WHERE id = ?1", params![album_id], |r| r.get(0)).optional().map(Option::flatten)
    }

    /// What the cover at `path` is made of, when it was made here.
    pub fn cover_recipe(&self, path: &str) -> rusqlite::Result<Option<String>> {
        self.db.query_row("SELECT recipe FROM cover_recipes WHERE path = ?1", params![path], |r| r.get(0)).optional()
    }

    /// Keeps what the cover at `path` is made of, and says which pictures the
    /// recipe it had was made of: nothing may use them any more.
    pub fn keep_cover_recipe(&self, path: &str, recipe: &str) -> rusqlite::Result<Vec<String>> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let before = take_recipe_pictures(&tx, path)?;
        tx.execute("INSERT INTO cover_recipes(path, recipe) VALUES (?1, ?2) ON CONFLICT(path) DO UPDATE SET recipe = excluded.recipe", params![path, recipe])?;
        tx.execute(
            "INSERT OR IGNORE INTO cover_recipe_pictures(picture, path)
                SELECT used.value, ?1 FROM json_each(?2, '$.covers') used WHERE used.type = 'text' AND used.value <> ?1",
            params![path, recipe],
        )?;
        tx.commit()?;
        Ok(before)
    }

    /// The recipe goes with its picture. Gives the pictures it was made of.
    pub fn forget_cover_recipe(&self, path: &str) -> rusqlite::Result<Vec<String>> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let before = take_recipe_pictures(&tx, path)?;
        tx.execute("DELETE FROM cover_recipes WHERE path = ?1", params![path])?;
        tx.commit()?;
        Ok(before)
    }
}

/// It reads before it writes: its caller's transaction is an immediate one, so
/// a scan that writes in between is waited for and does not make it fail.
fn take_recipe_pictures(db: &Connection, path: &str) -> rusqlite::Result<Vec<String>> {
    let pictures = db.prepare("SELECT picture FROM cover_recipe_pictures WHERE path = ?1")?.query_map(params![path], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    db.execute("DELETE FROM cover_recipe_pictures WHERE path = ?1", params![path])?;
    Ok(pictures)
}

#[cfg(test)]
mod tests {
    use crate::store::{fixtures, server_playlists::ServerPlaylist, NewServer, PlaylistEdit, StoredPlaylist};
    use crate::Library;

    fn stored(lib: &Library, id: i64) -> StoredPlaylist { lib.playlists().unwrap().into_iter().find(|p| p.id == id).unwrap() }

    fn server(lib: &Library) -> i64 {
        lib.add_server(&NewServer { provider: "example-server".into(), instance: "aaaa".into(), label: "Server".into(), address: "http://aaaa.lan".into(), libraries: "[]".into(), details: "{}".into(), ..NewServer::default() }).unwrap()
    }

    fn road(name: &str, cover: Option<&str>) -> ServerPlaylist {
        ServerPlaylist { external_id: "pl-1".into(), name: name.into(), description: String::new(), writable: true, cover: cover.map(str::to_string), entries: Vec::new() }
    }

    #[test]
    fn a_chosen_cover_is_shown_over_the_one_of_the_source_and_goes_back_to_it() {
        let lib = fixtures::sample_library();
        let source = lib.source_id("example", "one").unwrap();
        let id = lib.sync_source_playlist(source, "pl-1", "Road", "", Some("/theirs.jpg")).unwrap();
        assert!(lib.set_playlist_artwork(id, Some("/mine.jpg")).unwrap());
        assert!(!lib.set_playlist_artwork(id, Some("/mine.jpg")).unwrap(), "the same choice changes nothing");
        let playlist = stored(&lib, id);
        assert_eq!((playlist.shown_artwork(), playlist.artwork_path.as_deref()), (Some("/mine.jpg"), Some("/theirs.jpg")));
        lib.sync_source_playlist(source, "pl-1", "Road trip", "Longer", Some("/newer.jpg")).unwrap();
        assert_eq!((stored(&lib, id).shown_artwork(), stored(&lib, id).name.as_str()), (Some("/mine.jpg"), "Road trip"), "a sync renames it and leaves the choice");
        assert!(lib.set_playlist_artwork(id, None).unwrap());
        assert_eq!(stored(&lib, id).shown_artwork(), Some("/newer.jpg"), "the source's, as it is now");
        assert!(!lib.set_playlist_artwork(9_999, Some("/mine.jpg")).unwrap(), "no playlist, no choice");
    }

    #[test]
    fn a_server_that_renames_it_or_changes_its_cover_leaves_the_choice() {
        let lib = Library::in_memory().unwrap();
        let source = server(&lib);
        let id = lib.mirror_server_playlist(source, &road("Road", Some("c1"))).unwrap().id;
        lib.set_playlist_artwork(id, Some("/mine.jpg")).unwrap();
        assert!(lib.set_server_playlist_cover(id, "c1", Some("/server.jpg")).unwrap());
        lib.mirror_server_playlist(source, &road("Road trip", None)).unwrap();
        lib.rename_playlist(id, "Again").unwrap();
        assert_eq!(stored(&lib, id).shown_artwork(), Some("/mine.jpg"));
        assert_eq!(stored(&lib, id).artwork_path, None, "the server names none now");
    }

    #[test]
    fn a_choice_goes_with_its_playlist_and_no_other() {
        let lib = Library::in_memory().unwrap();
        let source = server(&lib);
        let id = lib.mirror_server_playlist(source, &road("Road", None)).unwrap().id;
        let local = lib.source_id("local", "default").unwrap();
        let ours = lib.create_playlist(local, "Ours", "").unwrap();
        lib.set_playlist_artwork(id, Some("/same.jpg")).unwrap();
        lib.set_playlist_artwork(ours, Some("/same.jpg")).unwrap();
        assert_eq!(lib.playlist_artworks_of(source).unwrap(), ["/same.jpg"]);
        assert_eq!(lib.prune_server_playlists(source, &[]).unwrap(), 1);
        assert_eq!(lib.playlist_artwork(id).unwrap(), None);
        assert!(lib.artwork_in_use("/same.jpg").unwrap(), "ours still shows it");
        lib.delete_playlist(ours).unwrap();
        assert!(!lib.artwork_in_use("/same.jpg").unwrap());
    }

    #[test]
    fn a_picture_a_playlist_shows_is_in_use_and_is_not_swept() {
        let lib = Library::in_memory().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let (chosen, own) = (folder.path().join("chosen.jpg"), folder.path().join("own.jpg"));
        let edit = PlaylistEdit { name: "Mine".into(), artwork_path: own.to_str().map(str::to_string), ..PlaylistEdit::default() };
        let id = lib.create_playlist_with(lib.source_id("local", "default").unwrap(), &edit).unwrap();
        lib.set_playlist_artwork(id, chosen.to_str()).unwrap();
        let kept = lib.protected_cache_artwork(folder.path()).unwrap();
        for path in [&chosen, &own] {
            assert!(lib.artwork_in_use(path.to_str().unwrap()).unwrap(), "{path:?}");
            assert!(kept.contains(path), "{path:?}");
        }
        assert!(lib.clear_own_playlist_artwork(id).unwrap());
        assert!(!lib.artwork_in_use(own.to_str().unwrap()).unwrap());
        let source = lib.source_id("example", "one").unwrap();
        let theirs = lib.sync_source_playlist(source, "pl-9", "Theirs", "", Some("/theirs.jpg")).unwrap();
        assert!(!lib.clear_own_playlist_artwork(theirs).unwrap(), "a source's cover is not ours to clear");
    }

    #[test]
    fn a_recipe_is_kept_by_its_picture() {
        let lib = Library::in_memory().unwrap();
        lib.keep_cover_recipe("/a.jpg", "{\"seed\":1}").unwrap();
        lib.keep_cover_recipe("/a.jpg", "{\"seed\":2}").unwrap();
        assert_eq!(lib.cover_recipe("/a.jpg").unwrap().as_deref(), Some("{\"seed\":2}"));
        assert_eq!(lib.cover_recipe("/b.jpg").unwrap(), None);
        lib.forget_cover_recipe("/a.jpg").unwrap();
        assert_eq!(lib.cover_recipe("/a.jpg").unwrap(), None);
    }

    #[test]
    fn a_recipe_says_which_pictures_it_no_longer_uses() {
        let lib = Library::in_memory().unwrap();
        assert!(lib.keep_cover_recipe("/made.jpg", r#"{"covers":["/a.jpg","/b.jpg","/made.jpg"]}"#).unwrap().is_empty());
        assert!(lib.artwork_in_use("/a.jpg").unwrap() && lib.artwork_in_use("/b.jpg").unwrap());
        assert!(!lib.artwork_in_use("/made.jpg").unwrap(), "a cover does not keep itself");
        assert_eq!(lib.keep_cover_recipe("/made.jpg", r#"{"covers":["/b.jpg"]}"#).unwrap(), ["/a.jpg", "/b.jpg"]);
        assert!(!lib.artwork_in_use("/a.jpg").unwrap() && lib.artwork_in_use("/b.jpg").unwrap());
        assert!(lib.keep_cover_recipe("/made.jpg", "{").is_err());
        assert!(lib.artwork_in_use("/b.jpg").unwrap(), "one that is not kept leaves the one before whole");
        assert_eq!(lib.forget_cover_recipe("/made.jpg").unwrap(), ["/b.jpg"]);
        assert!(!lib.artwork_in_use("/b.jpg").unwrap());
    }
}
