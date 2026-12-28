//! Occasion lists: playlists that are a rule over tags.
//!
//! The list is an ordinary playlist in its own folder, so the sidebar, the
//! queue and every playlist screen take it as it is. Its entries are
//! written by the library from the rule in `tag_lists`, again whenever a tag
//! the rule names changes, and the listener does not edit them by hand
//! (`writable = 0`). With a time or per-artist cap the pick is new each
//! time it is written; without one it is every match, in shelf order.

use super::{clean_name, rule_condition, TagRule, TAGGED};
use crate::store::{Library, PlaylistEntry};
use chilpa_models::{RemoteEntry, SourceId};
use rusqlite::{params, params_from_iter, OptionalExtension};
use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::BuildHasher;

const PREFIX: &str = "tags:list:";

/// What an item whose length the library does not know counts for against
/// a time cap.
const UNKNOWN_MS: i64 = 240_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagList {
    pub playlist_id: i64,
    pub name: String,
    pub rule: TagRule,
    pub minutes: Option<i64>,
    pub per_artist: Option<i64>,
}

struct Candidate {
    key: String,
    artist: String,
    ms: i64,
    entry: Option<PlaylistEntry>,
}

fn ids(text: &str) -> Vec<i64> {
    serde_json::from_str::<Vec<i64>>(text).unwrap_or_default()
}

fn text(ids: &[i64]) -> String {
    serde_json::to_string(ids).unwrap_or_else(|_| "[]".into())
}

fn positive(value: Option<i64>) -> Option<i64> {
    value.filter(|value| *value > 0)
}

