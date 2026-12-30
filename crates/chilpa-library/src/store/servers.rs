//! Servers of mine: their place in the library (ADR-017).
//!
//! A server is a source like the local one, and what it holds is mirrored
//! into the same tables. Every view, filter, version and statistic works on
//! it without knowing where a track came from. What is here is what only a
//! server has: how it is reached, which sync saw what, and how all of it
//! goes away when the server is removed.
//!
//! Nothing in this file speaks a protocol. The words are the library's; the
//! crate that talks to each kind of server translates into them.

use super::{now_unix, Library, PlaylistEntry};
use rusqlite::{params, OptionalExtension};
use std::collections::HashMap;

/// What the window shows of a server's track while it plays: title, artist,
/// record, record artist, cover and duration in milliseconds.
pub type ServerTrackCard = (String, String, String, String, Option<String>, u64);

/// A server being added.
#[derive(Clone, Debug, Default)]
pub struct NewServer {
    pub provider: String,
    /// Opaque, minted when it is added. Never its address: that changes.
    pub instance: String,
    pub label: String,
    pub icon: String,
    pub address: String,
    pub account: String,
    /// The server's own id, or what stands for it. Empty when it has none.
    pub identity: String,
    pub product: String,
    /// JSON.
    pub libraries: String,
    /// JSON.
    pub details: String,
    /// A selected folder URL. Empty inherits the profile's offline folder.
    pub offline_folder: String,
}

/// A server as the library keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredServer {
    pub source_id: i64,
    pub provider: String,
    pub instance: String,
    pub label: String,
    pub reachable: bool,
    pub enabled: bool,
    pub address: String,
    pub account: String,
    pub identity: String,
    pub product: String,
    pub libraries: String,
    pub details: String,
    pub offline_folder: String,
    pub added_at: i64,
    /// Connection or account edits invalidate jobs captured before this revision.
    pub session_revision: i64,
    pub synced_at: Option<i64>,
    /// In the library now.
    pub tracks: usize,
    pub albums: usize,
}

/// A track as a server describes it, already in the library's words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerTrack {
    /// The track's id on its server.
    pub external_id: String,
    pub title: String,
    /// The performers, as one line.
    pub artist: String,
    /// The artists the server gives apart, when `artist` joins several.
    pub artists: Vec<String>,
    pub album: String,
    pub album_artist: String,
    /// The record's id on its server. Tracks that share it are one record.
    /// Empty when the server does not say; the title and the album artist
    /// stand for it then.
    pub album_key: String,
    /// How the server names the record's cover, to fetch it later.
    pub cover: Option<String>,
    pub disc_number: Option<u16>,
    pub disc_total: Option<u16>,
    pub track_number: Option<u16>,
    pub year: Option<u32>,
    pub genres: Vec<String>,
    pub duration_ms: u64,
    pub codec: Option<String>,
    pub bit_depth: Option<u8>,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u16>,
    pub isrc: Option<String>,
    pub recording_mbid: Option<String>,
    /// What changes when the server's copy changes. A track whose revision
    /// is the one stored does not need to be asked about again.
    pub revision: Option<String>,
    /// When it arrived on the server, in unix seconds.
    pub added_at: Option<i64>,
    /// What the server says about its loudness.
    pub loudness: ServerLoudness,
    /// Who the server credits, and the work it names.
    pub credits: ServerCredits,
    /// Its parental advisory: explicit, clean, or nothing said.
    pub explicit: Option<bool>,
    /// Its bitrate, for a lossy one.
    pub bitrate_kbps: Option<u32>,
}

/// Who a server credits a track to besides its artists, and the work the
/// track records with its place in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerCredits {
    pub composers: Vec<String>,
    /// Who plays which part, as (role, name) in the server's own words. The
    /// library keeps the roles it knows.
    pub roles: Vec<(String, String)>,
    pub work: Option<String>,
    pub work_mbid: Option<String>,
    pub movement: Option<String>,
    pub movement_number: Option<u16>,
    pub movement_total: Option<u16>,
}

/// What a sync compares a server's listing against: every track of the
/// server the library holds, with its revision and whether it has credits.
#[derive(Clone, Debug, Default)]
pub struct KnownServerTracks {
    revisions: HashMap<String, Option<String>>,
    credited: std::collections::HashSet<String>,
}

impl KnownServerTracks {
    /// Whether a listed track can stay as the library has it. One the server
    /// credits to somebody and the library to nobody was kept from before
    /// credits were read: it is asked for again, whatever its revision says.
    pub fn unchanged(&self, entry: &str, revision: Option<&str>, credits: &ServerCredits) -> bool {
        let same = revision.is_some() && self.revisions.get(entry).is_some_and(|known| known.as_deref() == revision);
        same && (self.credited.contains(entry) || !names_somebody(credits))
    }
}

/// Whether the credits name anybody the library would keep.
fn names_somebody(credits: &ServerCredits) -> bool {
    !super::split_composers(&credits.composers).is_empty()
        || credits.roles.iter().any(|(role, name)| chilpa_tags::role_of(role).is_some() && !super::query::fold(name).is_empty())
}

/// A track's loudness as its server gives it, ReplayGain 2.0's way: the gain
/// in dB to -18 LUFS and the peak as a fraction of full scale, the track's
/// and its album's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ServerLoudness {
    pub track: Option<f32>,
    pub track_peak: Option<f32>,
    pub album: Option<f32>,
    pub album_peak: Option<f32>,
}

