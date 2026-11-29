//! Tags to a file and back, for a backup or another machine.
//!
//! A track is named by its source (provider and instance) and the id it has
//! there, a path for a local file, so it is found again after a rescan or on
//! a new library. A record is named by one of its tracks. Lists are named by
//! the tags they read. What cannot be found on import is counted and left.

use super::{SourceItem, TagRule, GROUPS};
use crate::store::Library;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

const FORMAT: i64 = 1;

/// What an import did: tags made or reused, links written, targets missing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub tags: usize,
    pub links: usize,
    pub missing: usize,
}

impl Library {
    pub fn export_tags(&self) -> rusqlite::Result<Value> {
        let mut tags = Vec::new();
        for tag in self.tags()? {
            let mut tracks = self.db.prepare(
                "SELECT s.provider, s.instance, t.external_id FROM track_tags x
                 JOIN tracks t ON t.id = x.track_id JOIN sources s ON s.id = t.source_id
                 WHERE x.tag_id = ?1 ORDER BY t.id",
            )?;
            let tracks: Vec<Value> = tracks
                .query_map([tag.id], |r| Ok(json!({"provider": r.get::<_, String>(0)?, "instance": r.get::<_, String>(1)?, "external_id": r.get::<_, String>(2)?})))?
                .collect::<rusqlite::Result<_>>()?;
            let mut albums = self.db.prepare(
                "SELECT s.provider, s.instance, t.external_id FROM album_tags a
                 JOIN tracks t ON t.id = (SELECT min(id) FROM tracks WHERE album_id = a.album_id)
                 JOIN sources s ON s.id = t.source_id
                 WHERE a.tag_id = ?1 ORDER BY a.album_id",
            )?;
            let albums: Vec<Value> = albums
                .query_map([tag.id], |r| Ok(json!({"provider": r.get::<_, String>(0)?, "instance": r.get::<_, String>(1)?, "external_id": r.get::<_, String>(2)?})))?
                .collect::<rusqlite::Result<_>>()?;
            let mut items = self.db.prepare("SELECT source, kind, external_id, isrc FROM source_tags WHERE tag_id = ?1 ORDER BY source, kind, external_id")?;
            let items: Vec<Value> = items
                .query_map([tag.id], |r| Ok(json!({"source": r.get::<_, String>(0)?, "kind": r.get::<_, String>(1)?, "identity": r.get::<_, String>(2)?, "isrc": r.get::<_, Option<String>>(3)?})))?
                .collect::<rusqlite::Result<_>>()?;
            tags.push(json!({"name": tag.name, "group": tag.group, "word_key": tag.word_key, "tracks": tracks, "albums": albums, "items": items}));
        }
        let names: std::collections::HashMap<i64, String> = self.tags()?.into_iter().map(|tag| (tag.id, tag.name)).collect();
        let named = |ids: &[i64]| ids.iter().filter_map(|id| names.get(id).cloned()).collect::<Vec<_>>();
        let lists: Vec<Value> = self
            .tag_lists()?
            .into_iter()
            .map(|list| json!({"name": list.name, "all_of": named(&list.rule.all_of), "any_of": named(&list.rule.any_of),
                               "none_of": named(&list.rule.none_of), "minutes": list.minutes, "per_artist": list.per_artist}))
            .collect();
        Ok(json!({"chilpa_tags": FORMAT, "tags": tags, "lists": lists}))
    }

    pub fn import_tags(&self, doc: &Value) -> rusqlite::Result<Imported> {
        if doc["chilpa_tags"].as_i64() != Some(FORMAT) {
            return Err(rusqlite::Error::InvalidParameterName("not a tags file".into()));
        }
        let tx = self.own_transaction()?;
        let mut done = Imported::default();
        let find = |entry: &Value| -> rusqlite::Result<Option<(i64, Option<i64>)>> {
            self.db
                .query_row(
                    "SELECT t.id, t.album_id FROM tracks t JOIN sources s ON s.id = t.source_id
                     WHERE s.provider = ?1 AND s.instance = ?2 AND t.external_id = ?3",
                    params![entry["provider"].as_str().unwrap_or(""), entry["instance"].as_str().unwrap_or(""), entry["external_id"].as_str().unwrap_or("")],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
        };
        for tag in doc["tags"].as_array().into_iter().flatten() {
            let name = tag["name"].as_str().unwrap_or("");
            let group = tag["group"].as_str().filter(|group| GROUPS.contains(group)).unwrap_or("mine");
            let id = match tag["word_key"].as_str() {
                Some(key) => self.word_tag(key, name, group)?,
                None => match self.create_tag(name, group) {
                    Ok(id) => id,
                    Err(_) => continue,
                },
            };
            done.tags += 1;
            for entry in tag["tracks"].as_array().into_iter().flatten() {
                match find(entry)? {
                    Some((track, _)) => done.links += self.tag_tracks(id, &[track], true, "hand")?,
                    None => done.missing += 1,
                }
            }
            for entry in tag["albums"].as_array().into_iter().flatten() {
                match find(entry)? {
                    Some((_, Some(album))) => done.links += self.tag_albums(id, &[album], true, "hand")?,
                    _ => done.missing += 1,
                }
            }
            for entry in tag["items"].as_array().into_iter().flatten() {
                let item = SourceItem {
                    source: entry["source"].as_str().unwrap_or(""),
                    kind: entry["kind"].as_str().unwrap_or(""),
                    identity: entry["identity"].as_str().unwrap_or(""),
                    isrc: entry["isrc"].as_str(),
                };
                match self.tag_source_items(id, &[item], true, "hand") {
                    Ok(n) => done.links += n,
                    Err(_) => done.missing += 1,
                }
            }
        }
        let existing: Vec<String> = self.tag_lists()?.into_iter().map(|list| list.name.to_lowercase()).collect();
        for list in doc["lists"].as_array().into_iter().flatten() {
            let name = list["name"].as_str().unwrap_or("");
            if name.is_empty() || existing.contains(&name.to_lowercase()) {
                continue;
            }
            let ids = |key: &str| -> rusqlite::Result<Vec<i64>> {
                let mut out = Vec::new();
                for name in list[key].as_array().into_iter().flatten().filter_map(Value::as_str) {
                    if let Some(id) = self.tag_named(name)? {
                        out.push(id);
                    }
                }
                Ok(out)
            };
            let rule = TagRule { all_of: ids("all_of")?, any_of: ids("any_of")?, none_of: ids("none_of")? };
            if !rule.is_empty() {
                self.save_tag_list(None, name, &rule, list["minutes"].as_i64(), list["per_artist"].as_i64())?;
            }
        }
        tx.finish()?;
        Ok(done)
    }
}