impl Library {
    /// Every occasion list, with tags deleted since dropped from its rule.
    pub fn tag_lists(&self) -> rusqlite::Result<Vec<TagList>> {
        let known: BTreeSet<i64> = self.db.prepare("SELECT id FROM tags")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        let keep = |list: Vec<i64>| list.into_iter().filter(|tag| known.contains(tag)).collect::<Vec<_>>();
        let mut stmt = self.db.prepare(
            "SELECT l.playlist_id, p.name, l.all_of, l.any_of, l.none_of, l.minutes, l.per_artist
             FROM tag_lists l JOIN playlists p ON p.id = l.playlist_id
             ORDER BY p.name COLLATE NATURAL_ORDER, l.playlist_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?,
                r.get::<_, String>(4)?, r.get::<_, Option<i64>>(5)?, r.get::<_, Option<i64>>(6)?))
        })?;
        rows.map(|row| {
            row.map(|(playlist_id, name, all_of, any_of, none_of, minutes, per_artist)| TagList {
                playlist_id,
                name,
                rule: TagRule { all_of: keep(ids(&all_of)), any_of: keep(ids(&any_of)), none_of: keep(ids(&none_of)) },
                minutes,
                per_artist,
            })
        })
        .collect()
    }

    /// Takes a tag out of every rule.
    pub(super) fn leave_out_of_lists(&self, tag: i64) -> rusqlite::Result<()> {
        for mut list in self.tag_lists()?.into_iter().filter(|list| list.rule.names(tag)) {
            for named in [&mut list.rule.all_of, &mut list.rule.any_of, &mut list.rule.none_of] {
                named.retain(|other| *other != tag);
            }
            self.db.execute("UPDATE tag_lists SET all_of = ?2, any_of = ?3, none_of = ?4 WHERE playlist_id = ?1",
                params![list.playlist_id, text(&list.rule.all_of), text(&list.rule.any_of), text(&list.rule.none_of)])?;
        }
        Ok(())
    }

    pub fn tag_list(&self, playlist: i64) -> rusqlite::Result<Option<TagList>> {
        Ok(self.tag_lists()?.into_iter().find(|list| list.playlist_id == playlist))
    }

    /// Makes an occasion list, or changes the one behind `playlist`, and
    /// writes its entries. Returns the playlist.
    pub fn save_tag_list(&self, playlist: Option<i64>, name: &str, rule: &TagRule, minutes: Option<i64>, per_artist: Option<i64>) -> rusqlite::Result<i64> {
        let name = clean_name(name).ok_or_else(|| rusqlite::Error::InvalidParameterName("empty list name".into()))?;
        if rule.is_empty() {
            return Err(rusqlite::Error::InvalidParameterName("a list needs a tag".into()));
        }
        let tx = self.own_transaction()?;
        let existing = match playlist {
            Some(id) => tx.query_row("SELECT playlist_id FROM tag_lists WHERE playlist_id = ?1", [id], |r| r.get::<_, i64>(0)).optional()?,
            None => None,
        };
        let id = match existing {
            Some(id) => {
                tx.execute("UPDATE playlists SET name = ?2, updated_at = ?3 WHERE id = ?1", params![id, name, crate::store::now_unix()])?;
                id
            }
            None => {
                let folder = self.occasions_folder()?;
                let source = self.source_id("local", "default")?;
                let next: i64 = tx.query_row(
                    "SELECT COALESCE(max(CAST(substr(external_id, ?1) AS INTEGER)), 0) + 1 FROM playlists WHERE external_id LIKE ?2",
                    params![PREFIX.len() as i64 + 1, format!("{PREFIX}%")],
                    |r| r.get(0),
                )?;
                let id = self.create_playlist(source, &name, &format!("{PREFIX}{next}"))?;
                self.move_playlist_to_folder(id, Some(folder))?;
                tx.execute(
                    "UPDATE playlists SET writable = 0, description = ?2 WHERE id = ?1",
                    params![id, chilpa_i18n::t("Updates itself from your tags.")],
                )?;
                id
            }
        };
        tx.execute(
            "INSERT INTO tag_lists (playlist_id, all_of, any_of, none_of, minutes, per_artist)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(playlist_id) DO UPDATE SET all_of = excluded.all_of, any_of = excluded.any_of,
                 none_of = excluded.none_of, minutes = excluded.minutes, per_artist = excluded.per_artist",
            params![id, text(&rule.all_of), text(&rule.any_of), text(&rule.none_of), positive(minutes), positive(per_artist)],
        )?;
        let list = TagList { playlist_id: id, name, rule: rule.clone(), minutes: positive(minutes), per_artist: positive(per_artist) };
        self.write_tag_list(&list)?;
        tx.finish()?;
        Ok(id)
    }

    /// Writes again the lists whose rule names any of `touching`, or every
    /// list. Returns how many were written.
    pub fn rebuild_tag_lists(&self, touching: Option<&[i64]>) -> rusqlite::Result<usize> {
        let mut written = 0;
        for list in self.tag_lists()? {
            if touching.map_or(true, |tags| tags.iter().any(|tag| list.rule.names(*tag))) {
                self.write_tag_list(&list)?;
                written += 1;
            }
        }
        Ok(written)
    }

    /// How many tracks match, how many the caps keep and how long those run.
    /// Reads only: it works on a read-only connection.
    pub fn tag_list_preview(&self, rule: &TagRule, minutes: Option<i64>, per_artist: Option<i64>) -> rusqlite::Result<(usize, usize, i64)> {
        let candidates = self.tag_list_candidates(rule, positive(minutes).is_some() || positive(per_artist).is_some(), false)?;
        let matched = candidates.len();
        let picked = pick(candidates, positive(minutes), positive(per_artist));
        Ok((matched, picked.len(), picked.iter().map(|c| c.ms).sum()))
    }

    /// A playlist made by hand with the entries `playlist` has now: "save as
    /// playlist" for a list that keeps changing.
    pub fn copy_playlist(&self, playlist: i64, name: &str) -> rusqlite::Result<i64> {
        let name = clean_name(name).ok_or_else(|| rusqlite::Error::InvalidParameterName("empty list name".into()))?;
        let entries: Vec<PlaylistEntry> = self
            .db
            .prepare("SELECT track_id, source_id, external_id FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY position")?
            .query_map([playlist], |r| Ok(PlaylistEntry { track_id: r.get(0)?, source_id: r.get(1)?, external_id: r.get(2)? }))?
            .collect::<rusqlite::Result<_>>()?;
        let tx = self.own_transaction()?;
        let source = self.source_id("local", "default")?;
        let id = self.create_playlist(source, &name, "")?;
        self.set_playlist_entries(id, &entries)?;
        tx.finish()?;
        Ok(id)
    }

    fn write_tag_list(&self, list: &TagList) -> rusqlite::Result<()> {
        let capped = list.minutes.is_some() || list.per_artist.is_some();
        let picked = pick(self.tag_list_candidates(&list.rule, capped, true)?, list.minutes, list.per_artist);
        let entries: Vec<PlaylistEntry> = picked.into_iter().filter_map(|c| c.entry).collect();
        self.set_playlist_entries(list.playlist_id, &entries)
    }

    /// The folder the lists live in: the one they are in already, or one
    /// with its name, or a new one.
    fn occasions_folder(&self) -> rusqlite::Result<i64> {
        if let Some(id) = self.db.query_row(
            "SELECT p.folder_id FROM playlists p JOIN tag_lists l ON l.playlist_id = p.id
             WHERE p.folder_id IS NOT NULL ORDER BY p.id LIMIT 1",
            [],
            |r| r.get::<_, i64>(0),
        ).optional()? {
            return Ok(id);
        }
        let name = chilpa_i18n::t("Occasions");
        if let Some(id) = self.db.query_row(
            "SELECT id FROM playlist_folders WHERE name = ?1 OR name = 'Occasions' ORDER BY id LIMIT 1",
            [&name],
            |r| r.get::<_, i64>(0),
        ).optional()? {
            return Ok(id);
        }
        self.create_playlist_folder(&name, "accent")
    }

    fn tag_list_candidates(&self, rule: &TagRule, shuffled: bool, with_entries: bool) -> rusqlite::Result<Vec<Candidate>> {
        let mut out = Vec::new();
        if rule.is_empty() {
            return Ok(out);
        }
        let (condition, args) = rule_condition(rule);
        let mut stmt = self.db.prepare(&format!(
            "WITH tagged(track_id, tag_id) AS ({TAGGED})
             SELECT t.id, t.source_id, t.external_id, t.artist, t.duration_ms FROM tracks t
             JOIN sources s ON s.id = t.source_id AND s.enabled = 1
             WHERE t.present = 1 {condition}
             ORDER BY t.artist_key, t.artist COLLATE NOCASE, t.album_id, t.disc_number, t.track_number, t.title_key"
        ))?;
        let rows = stmt.query_map(params_from_iter(args), |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?))
        })?;
        for row in rows {
            let (id, source_id, external_id, artist, ms) = row?;
            out.push(Candidate {
                key: format!("track:{id}"),
                artist: artist.to_lowercase(),
                ms,
                entry: with_entries.then_some(PlaylistEntry { track_id: Some(id), source_id: Some(source_id), external_id }),
            });
        }
        // A source's track goes in as any playlist keeps one: its queue
        // entry, under the local source, so it plays from the list.
        let local = if with_entries { Some(self.source_id("local", "default")?) } else { None };
        for (source, identity) in self.tagged_source_tracks(rule)? {
            let entry = local.map(|local| PlaylistEntry {
                track_id: None,
                source_id: Some(local),
                external_id: RemoteEntry::new(SourceId::new("plugin", &source), &identity).to_entry(),
            });
            out.push(Candidate { key: format!("source:{source}:{identity}"), artist: format!("source:{source}:{identity}"), ms: UNKNOWN_MS, entry });
        }
        if shuffled {
            let state = RandomState::new();
            out.sort_by_key(|candidate| state.hash_one(&candidate.key));
        }
        Ok(out)
    }
}

/// Applies the caps in order: at most `per_artist` from one artist, and
/// stops once the time reaches `minutes`.
fn pick(candidates: Vec<Candidate>, minutes: Option<i64>, per_artist: Option<i64>) -> Vec<Candidate> {
    let limit = minutes.map(|minutes| minutes * 60_000);
    let mut by_artist: BTreeMap<String, i64> = BTreeMap::new();
    let mut total = 0;
    let mut out = Vec::new();
    for candidate in candidates {
        if limit.is_some_and(|limit| total >= limit) {
            break;
        }
        if let Some(cap) = per_artist {
            let seen = by_artist.entry(candidate.artist.clone()).or_default();
            if *seen >= cap {
                continue;
            }
            *seen += 1;
        }
        total += if candidate.ms > 0 { candidate.ms } else { UNKNOWN_MS };
        out.push(candidate);
    }
    out
}
