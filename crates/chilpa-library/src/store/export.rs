//! I resolve device selections on a read-only library snapshot, without exposing its connection.
use super::Library;
use rusqlite::{params, params_from_iter, OptionalExtension};

#[derive(Clone, Debug)]
pub struct ExportTrack {
    pub id: i64,
    pub key: String,
    pub path: Option<String>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub number: u32,
    /// The sleeve's place ("A1") of a track numbered by side, whose `number`
    /// is only its order (`tracks.position`, V63).
    pub position: Option<String>,
    pub disc: u32,
    pub available: bool,
    pub artwork: Option<String>,
}
#[derive(Clone, Debug)]
pub struct ExportPlaylist {
    pub key: String,
    pub name: String,
    pub tracks: usize,
}

impl Library {
    pub fn export_tracks(&self, ids: &[i64]) -> rusqlite::Result<Vec<ExportTrack>> {
        let mut found = std::collections::HashMap::new();
        for chunk in ids.chunks(500) {
            let marks = vec!["?"; chunk.len()].join(",");
            let mut statement = self.db.prepare(&format!("SELECT t.id,s.provider,s.instance,t.external_id,t.title,
                coalesce(nullif(a.album_artist,''),t.artist),coalesce(a.title,''),coalesce(t.track_number,0),
                coalesce(t.disc_number,0),t.present AND coalesce(r.reachable,1),
                coalesce(t.release_artwork,a.artwork_path),t.position
                FROM tracks t JOIN sources s ON s.id=t.source_id LEFT JOIN albums a ON a.id=t.album_id
                LEFT JOIN scanned_files f ON f.path=t.external_id LEFT JOIN roots r ON r.id=f.root_id
                WHERE t.id IN ({marks})"))?;
            for row in statement.query_map(params_from_iter(chunk), |r| {
                let provider: String = r.get(1)?;
                let instance: String = r.get(2)?;
                let external: String = r.get(3)?;
                Ok(ExportTrack {
                    id: r.get(0)?,
                    key: serde_json::to_string(&(provider.as_str(), instance, external.as_str()))
                        .unwrap(),
                    path: (provider == "local" && std::path::Path::new(&external).is_absolute())
                        .then_some(external),
                    title: r.get(4)?,
                    artist: r.get(5)?,
                    album: r.get(6)?,
                    number: r.get::<_, i64>(7)? as u32,
                    disc: r.get::<_, i64>(8)? as u32,
                    available: r.get::<_, bool>(9)?,
                    artwork: r.get(10)?,
                    position: r.get::<_, Option<String>>(11)?.filter(|position| !position.is_empty()),
                })
            })? {
                let row = row?;
                found.insert(row.id, row);
            }
        }
        ids.iter()
            .map(|id| {
                found
                    .get(id)
                    .cloned()
                    .ok_or(rusqlite::Error::QueryReturnedNoRows)
            })
            .collect()
    }
    pub fn export_track_ids(&self, keys: &[String]) -> rusqlite::Result<Vec<i64>> {
        let mut statement = self.db.prepare(
            "SELECT t.id FROM tracks t JOIN sources s ON s.id=t.source_id
            WHERE s.provider=?1 AND s.instance=?2 AND t.external_id=?3",
        )?;
        keys.iter()
            .map(|key| {
                let (provider, instance, external): (String, String, String) =
                    serde_json::from_str(key).map_err(|_| rusqlite::Error::InvalidQuery)?;
                statement.query_row(params![provider, instance, external], |r| r.get(0))
            })
            .collect()
    }
    pub fn export_playlists(&self) -> rusqlite::Result<Vec<ExportPlaylist>> {
        // A streaming service's tracks have no file to copy: they are not counted.
        let mut statement = self.db.prepare("SELECT k.key,p.name,(SELECT count(*) FROM playlist_tracks pt LEFT JOIN sources ps ON ps.id=pt.source_id
                WHERE pt.playlist_id=p.id AND coalesce(ps.kind,'local')<>'service')
            FROM playlists p JOIN playlist_sync_keys k ON k.playlist_id=p.id JOIN sources s ON s.id=p.source_id
            WHERE s.kind='local' OR (s.kind='server' AND s.enabled=1) ORDER BY p.name COLLATE NATURAL_ORDER,p.id LIMIT 2049")?;
        let rows = statement.query_map([], |r| {
            Ok(ExportPlaylist {
                key: r.get(0)?,
                name: r.get(1)?,
                tracks: r.get::<_, i64>(2)? as usize,
            })
        })?;
        rows.collect()
    }
    /// The key a playlist kept here or on a server of mine goes to a device
    /// under; none for a streaming service's.
    pub fn playlist_sync_key(&self, playlist_id: i64) -> rusqlite::Result<Option<String>> {
        self.db
            .query_row(
                "SELECT k.key FROM playlist_sync_keys k JOIN playlists p ON p.id=k.playlist_id
                JOIN sources s ON s.id=p.source_id WHERE k.playlist_id=?1 AND s.kind<>'service'",
                [playlist_id],
                |r| r.get(0),
            )
            .optional()
    }
    /// I reject a missing member instead of turning it into an implicit deletion on the device.
    /// A member from a streaming service has no file to copy, so the device goes without it.
    pub fn export_playlist(&self, key: &str) -> rusqlite::Result<(String, Vec<i64>)> {
        let (id, name): (i64, String) = self.db.query_row(
            "SELECT p.id,p.name FROM playlists p
            JOIN playlist_sync_keys k ON k.playlist_id=p.id JOIN sources s ON s.id=p.source_id
            WHERE k.key=?1 AND s.kind<>'service'",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let entries = self.playlist_entries(id)?;
        if entries.len() > 50_000 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let mut tracks = Vec::with_capacity(entries.len());
        let mut kind = self.db.prepare_cached("SELECT kind FROM sources WHERE id=?1")?;
        let mut source_of = self.db.prepare_cached("SELECT source_id FROM tracks WHERE id=?1")?;
        for entry in entries {
            let mut on_server = false;
            let source = match (entry.source_id, entry.track_id) {
                (Some(source), _) => Some(source),
                (None, Some(track)) => source_of.query_row([track], |r| r.get::<_, i64>(0)).optional()?,
                (None, None) => None,
            };
            if let Some(source) = source {
                let kind = kind.query_row([source], |r| r.get::<_, String>(0)).optional()?;
                if kind.as_deref() == Some("service") {
                    continue;
                }
                on_server = kind.as_deref() == Some("server");
            }
            let track = if let Some(id) = entry.track_id {
                Some(id)
            } else if let Some(source) = entry.source_id {
                self.db
                    .query_row(
                        "SELECT id FROM tracks WHERE source_id=?1 AND external_id=?2",
                        params![source, entry.external_id],
                        |r| r.get(0),
                    )
                    .optional()?
            } else {
                None
            };
            match track {
                Some(track) => tracks.push(track),
                // A server's playlist can name music of a folder that is not in this library.
                None if on_server => (),
                None => return Err(rusqlite::Error::QueryReturnedNoRows),
            }
        }
        Ok((name, tracks))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exported_tracks_carry_their_disc_cover_before_their_album_cover() {
        let library = Library::in_memory().unwrap();
        let source = library.source_id("local", "").unwrap();
        library.db.execute_batch("INSERT INTO albums(id,title,artwork_path) VALUES (1,'Box','/covers/box.jpg'),(2,'Bare',NULL)").unwrap();
        library.db.execute("INSERT INTO tracks(id,source_id,external_id,title,album_id,release_artwork,added_at) VALUES
            (1,?1,'/m/a.flac','A',1,'/covers/disc2.jpg',1),(2,?1,'/m/b.flac','B',1,NULL,1),(3,?1,'/m/c.flac','C',2,NULL,1)", [source]).unwrap();
        let rows = library.export_tracks(&[1, 2, 3]).unwrap();
        assert_eq!(rows.iter().map(|row| row.artwork.as_deref()).collect::<Vec<_>>(), [Some("/covers/disc2.jpg"), Some("/covers/box.jpg"), None]);
    }
    #[test]
    fn playlist_keys_survive_renaming_and_do_not_follow_recycled_rows() {
        let library = Library::in_memory().unwrap();
        let source = library.source_id("local", "").unwrap();
        let id = library.create_playlist(source, "First", "").unwrap();
        let key = library.export_playlists().unwrap()[0].key.clone();
        library.rename_playlist(id, "Renamed").unwrap();
        assert_eq!(library.export_playlist(&key).unwrap().0, "Renamed");
        library.delete_playlist(id).unwrap();
        library.create_playlist(source, "First", "").unwrap();
        assert_ne!(library.export_playlists().unwrap()[0].key, key);
        assert!(library.export_playlist(&key).is_err());
    }
    #[test]
    fn export_is_read_only_and_keeps_occurrences_and_missing_members() {
        let library = Library::in_memory().unwrap();
        let source = library.source_id("local", "").unwrap();
        library.db.execute("INSERT INTO tracks(source_id,external_id,title,added_at) VALUES (?1,'/music/a.flac','A',1)",[source]).unwrap();
        let track = library.db.last_insert_rowid();
        let id = library.create_playlist(source, "List", "").unwrap();
        library
            .set_playlist_entries(
                id,
                &vec![
                    super::super::PlaylistEntry {
                        track_id: Some(track),
                        source_id: Some(source),
                        external_id: "/music/a.flac".into()
                    };
                    2
                ],
            )
            .unwrap();
        let before = library.db.total_changes();
        let key = library.export_playlists().unwrap()[0].key.clone();
        assert_eq!(library.export_playlist(&key).unwrap().1, vec![track, track]);
        let rows = library.export_tracks(&[track, track]).unwrap();
        assert_eq!(
            library.export_track_ids(&[rows[0].key.clone()]).unwrap(),
            vec![track]
        );
        assert_eq!(library.db.total_changes(), before);
        library.db.execute("UPDATE playlist_tracks SET track_id=NULL,source_id=NULL WHERE playlist_id=?1 AND position=1",[id]).unwrap();
        assert!(library.export_playlist(&key).is_err());
    }
    #[test]
    fn a_streaming_services_members_are_left_out_of_a_device_playlist() {
        let library = Library::in_memory().unwrap();
        let local = library.source_id("local", "").unwrap();
        let service = library.source_id("plugin", "com.test.stream").unwrap();
        library.db.execute("INSERT INTO tracks(id,source_id,external_id,title,added_at) VALUES (1,?1,'/music/a.flac','A',1)", [local]).unwrap();
        library.db.execute("INSERT INTO tracks(id,source_id,external_id,title,added_at,present) VALUES (2,?1,'s:2','B',1,2)", [service]).unwrap();
        let id = library.create_playlist(local, "Mixed", "").unwrap();
        let entry = |track: Option<i64>, source: i64, external: &str| super::super::PlaylistEntry { track_id: track, source_id: Some(source), external_id: external.into() };
        // The second service member was never cached as a track: it is skipped, not a missing member.
        library.set_playlist_entries(id, &[entry(Some(2), service, "s:2"), entry(Some(1), local, "/music/a.flac"), entry(None, service, "s:3")]).unwrap();
        let listed = &library.export_playlists().unwrap()[0];
        assert_eq!(listed.tracks, 1, "only what can be copied is counted");
        assert_eq!(library.export_playlist(&listed.key).unwrap().1, vec![1]);
        assert_eq!(library.playlist_sync_key(id).unwrap().as_deref(), Some(listed.key.as_str()));
        let theirs = library.create_playlist(service, "Theirs", "remote").unwrap();
        assert_eq!(library.playlist_sync_key(theirs).unwrap(), None, "a streaming service's own playlist does not go to a device");
    }
    #[test]
    fn a_servers_playlist_goes_to_a_device_without_what_the_library_lacks() {
        let library = Library::in_memory().unwrap();
        let server = library.source_id("subsonic", "0123456789abcdef").unwrap();
        library.db.execute("UPDATE sources SET kind='server' WHERE id=?1", [server]).unwrap();
        library.db.execute("INSERT INTO tracks(id,source_id,external_id,title,added_at) VALUES (1,?1,'remote:a','A',1)", [server]).unwrap();
        let id = library.create_playlist(server, "Theirs", "").unwrap();
        let entry = |track: Option<i64>, external: &str| super::super::PlaylistEntry { track_id: track, source_id: Some(server), external_id: external.into() };
        library.set_playlist_entries(id, &[entry(Some(1), "remote:a"), entry(None, "remote:elsewhere")]).unwrap();
        let key = library.playlist_sync_key(id).unwrap().expect("a server's playlist has a key");
        assert_eq!(library.export_playlist(&key).unwrap(), ("Theirs".to_owned(), vec![1]));
        assert_eq!(library.export_playlists().unwrap().iter().map(|list| list.key.as_str()).collect::<Vec<_>>(), [key.as_str()]);
        library.db.execute("UPDATE sources SET enabled=0 WHERE id=?1", [server]).unwrap();
        assert!(library.export_playlists().unwrap().is_empty(), "a disabled server offers nothing");
    }
}
