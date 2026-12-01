//! Library work runs on broker workers, never on the window thread.
use chilpa_library::store::plugin_reads::{plugin_query, LibraryAlbum, LibraryRow, MatchItem};
use chilpa_library::{Library, PlaylistEdit, PlaylistEntry, PlaylistTrackMetadata};
use serde_json::{json, Value};
use std::collections::HashSet;
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn writer() -> Result<Library, String> {
    Library::open_existing(&Library::default_path()).map_err(error)
}
pub(super) fn search(input: &Value) -> Result<Value, String> {
    let library = Library::open_read_only(&Library::default_path()).map_err(error)?;
    let text = input["text"].as_str().unwrap_or_default();
    if text.len() > 1000 {
        return Err("The search text is too long.".into());
    }
    let found = library
        .import_candidates(
            text,
            input["isrc"].as_str().unwrap_or_default(),
            input["limit"].as_u64().unwrap_or(20).clamp(1, 100) as usize,
        )
        .map_err(error)?;
    Ok(
        json!({"tracks":found.into_iter().map(|r|json!({"kind":"track","source":"local","ref":r.id.to_string(),"title":r.title,"artist":r.artist,"album":r.album,"duration_ms":r.duration_ms,"isrc":r.isrc,"available":true,"quality":{"codec":r.codec,"bits":r.bits,"rate":r.rate}})).collect::<Vec<_>>()}),
    )
}
/// The most items one match carries, and the longest field of each.
const MATCH_ITEMS: usize = 300;
const FIELD_BYTES: usize = 500;
const SEEDS: usize = 200;
const EXCLUDED: usize = 1_000;
fn reader() -> Result<Library, String> {
    Library::open_read_only(&Library::default_path()).map_err(error)
}
/// A library track as a plugin sees it: its `ref` is the track's id, which
/// `playlists.create` takes back with `source` "local", on disk or on a
/// server. Never a path, never what the listener does with it.
pub(super) fn row_json(row: &LibraryRow) -> Value {
    json!({"kind":"track","source":"local","origin":row.origin,"ref":row.id.to_string(),"title":row.title,"artist":row.artist,
        "album":row.album,"album_ref":row.album_id.map(|id|id.to_string()),"year":row.year,"genres":row.genres,
        "duration_ms":row.duration_ms,"isrc":row.isrc,"available":true,
        "quality":{"codec":row.codec,"bits":row.bits,"rate":row.rate}})
}
pub(super) fn album_json(album: &LibraryAlbum) -> Value {
    json!({"kind":"album","ref":album.id.to_string(),"origin":album.origin,"title":album.title,"artist":album.artist,
        "year":album.year,"genres":album.genres,"tracks":album.tracks})
}
fn field<'a>(item: &'a Value, key: &str) -> Result<&'a str, String> {
    let text = item[key].as_str().unwrap_or_default();
    if text.len() > FIELD_BYTES { return Err("A match field is too long.".into()); }
    Ok(text)
}
fn ids(value: &Value, most: usize, what: &str) -> Result<Vec<i64>, String> {
    let list = value.as_array().map(Vec::as_slice).unwrap_or_default();
    if list.len() > most { return Err(format!("Send at most {most} {what}.")); }
    list.iter().map(|v| v.as_str().and_then(|s| s.parse::<i64>().ok()).ok_or_else(|| "Invalid library track reference.".to_string())).collect()
}
fn query(input: &Value) -> Result<Option<chilpa_library::store::query::Node>, String> {
    match input["query"].as_str().map(str::trim) {
        None | Some("") => Ok(None),
        Some(text) => plugin_query(text).map(Some),
    }
}
pub(super) fn matches(input: &Value) -> Result<Value, String> {
    let items = input["items"].as_array().filter(|v| !v.is_empty() && v.len() <= MATCH_ITEMS)
        .ok_or("Match between one and 300 items.")?;
    let limit = input["limit"].as_u64().unwrap_or(3);
    if !(1..=5).contains(&limit) { return Err("A match limit is between 1 and 5.".into()); }
    let wanted = items.iter().map(|i| Ok(MatchItem { title: field(i, "title")?, artist: field(i, "artist")?, album: field(i, "album")?, isrc: field(i, "isrc")? }))
        .collect::<Result<Vec<_>, String>>()?;
    let library = reader()?;
    if input["kind"] == "album" {
        let albums: Vec<(&str, &str)> = wanted.iter().map(|i| (i.title, i.artist)).collect();
        let found = library.match_albums(&albums).map_err(error)?;
        return Ok(json!({"results":found.iter().map(|a| a.as_ref().map(album_json)).collect::<Vec<_>>()}));
    }
    let found = library.match_tracks(&wanted, limit as usize).map_err(error)?;
    Ok(json!({"results":found.iter().map(|rows| rows.iter().map(row_json).collect::<Vec<_>>()).collect::<Vec<_>>()}))
}
pub(super) fn list(input: &Value) -> Result<Value, String> {
    let limit = input["limit"].as_u64().unwrap_or(500);
    if !(1..=500).contains(&limit) { return Err("A page holds between 1 and 500 rows.".into()); }
    let after = input["after"].as_u64().unwrap_or(0) as usize;
    let node = query(input)?;
    let library = reader()?;
    let (rows, total) = if input["kind"] == "album" {
        let (albums, total) = library.list_albums(node.as_ref(), after, limit as usize).map_err(error)?;
        (albums.iter().map(album_json).collect::<Vec<_>>(), total)
    } else {
        let (tracks, total) = library.list_tracks(node.as_ref(), after, limit as usize).map_err(error)?;
        (tracks.iter().map(row_json).collect::<Vec<_>>(), total)
    };
    let next = after + rows.len();
    Ok(json!({"rows":rows,"total":total,"next":(next < total && !rows.is_empty()).then_some(next)}))
}
pub(super) fn similar(input: &Value) -> Result<Value, String> {
    let seeds = ids(&input["seeds"], SEEDS, "seeds")?;
    let exclude: HashSet<i64> = ids(&input["exclude"], EXCLUDED, "excluded tracks")?.into_iter().collect();
    let limit = input["limit"].as_u64().unwrap_or(20);
    if !(1..=100).contains(&limit) { return Err("Ask for between 1 and 100 similar tracks.".into()); }
    let node = query(input)?;
    let library = reader()?;
    let Some((analyzed, found)) = library.similar_to(&seeds, node.as_ref(), &exclude, limit as usize).map_err(error)? else {
        return Ok(json!({"mood":false,"analyzed":0,"tracks":[]}));
    };
    let order: Vec<i64> = found.iter().map(|(id, _)| *id).collect();
    let like: std::collections::HashMap<i64, i64> = found.into_iter().collect();
    let rows = library.rows_by_id(&order).map_err(error)?;
    Ok(json!({"mood":true,"analyzed":analyzed,"tracks":rows.iter().map(|r| { let mut v = row_json(r); v["like"] = json!(like[&r.id].to_string()); v }).collect::<Vec<_>>()}))
}
pub(super) fn create(input: &Value, allowed: &HashSet<String>) -> Result<Value, String> {
    let library = writer()?;
    create_in(&library, input, allowed)
}
fn create_in(library: &Library, input: &Value, allowed: &HashSet<String>) -> Result<Value, String> {
    let tracks = input["tracks"]
        .as_array()
        .filter(|v| !v.is_empty() && v.len() <= 10000)
        .ok_or("A local import needs between one and 10000 tracks.")?;
    library
        .connection()
        .execute_batch("BEGIN IMMEDIATE")
        .map_err(error)?;
    let outcome = (|| {
        let mut entries: Vec<PlaylistEntry> = Vec::new();
        for item in tracks {
            let source = item["source"].as_str().unwrap_or_default();
            let reference = item["ref"]
                .as_str()
                .filter(|r| !r.is_empty())
                .ok_or("A track has no reference.")?;
            if source == "local" {
                let id = reference
                    .parse::<i64>()
                    .map_err(|_| "Invalid local track reference.")?;
                if !library.is_available_library_track(id).map_err(error)? {
                    return Err("A library track is no longer available.".into());
                }
                entries.extend(library.playlist_entries_for_tracks(&[id]).map_err(error)?);
            } else {
                if input["target"] != "mixed" || !allowed.contains(source) {
                    return Err("This track's source was not selected for the import.".into());
                }
                let source_id = library
                    .source_id(crate::source_opener::PROVIDER, source)
                    .map_err(error)?;
                let metadata = PlaylistTrackMetadata {
                    external_id: crate::source_opener::entry_of(source, reference),
                    title: item["title"].as_str().unwrap_or_default().into(),
                    artist: item["artist"].as_str().unwrap_or_default().into(),
                    album: item["album"].as_str().unwrap_or_default().into(),
                    duration_ms: item["duration_ms"].as_u64().unwrap_or(0),
                    codec: item["quality"]["codec"].as_str().map(str::to_owned),
                    sample_rate_hz: item["quality"]["rate"]
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok()),
                    bit_depth: item["quality"]["bits"]
                        .as_u64()
                        .and_then(|n| u16::try_from(n).ok()),
                    isrc: item["isrc"].as_str().map(str::to_owned),
                    ..Default::default()
                };
                entries.extend(
                    library
                        .cache_playlist_tracks(source_id, &[metadata])
                        .map_err(error)?,
                );
            }
        }
        let source = library.source_id("local", "default").map_err(error)?;
        let edit = PlaylistEdit {
            name: input["title"].as_str().unwrap_or_default().into(),
            description: input["description"].as_str().unwrap_or_default().into(),
            folder_id: input["folder"].as_i64().filter(|n| *n > 0),
            ..Default::default()
        };
        let id = library.create_playlist_with(source, &edit).map_err(error)?;
        library.set_playlist_entries(id, &entries).map_err(error)?;
        Ok(json!({"ref":id.to_string(),"local_id":id,"added":entries.len()}))
    })();
    match outcome {
        Ok(value) => {
            library
                .connection()
                .execute_batch("COMMIT")
                .map_err(error)?;
            Ok(value)
        }
        Err(e) => {
            let _ = library.connection().execute_batch("ROLLBACK");
            Err(e)
        }
    }
}
pub(super) fn remember_remote(input: &Value, reference: &str) -> Result<(), String> {
    let library = writer()?;
    let source = library
        .source_id(
            crate::source_opener::PROVIDER,
            input["target"].as_str().unwrap_or_default(),
        )
        .map_err(error)?;
    let id = library
        .sync_source_playlist(
            source,
            reference,
            input["title"].as_str().unwrap_or_default(),
            input["description"].as_str().unwrap_or_default(),
            None,
        )
        .map_err(error)?;
    library
        .move_playlist_to_folder(id, input["folder"].as_i64().filter(|n| *n > 0))
        .map_err(error)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_creation_is_atomic_and_local_only_refuses_remote_tracks() {
        let library = Library::in_memory().unwrap();
        let input = json!({"target":"mixed","title":"Mixed","tracks":[{"source":"source-a","ref":"track:1","title":"First"},{"source":"source-b","ref":"track:2","title":"Second"}]});
        let allowed = ["source-a".into(), "source-b".into()].into_iter().collect();
        let result = create_in(&library, &input, &allowed).unwrap();
        let id = result["local_id"].as_i64().unwrap();
        assert_eq!(library.playlist_entries(id).unwrap().len(), 2);
        let mut invalid = input.clone();
        invalid["target"] = json!("local");
        assert!(create_in(&library, &invalid, &allowed).is_err());
        assert_eq!(library.playlists().unwrap().len(), 1);
        assert!(create_in(&library, &input, &HashSet::new()).is_err());
        assert_eq!(library.playlists().unwrap().len(), 1);
    }
    #[test]
    fn a_local_playlist_takes_a_track_of_an_enabled_server_and_refuses_a_disabled_one() {
        let library = Library::in_memory().unwrap();
        let local = library.source_id("local", "default").unwrap();
        let server = library.source_id("server-a", "home").unwrap();
        let db = library.connection();
        db.execute("UPDATE sources SET kind = 'server', label = 'Home' WHERE id = ?1", [server]).unwrap();
        for (id, source, path) in [(1, local, "/m/1.flac"), (2, server, "item-2")] {
            db.execute("INSERT INTO tracks(id, source_id, external_id, title, artist, duration_ms, added_at) VALUES (?1, ?2, ?3, 'Song', 'Band', 1000, 1)", rusqlite::params![id, source, path]).unwrap();
        }
        let input = json!({"target":"local","title":"Mine","tracks":[{"source":"local","ref":"1"},{"source":"local","ref":"2"}]});
        let made = create_in(&library, &input, &HashSet::new()).unwrap();
        let entries = library.playlist_entries(made["local_id"].as_i64().unwrap()).unwrap();
        assert_eq!(entries.iter().map(|e| e.track_id).collect::<Vec<_>>(), [Some(1), Some(2)], "the order the plugin sent");
        db.execute("UPDATE sources SET enabled = 0 WHERE id = ?1", [server]).unwrap();
        assert_eq!(create_in(&library, &input, &HashSet::new()).unwrap_err(), "A library track is no longer available.");
        assert_eq!(library.playlists().unwrap().len(), 1, "nothing half written");
    }
    #[test]
    fn projections_never_carry_a_path_or_play_counts() {
        let row = LibraryRow { id: 7, title: "Song".into(), artist: "Band".into(), album: "Record".into(), album_id: Some(3), year: Some(1984),
            genres: vec!["Metal".into()], origin: "local".into(), duration_ms: 1000, isrc: None, codec: Some("flac".into()), bits: Some(16), rate: Some(44100) };
        let v = row_json(&row);
        assert!(v.get("path").is_none() && v.get("plays").is_none() && v.get("rating").is_none(), "{v}");
        assert_eq!((v["source"].as_str(), v["ref"].as_str(), v["album_ref"].as_str()), (Some("local"), Some("7"), Some("3")));
        let album = LibraryAlbum { id: 3, title: "Record".into(), artist: "Band".into(), year: None, genres: vec![], tracks: 9, origin: "Home".into() };
        let a = album_json(&album);
        assert!(a.get("path").is_none() && a.get("plays").is_none(), "{a}");
        assert_eq!(a["tracks"], 9);
    }
    #[test]
    fn oversized_requests_are_refused() {
        let item = json!({"title":"t","artist":"a"});
        let many = json!({"items": vec![item.clone(); 301]});
        assert!(matches(&many).is_err(), "301 items");
        assert!(matches(&json!({"items":[item.clone()],"limit":6})).is_err(), "a limit of 6");
        assert!(matches(&json!({"items":[{"title":"x".repeat(501)}]})).is_err(), "a field past 500 bytes");
        assert!(list(&json!({"limit":600})).is_err(), "a page of 600");
        assert!(list(&json!({"query":"plays:10.."})).is_err(), "a field that counts what the listener does");
        let seeds: Vec<String> = (0..201).map(|n| n.to_string()).collect();
        assert!(similar(&json!({"seeds":seeds})).is_err(), "201 seeds");
        assert!(similar(&json!({"seeds":["x"]})).is_err(), "a reference that is not a number");
        assert!(similar(&json!({"seeds":["1"],"limit":101})).is_err(), "101 similar tracks");
    }
}