/// What removing a server takes out of the library, counted before doing it
/// so the window can say it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Removal {
    pub tracks: usize,
    pub albums: usize,
    /// Listens that counted as plays.
    pub plays: usize,
    /// The server's own playlists.
    pub playlists: usize,
    /// Its tracks in my playlists, and in how many of them.
    pub playlist_entries: usize,
    pub playlists_touched: usize,
    /// What the listener's collections hold of it.
    pub collection_items: usize,
}

const TRACKS_OF: &str = "SELECT id FROM tracks WHERE source_id = ?1";

/// The entries the library holds and cannot play, followed by the list of
/// addresses asked for: found by `tracks_external_id` (schema V71).
pub(crate) const UNPLAYABLE: &str = "SELECT external_id FROM tracks
    WHERE NOT (present = 1 AND reachable = 1) AND present <> 2 AND external_id IN";


/// How many times a cover a server did not give is asked for, once per
/// run of fetches, before it is left until the server names another.
pub const COVER_TRIES: i64 = 5;

impl Library {
    /// Adds a server as a source of the library and returns its id.
    pub fn add_server(&self, new: &NewServer) -> rusqlite::Result<i64> {
        let tx = self.own_transaction()?;
        tx.execute(
            "INSERT INTO sources (provider, instance, label, icon, kind) VALUES (?1, ?2, ?3, ?4, 'server')",
            params![new.provider, new.instance, new.label, new.icon],
        )?;
        let source = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO servers (source_id, address, account, identity, product, libraries, details, added_at, offline_folder)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![source, new.address, new.account, new.identity, new.product, new.libraries, new.details, now_unix(), new.offline_folder],
        )?;
        tx.finish()?;
        Ok(source)
    }

    /// The servers, in the order they were added.
    pub fn servers(&self) -> rusqlite::Result<Vec<StoredServer>> {
        self.read_servers("ORDER BY v.added_at, v.source_id", params![])
    }

    /// Whether an enabled server of that kind (its provider) is kept: a
    /// look at the sources alone, cheap enough for the window's thread.
    pub fn has_enabled_server(&self, provider: &str) -> rusqlite::Result<bool> {
        self.db.query_row("SELECT EXISTS(SELECT 1 FROM sources WHERE kind = 'server' AND enabled = 1 AND provider = ?1)", [provider], |row| row.get(0))
    }

    pub fn server(&self, source_id: i64) -> rusqlite::Result<Option<StoredServer>> {
        Ok(self.read_servers("WHERE v.source_id = ?1", params![source_id])?.pop())
    }

    fn read_servers(&self, tail: &str, args: &[&dyn rusqlite::ToSql]) -> rusqlite::Result<Vec<StoredServer>> {
        let sql = format!(
            "SELECT v.source_id, s.provider, s.instance, s.label, s.reachable, s.enabled, v.address, v.account,
                    v.identity, v.product, v.libraries, v.details, v.added_at, v.synced_at,
                    (SELECT count(*) FROM tracks t WHERE t.source_id = v.source_id AND t.present = 1),
                    (SELECT count(DISTINCT t.album_id) FROM tracks t
                      WHERE t.source_id = v.source_id AND t.present = 1 AND t.album_id IS NOT NULL),
                    v.session_revision, v.offline_folder
             FROM servers v JOIN sources s ON s.id = v.source_id {tail}"
        );
        let mut stmt = self.db.prepare(&sql)?;
        let rows = stmt.query_map(args, |r| {
            Ok(StoredServer {
                source_id: r.get(0)?,
                provider: r.get(1)?,
                instance: r.get(2)?,
                label: r.get(3)?,
                reachable: r.get::<_, i64>(4)? != 0,
                enabled: r.get::<_, i64>(5)? != 0,
                address: r.get(6)?,
                account: r.get(7)?,
                identity: r.get(8)?,
                product: r.get(9)?,
                libraries: r.get(10)?,
                details: r.get(11)?,
                added_at: r.get(12)?,
                synced_at: r.get(13)?,
                tracks: r.get::<_, i64>(14)? as usize,
                albums: r.get::<_, i64>(15)? as usize,
                session_revision: r.get(16)?,
                offline_folder: r.get(17)?,
            })
        })?;
        rows.collect()
    }

    /// The server of that kind already known by that identity, so it is not
    /// added twice.
    pub fn server_with_identity(&self, provider: &str, identity: &str) -> rusqlite::Result<Option<i64>> {
        if identity.is_empty() {
            return Ok(None);
        }
        self.db
            .query_row(
                "SELECT v.source_id FROM servers v JOIN sources s ON s.id = v.source_id
                 WHERE s.provider = ?1 AND v.identity = ?2",
                params![provider, identity],
                |r| r.get(0),
            )
            .optional()
    }

    /// Accounts on the same physical server retain separate mirrors and keys.
    pub fn server_with_account_identity(&self, provider: &str, identity: &str, account: &str) -> rusqlite::Result<Option<i64>> {
        if identity.is_empty() { return Ok(None); }
        self.db.query_row("SELECT v.source_id FROM servers v JOIN sources s ON s.id = v.source_id
            WHERE s.provider = ?1 AND v.identity = ?2 AND v.account = ?3", params![provider,identity,account], |row| row.get(0)).optional()
    }

    /// Keeps what a server said about itself the last time it was asked.
    pub fn update_server(&self, source_id: i64, label: &str, address: &str, product: &str, libraries: &str, details: &str) -> rusqlite::Result<()> {
        let tx = self.own_transaction()?;
        tx.execute("UPDATE sources SET label = ?2 WHERE id = ?1", params![source_id, label])?;
        tx.execute(
            "UPDATE servers SET address = ?2, product = ?3, libraries = ?4, details = ?5 WHERE source_id = ?1",
            params![source_id, address, product, libraries, details],
        )?;
        tx.finish()
    }

    /// I change a connection in place and retain its source, catalogue and
    /// playlist references. I prove reachability again after the edit.
    pub fn edit_server(&self, source_id: i64, new: &NewServer) -> rusqlite::Result<()> {
        let tx = self.own_transaction()?;
        tx.execute("UPDATE sources SET label = ?2, icon = ?3, reachable = 0 WHERE id = ?1 AND kind = 'server'",
            params![source_id, new.label, new.icon])?;
        tx.execute("UPDATE servers SET address = ?2, account = ?3, identity = ?4, product = ?5, libraries = ?6, details = ?7, offline_folder = ?8,
                    session_revision = session_revision + 1, generation = generation + 1 WHERE source_id = ?1",
            params![source_id, new.address, new.account, new.identity, new.product, new.libraries, new.details, new.offline_folder])?;
        tx.execute("UPDATE tracks SET reachable = 0 WHERE source_id = ?1", params![source_id])?;
        tx.finish()?;
        self.set_source_reachable(source_id,false)?;
        Ok(())
    }

    /// Starts a sync and returns its generation. Every track the sync sees
    /// is stamped with it; when the sync finishes, what was not stamped is
    /// what the server no longer has.
    pub fn begin_server_sync(&self, source_id: i64) -> rusqlite::Result<i64> {
        self.db.query_row("UPDATE servers SET generation = generation + 1 WHERE source_id = ?1 RETURNING generation", [source_id], |row| row.get(0))
    }

    /// Every track of the server the library holds, with its revision. What
    /// a sync compares against so it only asks again about what changed.
    pub fn server_revisions(&self, source_id: i64) -> rusqlite::Result<HashMap<String, Option<String>>> {
        // A track whose loudness was never asked for has no revision to
        // compare: the sync describes it again (`MIGRATION_V60`).
        let mut stmt = self.db.prepare(
            "SELECT external_id, CASE WHEN loudness_read = 1 THEN revision END
             FROM tracks WHERE source_id = ?1 AND present IN (0, 1)",
        )?;
        let rows = stmt.query_map(params![source_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect()
    }

    /// Stamps tracks the sync saw unchanged, without rewriting them.
    pub fn keep_server_tracks(&self, source_id: i64, generation: i64, external_ids: &[String]) -> rusqlite::Result<()> {
        let tx = self.own_transaction()?;
        self.require_server_generation(source_id, generation)?;
        {
            let mut stamp = tx.prepare(
                "UPDATE tracks SET sync_generation = ?3, reachable = 1,
                   present = NOT EXISTS (SELECT 1 FROM removed_tracks WHERE track_id = tracks.id)
                 WHERE source_id = ?1 AND external_id = ?2",
            )?;
            for id in external_ids {
                stamp.execute(params![source_id, id, generation])?;
            }
        }
        tx.finish()
    }

    /// Writes tracks as the server describes them, with their records and
    /// genres, in one transaction: a page lands whole or not at all. What
    /// was laid over any of them here is laid over again on top
    /// (`overlay`): the server's word fills what nobody changed.
    pub fn save_server_tracks(&self, source_id: i64, generation: i64, tracks: &[ServerTrack]) -> rusqlite::Result<()> {
        let tx = self.own_transaction()?;
        self.require_server_generation(source_id, generation)?;
        let now = now_unix();
        let mut written: Vec<(i64, Option<i64>, String, String)> = Vec::with_capacity(tracks.len());
        let overlays = self.overlays_of(source_id)?;
        for track in tracks {
            if track.artists.len() > 1 {
                self.state_credit(&track.artist, &track.artists)?;
            }
            let key = if track.album_key.is_empty() {
                format!("{}\u{1f}{}", track.album, track.album_artist)
            } else {
                track.album_key.clone()
            };
            let album_id = if track.album.trim().is_empty() {
                None
            } else {
                let artist = if track.album_artist.trim().is_empty() { &track.artist } else { &track.album_artist };
                Some(self.source_edition(source_id, &key, &track.album, artist, track.year)?)
            };
            tx.execute(
                "INSERT INTO tracks
                   (source_id, external_id, title, artist, album_id, track_number, disc_number,
                    duration_ms, sample_rate_hz, bit_depth, channels, codec, isrc, recording_mbid,
                    present, reachable, added_at, album_credit, album_title, disc_total,
                    release_year, sync_generation, revision,
                    replaygain_track, replaygain_track_peak, replaygain_album, replaygain_album_peak, explicit, bitrate_kbps, loudness_read)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                         1, 1, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?27, ?28, 1)
                 ON CONFLICT(source_id, external_id) DO UPDATE SET
                   title = excluded.title, artist = excluded.artist, album_id = excluded.album_id,
                   track_number = excluded.track_number, disc_number = excluded.disc_number,
                   duration_ms = excluded.duration_ms, sample_rate_hz = excluded.sample_rate_hz,
                   bit_depth = excluded.bit_depth, channels = excluded.channels, codec = excluded.codec,
                   isrc = excluded.isrc, recording_mbid = excluded.recording_mbid,
                   present = NOT EXISTS (SELECT 1 FROM removed_tracks WHERE track_id = tracks.id),
                   reachable = 1, album_credit = excluded.album_credit,
                   album_title = excluded.album_title, disc_total = excluded.disc_total,
                   release_year = excluded.release_year, sync_generation = excluded.sync_generation,
                   revision = excluded.revision, added_at = coalesce(?26, added_at),
                   replaygain_track = excluded.replaygain_track,
                   replaygain_track_peak = excluded.replaygain_track_peak,
                   replaygain_album = excluded.replaygain_album,
                   replaygain_album_peak = excluded.replaygain_album_peak,
                   explicit = excluded.explicit, bitrate_kbps = excluded.bitrate_kbps,
                   loudness_read = 1",
                params![
                    source_id,
                    track.external_id,
                    track.title,
                    track.artist,
                    album_id,
                    track.track_number,
                    track.disc_number,
                    track.duration_ms as i64,
                    track.sample_rate_hz,
                    track.bit_depth,
                    track.channels,
                    track.codec,
                    track.isrc,
                    track.recording_mbid,
                    track.added_at.unwrap_or(now),
                    track.album_artist.trim(),
                    track.album,
                    track.disc_total,
                    track.year,
                    generation,
                    track.revision,
                    track.loudness.track,
                    track.loudness.track_peak,
                    track.loudness.album,
                    track.loudness.album_peak,
                    track.added_at.filter(|at| *at > 0),
                    track.explicit,
                    track.bitrate_kbps,
                ],
            )?;
            let track_id: i64 = tx.query_row(
                "SELECT id FROM tracks WHERE source_id = ?1 AND external_id = ?2",
                params![source_id, track.external_id],
                |r| r.get(0),
            )?;
            self.set_track_genres(track_id, &track.genres)?;
            let laid = super::overlay::laid_over(&overlays, source_id, album_id.map(|_| key.as_str()), &track.external_id);
            self.save_server_credits(track_id, album_id, &track.credits, laid)?;
            written.push((track_id, album_id, key, track.external_id.clone()));
            if let (Some(album), Some(cover)) = (album_id, track.cover.as_deref().filter(|c| !c.is_empty())) {
                // The first cover named for a record is its cover; a later
                // name replaces it and asks for it to be fetched again.
                tx.execute(
                    "INSERT INTO server_covers (album_id, cover) VALUES (?1, ?2)
                     ON CONFLICT(album_id) DO UPDATE SET
                        fetched = CASE WHEN cover = excluded.cover THEN fetched ELSE 0 END,
                        cover = excluded.cover",
                    params![album, cover],
                )?;
            }
        }
        // The triggers only push an album's date forward; a server can say an
        // earlier one than it did.
        for album in written.iter().filter_map(|(_, album, _, _)| *album).collect::<std::collections::BTreeSet<_>>() {
            tx.prepare_cached(
                "UPDATE album_rollup SET added_at = (SELECT max(added_at) FROM tracks WHERE album_id = ?1)
                 WHERE album_id = ?1 AND added_at > (SELECT max(added_at) FROM tracks WHERE album_id = ?1)",
            )?.execute([album])?;
        }
        self.lay_overlays_over(source_id, &written)?;
        tx.finish()
    }

    /// What a sync compares the server's listing against.
    pub fn known_server_tracks(&self, source_id: i64) -> rusqlite::Result<KnownServerTracks> {
        Ok(KnownServerTracks { revisions: self.server_revisions(source_id)?, credited: self.credited_server_tracks(source_id)? })
    }

    /// The tracks of a server the library holds a credit for. A track kept
    /// from before its server's credits were read has none, so a sync whose
    /// listing names some asks for it again, whatever its revision says.
    pub(crate) fn credited_server_tracks(&self, source_id: i64) -> rusqlite::Result<std::collections::HashSet<String>> {
        let mut stmt = self.db.prepare(
            "SELECT external_id FROM tracks t WHERE source_id = ?1
               AND (EXISTS (SELECT 1 FROM composer_credits WHERE track_id = t.id)
                 OR EXISTS (SELECT 1 FROM track_credits WHERE track_id = t.id)
                 OR EXISTS (SELECT 1 FROM track_works WHERE track_id = t.id))",
        )?;
        let mut credited: std::collections::HashSet<String> = stmt.query_map(params![source_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        // Composers taken out here leave no credit, and were read.
        let overlays = self.overlays_of(source_id)?;
        if overlays.values().any(|sidecar| sidecar.tracks.values().any(|track| !track.composers.is_absent())) {
            let mut stmt = self.db.prepare(
                "SELECT t.external_id, a.version_key FROM tracks t LEFT JOIN albums a ON a.id = t.album_id WHERE t.source_id = ?1")?;
            let own = format!("{source_id}:");
            for row in stmt.query_map(params![source_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))? {
                let (entry, version) = row?;
                let key = version.as_deref().and_then(|version| version.strip_prefix(own.as_str()));
                if super::overlay::laid_over(&overlays, source_id, key, &entry).is_some_and(|track| !track.composers.is_absent()) {
                    credited.insert(entry);
                }
            }
        }
        Ok(credited)
    }

    /// Files what the server credits as a file's own tags are filed. A
    /// server read whole at every sync says the same each time: what is
    /// already so is not written again, and a track the server credits to
    /// nobody keeps what another source filled in. The composers and the
    /// work laid over the track here (`laid`) are its own, whatever the
    /// server says.
    fn save_server_credits(&self, track_id: i64, album_id: Option<i64>, credits: &ServerCredits, laid: Option<&crate::sidecar::Track>) -> rusqlite::Result<()> {
        use crate::sidecar::Override;
        let composers = match laid.map(|track| &track.composers) {
            Some(Override::Value(names)) => names.clone(),
            Some(Override::Cleared) => Vec::new(),
            Some(Override::Absent) | None => credits.composers.clone(),
        };
        let said = |value: &Option<String>| value.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
        let mut roles: Vec<chilpa_tags::RoleCredit> = Vec::new();
        for (word, name) in &credits.roles {
            let Some(role) = chilpa_tags::role_of(word) else { continue };
            let key = super::query::fold(name);
            if !key.is_empty() && !roles.iter().any(|seen| seen.role == role && super::query::fold(&seen.name) == key) {
                roles.push(chilpa_tags::RoleCredit { role, name: name.trim().to_string() });
            }
        }
        let work = said(&credits.work).filter(|_| !laid.is_some_and(|track| !track.work.is_absent()));
        // A movement belongs to a work: alone it files nothing.
        let placed = work.is_some();
        let movement = said(&credits.movement).filter(|_| placed);
        let (number, total) = if placed { (credits.movement_number, credits.movement_total) } else { (None, None) };

        let work_mbid = said(&credits.work_mbid).filter(|_| placed);

        type Filed = (String, Option<String>, Option<i64>, Option<i64>);
        // One work can be titled two ways under one id: that is the same work.
        let filed: Option<Filed> = self.db.prepare_cached(
            "SELECT CASE WHEN w.mbid = ?2 THEN ?3 ELSE w.title END, tw.part_title, tw.movement_number, tw.movement_total
             FROM track_works tw JOIN works w ON w.id = tw.root_work_id WHERE tw.track_id = ?1 AND tw.source = 'tag'")?
            .query_row(params![track_id, work_mbid, work], |r| Ok((r.get::<_, String>(0)?.to_lowercase(), r.get(1)?, r.get(2)?, r.get(3)?))).optional()?;
        let credited: Vec<(String, String)> = self.db.prepare_cached(
            "SELECT role, name FROM track_credits WHERE track_id = ?1 AND source = 'tag' ORDER BY ordering")?
            .query_map([track_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let composed: Vec<String> = self.db.prepare_cached(
            "SELECT credit FROM composer_credits WHERE track_id = ?1 ORDER BY position")?
            .query_map([track_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        let same = composed == super::split_composers(&composers)
            && filed == work.as_ref().map(|title| (title.to_lowercase(), movement.clone(), number.map(i64::from), total.map(i64::from)))
            && credited.iter().map(|(role, name)| (role.as_str(), name.as_str())).eq(roles.iter().map(|credit| (credit.role, credit.name.as_str())));
        if same {
            return Ok(());
        }
        let tags = chilpa_tags::Tags {
            composers,
            roles,
            musicbrainz_work_id: work_mbid,
            work,
            movement,
            movement_number: number,
            movement_total: total,
            ..Default::default()
        };
        self.save_track_classical_records(track_id, album_id, &tags, "tag")
    }

    /// Writes tracks a server was asked about outside a sync -- read back
    /// after a change made to them there -- exactly as a sync would write
    /// them, stamped with the server's current generation so a sync running
    /// now counts them as seen. What is laid over them is laid again.
    pub fn refresh_server_tracks(&self, source_id: i64, tracks: &[ServerTrack]) -> rusqlite::Result<()> {
        let generation: i64 = self.db.query_row("SELECT generation FROM servers WHERE source_id = ?1", [source_id], |r| r.get(0))?;
        self.save_server_tracks(source_id, generation, tracks)
    }

    /// Closes a sync that saw everything: what it did not see is gone
    /// (`present = 0`, kept for my ratings and history, never listed).
    /// Returns how many went. A sync that was cut off never calls this, so
    /// a half-read server takes nothing out of the library.
    pub fn finish_server_sync(&self, source_id: i64, generation: i64) -> rusqlite::Result<usize> {
        let tx = self.own_transaction()?;
        self.require_server_generation(source_id, generation)?;
        let gone = tx.execute(
            "UPDATE tracks SET present = 0
             WHERE source_id = ?1 AND present = 1 AND (sync_generation IS NULL OR sync_generation <> ?2)",
            params![source_id, generation],
        )?;
        tx.execute("UPDATE servers SET synced_at = ?2 WHERE source_id = ?1", params![source_id, now_unix()])?;
        tx.execute("UPDATE sources SET reachable = 1 WHERE id = ?1", [source_id])?;
        if gone > 0 {
            super::composer_identity::mark_stale(&tx)?;
        }
        tx.finish()?;
        self.match_credits()?;
        // On the sync's thread: what it changed reaches the composers. One
        // that cannot now is settled by the next scan or opening.
        if let Err(e) = self.settle_composers() {
            eprintln!("chilpa-library: composers were not worked out after a sync: {e}");
        }
        Ok(gone)
    }

    fn require_server_generation(&self, source_id: i64, generation: i64) -> rusqlite::Result<()> {
        // Explicit source imports reuse this writer without a server session.
        let (current, server): (Option<i64>, bool) = self.db.query_row(
            "SELECT v.generation, s.kind = 'server' FROM sources s LEFT JOIN servers v ON v.source_id = s.id WHERE s.id = ?1",
            [source_id], |row| Ok((row.get(0)?,row.get(1)?)))?;
        if current.is_some_and(|current| current != generation) || (server && current.is_none()) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(())
    }

    /// Records of the server whose cover has not been fetched yet.
    pub fn pending_server_covers(&self, source_id: i64, limit: usize) -> rusqlite::Result<Vec<(i64, String)>> {
        self.pending_server_covers_after(source_id, 0, limit)
    }

    /// `pending_server_covers`, of the records after `after` in the order
    /// they are fetched in: a run of fetches goes on where the last one
    /// stopped. A cover the server did not give is pending until it was
    /// missed `COVER_TRIES` times (`missed_server_cover`).
    pub fn pending_server_covers_after(&self, source_id: i64, after: i64, limit: usize) -> rusqlite::Result<Vec<(i64, String)>> {
        let mut stmt = self.db.prepare(
            "SELECT c.album_id, c.cover FROM server_covers c
             WHERE c.fetched <= 0 AND c.fetched > -?4 AND c.album_id > ?3 AND EXISTS
                (SELECT 1 FROM tracks t WHERE t.album_id = c.album_id AND t.source_id = ?1 AND t.present = 1)
             ORDER BY c.album_id LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![source_id, limit as i64, after, COVER_TRIES], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect()
    }

    /// The server did not give a record's cover this time: it is asked again
    /// at a later sync, up to `COVER_TRIES` times. `fetched` counts the
    /// misses below zero; a new name for the cover starts it over.
    pub fn missed_server_cover(&self, album_id: i64) -> rusqlite::Result<()> {
        self.db.execute("UPDATE server_covers SET fetched = fetched - 1 WHERE album_id = ?1 AND fetched <= 0", params![album_id])?;
        Ok(())
    }

    /// The cover of a server's record, once it is on disk. `None` is a
    /// record the server has no cover for: it is not asked about again. A
    /// cover somebody chose for the record here (`overlay`) stays over it.
    pub fn set_server_cover(&self, album_id: i64, path: Option<&str>) -> rusqlite::Result<()> {
        let tx = self.own_transaction()?;
        if let Some(path) = path {
            if self.overlay_cover_of_album(album_id)?.is_none() {
                tx.execute("UPDATE albums SET artwork_path = ?2 WHERE id = ?1", params![album_id, path])?;
            }
        }
        tx.execute("UPDATE server_covers SET fetched = 1 WHERE album_id = ?1", params![album_id])?;
        tx.finish()
    }

    /// Covers of a server's records that were kept on disk but cannot be
    /// shown, each by its record and the path it was kept at: each is asked
    /// for again at the next run of covers, and a record that points at it
    /// no longer does. A cover chosen for the record here (`overlay`) stays.
    pub fn refetch_server_covers(&self, kept: &[(i64, String)]) -> rusqlite::Result<()> {
        let tx = self.own_transaction()?;
        for (album_id, path) in kept {
            tx.execute("UPDATE albums SET artwork_path = NULL WHERE id = ?1 AND artwork_path = ?2", params![album_id, path])?;
            tx.execute("UPDATE server_covers SET fetched = 0 WHERE album_id = ?1", params![album_id])?;
        }
        tx.finish()
    }

    /// A cover read from a server's track itself, as its file's tag carries
    /// it, for the track's record when the record has none: one the server
    /// gave, or one chosen here (`overlay`), stays.
    pub fn give_server_track_cover(&self, source_id: i64, external_id: &str, path: &str) -> rusqlite::Result<()> {
        let album: Option<i64> = self
            .db
            .query_row(
                "SELECT t.album_id FROM tracks t JOIN albums a ON a.id = t.album_id
                 WHERE t.source_id = ?1 AND t.external_id = ?2 AND coalesce(a.artwork_path, '') = ''",
                params![source_id, external_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(album) = album else { return Ok(()) };
        if self.overlay_cover_of_album(album)?.is_none() {
            self.db.execute("UPDATE albums SET artwork_path = ?2 WHERE id = ?1", params![album, path])?;
        }
        Ok(())
    }

    /// The source with that provider and instance, without creating it.
    pub fn find_source(&self, provider: &str, instance: &str) -> rusqlite::Result<Option<i64>> {
        self.db
            .query_row("SELECT id FROM sources WHERE provider = ?1 AND instance = ?2", params![provider, instance], |r| r.get(0))
            .optional()
    }

    /// What playing a server's track needs from the library: its codec, for
    /// the decoder's hint, and its revision, which on some servers says
    /// where its bytes are.
    pub fn server_track(&self, source_id: i64, external_id: &str) -> rusqlite::Result<Option<(Option<String>, Option<String>)>> {
        self.db
            .query_row(
                "SELECT codec, revision FROM tracks WHERE source_id = ?1 AND external_id = ?2",
                params![source_id, external_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
    }

    /// What a server said about one of its track's loudness, at its last
    /// reading.
    pub fn server_track_loudness(&self, source_id: i64, external_id: &str) -> rusqlite::Result<Option<ServerLoudness>> {
        self.db
            .query_row(
                "SELECT replaygain_track, replaygain_track_peak, replaygain_album, replaygain_album_peak
                 FROM tracks WHERE source_id = ?1 AND external_id = ?2",
                params![source_id, external_id],
                |r| Ok(ServerLoudness { track: r.get(0)?, track_peak: r.get(1)?, album: r.get(2)?, album_peak: r.get(3)? }),
            )
            .optional()
    }

    /// The track and the source behind a queue entry of a server's track,
    /// which is its `external_id` (`chilpa_models::RemoteEntry`).
    pub fn track_by_entry(&self, entry: &str) -> rusqlite::Result<Option<(i64, i64)>> {
        self.db
            .query_row(
                "SELECT t.id, t.source_id FROM tracks t JOIN sources s ON s.id = t.source_id
                 WHERE t.external_id = ?1 AND s.kind = 'server'",
                params![entry],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
    }

    /// What the window shows for a server's track while it plays, from the
    /// library: title, artist, record, record artist, cover and duration.
    pub fn server_track_card(&self, entry: &str) -> rusqlite::Result<Option<ServerTrackCard>> {
        self.db
            .query_row(
                concat!("SELECT t.title, t.artist, coalesce(a.title, ''), coalesce(a.album_artist, ''), ", album_art!("a"), ", t.duration_ms
                 FROM tracks t LEFT JOIN albums a ON a.id = t.album_id
                 WHERE t.external_id = ?1"),
                params![entry],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get::<_, i64>(5)?.max(0) as u64)),
            )
            .optional()
    }

    /// Which of those queue entries cannot be played now: in the library and
    /// not reachable, or gone. What the library does not know stays: a file
    /// opened from a folder, a radio.
    pub fn unplayable_entries(&self, entries: &[String]) -> rusqlite::Result<std::collections::HashSet<String>> {
        let mut out = std::collections::HashSet::new();
        for chunk in entries.chunks(500) {
            let marks = vec!["?"; chunk.len()].join(",");
            let sql = format!("{UNPLAYABLE} ({marks})");
            let mut stmt = self.db.prepare(&sql)?;
            for entry in stmt.query_map(rusqlite::params_from_iter(chunk.iter()), |r| r.get::<_, String>(0))? {
                out.insert(entry?);
            }
        }
        Ok(out)
    }

    /// What removing this source would take out of the library.
    pub fn removal(&self, source_id: i64) -> rusqlite::Result<Removal> {
        let count = |sql: &str| -> rusqlite::Result<usize> {
            self.db.query_row(sql, params![source_id], |r| r.get::<_, i64>(0)).map(|n| n as usize)
        };
        Ok(Removal {
            tracks: count("SELECT count(*) FROM tracks WHERE source_id = ?1 AND present = 1")?,
            albums: count(&format!("SELECT count(*) FROM ({})", ALBUMS_ONLY_OF))?,
            plays: count(&format!(
                "SELECT count(*) FROM play_events
                 WHERE (source_id = ?1 OR track_id IN ({TRACKS_OF}))
                   AND (duration_ms = 0 OR played_ms * 2 >= duration_ms)"
            ))?,
            playlists: count("SELECT count(*) FROM playlists WHERE source_id = ?1")?,
            playlist_entries: count(&format!("SELECT count(*) FROM ({ENTRIES_IN_OTHERS})"))?,
            playlists_touched: count(&format!("SELECT count(DISTINCT playlist_id) FROM ({ENTRIES_IN_OTHERS})"))?,
            collection_items: count(&format!("SELECT count(*) FROM mixtape_items WHERE {COLLECTED_FROM}"))?,
        })
    }

    /// Takes a source and everything that came from it out of the library:
    /// tracks, records, genres, analysis, ratings, favorites, history, its
    /// playlists, its tracks in mine, what my collections hold of it, its
    /// covers and its settings. One transaction; the totals are counted
    /// again at the end.
    ///
    /// What was already sent elsewhere -- a scrobble -- is not retracted,
    /// and nothing is ever asked of the server itself.
    pub fn remove_source(&self, source_id: i64) -> rusqlite::Result<()> {
        self.remove_source_catalog(source_id, false)
    }

    /// Takes up to `limit` of a source's tracks out of the library in one
    /// short transaction, with what hangs on each (genres, composers,
    /// analysis, plays, scanned files, overlays) and the records and genres
    /// it leaves empty. A track a playlist names is left for
    /// `remove_source`, which rewrites the playlists. Returns how many
    /// went: none left when it returns zero. A large source is taken out
    /// this way first, so no single transaction holds the library long.
    pub fn remove_source_tracks(&self, source_id: i64, limit: usize) -> rusqlite::Result<usize> {
        let tx = self.own_transaction()?;
        let ids: Vec<i64> = {
            let mut stmt = tx.prepare(
                "SELECT id FROM tracks WHERE source_id = ?1
                   AND id NOT IN (SELECT track_id FROM playlist_tracks WHERE track_id IS NOT NULL)
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![source_id, limit as i64], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        if ids.is_empty() {
            tx.finish()?;
            return Ok(0);
        }
        // Integers only: the list is written into the statement.
        let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        let column = |sql: String| -> rusqlite::Result<Vec<i64>> {
            let mut stmt = tx.prepare(&sql)?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect()
        };
        let albums = column(format!("SELECT DISTINCT album_id FROM tracks WHERE id IN ({list}) AND album_id IS NOT NULL"))?;
        let genres = column(format!("SELECT DISTINCT genre_id FROM track_genres WHERE track_id IN ({list})"))?;
        tx.execute("DELETE FROM source_overlay WHERE source_id = ?1", params![source_id])?;
        for table in ["play_events", "track_genres", "track_composers", "track_works", "track_credits", "audio_features", "scanned_files"] {
            tx.execute(&format!("DELETE FROM {table} WHERE track_id IN ({list})"), [])?;
        }
        tx.execute(&format!("DELETE FROM tracks WHERE id IN ({list})"), [])?;
        {
            let mut delete = tx.prepare("DELETE FROM albums WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM tracks WHERE album_id = ?1)")?;
            for album in albums {
                delete.execute(params![album])?;
            }
            let mut delete = tx.prepare("DELETE FROM genres WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM track_genres WHERE genre_id = ?1)")?;
            for genre in genres {
                delete.execute(params![genre])?;
            }
        }
        tx.finish()?;
        Ok(ids.len())
    }

    /// Uninstall removes the source's catalog, retaining entries saved in other playlists.
    pub fn remove_plugin_source(&self, source_id: i64) -> rusqlite::Result<()> {
        self.remove_source_catalog(source_id, true)
    }

    fn remove_source_catalog(&self, source_id: i64, preserve_playlists: bool) -> rusqlite::Result<()> {
        let tracks_of = if preserve_playlists {
            "SELECT id FROM tracks WHERE source_id = ?1 AND id NOT IN
             (SELECT pt.track_id FROM playlist_tracks pt JOIN playlists p ON p.id = pt.playlist_id
              WHERE p.source_id <> ?1 AND pt.track_id IS NOT NULL)"
        } else { TRACKS_OF };
        let tx = self.own_transaction()?;
        let touched: Vec<i64> = {
            let mut stmt = tx.prepare(&format!("SELECT DISTINCT playlist_id FROM ({ENTRIES_IN_OTHERS})"))?;
            let rows = stmt.query_map(params![source_id], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let theirs: std::collections::HashSet<i64> = {
            let mut stmt = tx.prepare(tracks_of)?;
            let rows = stmt.query_map(params![source_id], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for playlist in touched.into_iter().filter(|_| !preserve_playlists) {
            let kept: Vec<PlaylistEntry> = self
                .playlist_entries(playlist)?
                .into_iter()
                .filter(|e| e.source_id != Some(source_id) && !e.track_id.is_some_and(|id| theirs.contains(&id)))
                .collect();
            self.set_playlist_entries(playlist, &kept)?;
        }
        let albums: Vec<i64> = {
            let mut stmt = tx.prepare(ALBUMS_ONLY_OF)?;
            let rows = stmt.query_map(params![source_id], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        // A plugin may be installed again, so what was chosen of it stays.
        if !preserve_playlists {
            tx.execute(
                &format!("UPDATE mixtapes SET updated_at = ?2 WHERE id IN (SELECT mixtape_id FROM mixtape_items WHERE {COLLECTED_FROM})"),
                params![source_id, now_unix()],
            )?;
            // Their covers may be files of the facade's, which lets them go at
            // a start, once it has taken these rows away.
            tx.execute(
                &format!("INSERT OR REPLACE INTO mixtape_removed_covers(item_id, cover) SELECT id, cover FROM mixtape_items WHERE {COLLECTED_FROM} AND cover <> ''"),
                params![source_id],
            )?;
            tx.execute(&format!("DELETE FROM mixtape_items WHERE {COLLECTED_FROM}"), params![source_id])?;
        }
        tx.execute("DELETE FROM playlists WHERE source_id = ?1", params![source_id])?;
        tx.execute(&format!("DELETE FROM play_events WHERE source_id = ?1 OR track_id IN ({tracks_of})"), params![source_id])?;
        let genres: Vec<i64> = {
            let mut stmt = tx.prepare(&format!("SELECT DISTINCT genre_id FROM track_genres WHERE track_id IN ({tracks_of})"))?;
            let rows = stmt.query_map(params![source_id], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        tx.execute(&format!("DELETE FROM track_genres WHERE track_id IN ({tracks_of})"), params![source_id])?;
        tx.execute(&format!("DELETE FROM track_composers WHERE track_id IN ({tracks_of})"), params![source_id])?;
        tx.execute(&format!("DELETE FROM track_works WHERE track_id IN ({tracks_of})"), params![source_id])?;
        tx.execute(&format!("DELETE FROM track_credits WHERE track_id IN ({tracks_of})"), params![source_id])?;
        // A genre only its tracks had leaves with them.
        {
            let mut delete = tx.prepare("DELETE FROM genres WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM track_genres WHERE genre_id = ?1)")?;
            for genre in genres {
                delete.execute(params![genre])?;
            }
        }
        tx.execute(&format!("DELETE FROM audio_features WHERE track_id IN ({tracks_of})"), params![source_id])?;
        tx.execute(&format!("DELETE FROM scanned_files WHERE track_id IN ({tracks_of})"), params![source_id])?;
        // What was laid over its records goes with them, whether or not
        // the source row stays for a playlist's sake.
        tx.execute("DELETE FROM source_overlay WHERE source_id = ?1", params![source_id])?;
        tx.execute(&format!("DELETE FROM tracks WHERE id IN ({tracks_of})"), params![source_id])?;
        {
            let mut delete = tx.prepare("DELETE FROM albums WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM tracks WHERE album_id = ?1)")?;
            for album in albums {
                delete.execute(params![album])?;
            }
        }
        tx.execute("DELETE FROM roots WHERE source_id = ?1", params![source_id])?;
        if preserve_playlists {
            tx.execute("UPDATE sources SET reachable = 0 WHERE id = ?1", params![source_id])?;
            tx.execute("UPDATE tracks SET reachable = 0 WHERE source_id = ?1", params![source_id])?;
            tx.execute("DELETE FROM sources WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM tracks WHERE source_id = ?1)
                AND NOT EXISTS (SELECT 1 FROM playlist_tracks WHERE source_id = ?1)", params![source_id])?;
        } else {
            tx.execute("DELETE FROM sources WHERE id = ?1", params![source_id])?;
        }
        // The credits only it carried name nobody now.
        self.db.execute(
            "DELETE FROM credit_parts WHERE credit NOT IN
                 (SELECT trim(artist) FROM tracks UNION SELECT trim(album_credit) FROM tracks
                  UNION SELECT trim(album_artist) FROM albums)",
            [],
        )?;
        self.match_credits()?;
        self.rebuild_rollups()?;
        tx.finish()
    }
}

/// Records every track of which is the source's: they go with it. A record
/// that also holds tracks of another source stays.
const ALBUMS_ONLY_OF: &str = "SELECT DISTINCT t.album_id FROM tracks t
     WHERE t.source_id = ?1 AND t.album_id IS NOT NULL
       AND NOT EXISTS (SELECT 1 FROM tracks o WHERE o.album_id = t.album_id AND o.source_id <> ?1)";

/// The source's tracks in playlists that are not its own.
const ENTRIES_IN_OTHERS: &str = "SELECT pt.playlist_id FROM playlist_tracks pt
     JOIN playlists p ON p.id = pt.playlist_id
     WHERE p.source_id <> ?1
       AND (pt.source_id = ?1 OR pt.track_id IN (SELECT id FROM tracks WHERE source_id = ?1))";

/// The items of my collections that are a server's. They name it by provider
/// and instance, not by its row, so this is asked while the row is there.
const COLLECTED_FROM: &str = "origin = 'server'
     AND (provider, instance) = (SELECT provider, instance FROM sources WHERE id = ?1)";

#[cfg(test)]
mod tests;
