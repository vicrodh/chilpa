//! What a plugin may read of the library: tracks and records matched by
//! name or listed by a query. Never a path, and never what the listener
//! does with the music (plays, stars, tags, dates added).
//!
//! "The library" here is the computer's folders and the media servers that
//! are on. A record the library holds twice, on disk and on a server, is
//! listed once, whatever the "Group album versions" setting says: the copy
//! that can play wins, the one on this computer first (`VersionCatalog`).

use super::query::{parse_grouped, Field, Node, Values};
use super::{Filter, Library, TrackOrder};
use rusqlite::{params_from_iter, types::Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// A track as a plugin sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryRow {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: Option<i64>,
    pub year: Option<i64>,
    pub genres: Vec<String>,
    /// "local", or the server's label.
    pub origin: String,
    pub duration_ms: u64,
    pub isrc: Option<String>,
    pub codec: Option<String>,
    pub bits: Option<u16>,
    pub rate: Option<u32>,
}

/// A record as a plugin sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryAlbum {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub year: Option<i64>,
    pub genres: Vec<String>,
    /// Its tracks that can play.
    pub tracks: usize,
    /// "local", or the server's label.
    pub origin: String,
}

/// One item a plugin asks the library for.
#[derive(Clone, Copy, Debug, Default)]
pub struct MatchItem<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    pub isrc: &'a str,
}

/// Fields a plugin may filter on. Plays, ratings, tags, dates added and
/// quality would let it count what the listener does.
pub const PLUGIN_FIELDS: &[Field] = &[
    Field::Genre, Field::ExactGenre, Field::Year, Field::Artist, Field::Composer, Field::Album,
    Field::Title, Field::Label, Field::Type, Field::Words, Field::Text,
];

/// The longest query a plugin may send, in bytes.
pub const QUERY_BYTES: usize = 1_000;
/// The most rows one page carries.
pub const PAGE: usize = 500;
/// The most library names one genre a plugin writes may stand for.
const GENRE_NAMES: usize = 200;

/// A track a plugin may be given: present, able to play now, from the
/// folders or a server that is on.
const PLAYABLE: &str = "t.present = 1 AND t.reachable = 1 AND s.enabled = 1 AND s.kind IN ('local', 'server')";

const ROW: &str = "SELECT t.id, t.title, t.artist, coalesce(a.title, ''), t.album_id,
    CASE WHEN t.album_id IS NULL THEN t.release_year ELSE a.year END,
    (SELECT group_concat(g.name, char(31)) FROM track_genres tg JOIN genres g ON g.id = tg.genre_id WHERE tg.track_id = t.id),
    CASE WHEN s.kind = 'local' THEN 'local' ELSE coalesce(nullif(s.label, ''), s.instance) END,
    t.duration_ms, t.isrc, t.codec, t.bit_depth, t.sample_rate_hz, t.external_id, s.kind = 'local'
    FROM tracks t JOIN sources s ON s.id = t.source_id LEFT JOIN albums a ON a.id = t.album_id";

/// Reads a plugin's query and refuses any field outside `PLUGIN_FIELDS`.
pub fn plugin_query(text: &str) -> Result<Node, String> {
    if text.len() > QUERY_BYTES {
        return Err("The query is too long.".into());
    }
    let node = parse_grouped(text).map_err(|e| e.to_string())?;
    if allowed(&node) { Ok(node) } else { Err("This filter is not available to plugins.".into()) }
}

fn allowed(node: &Node) -> bool {
    match node {
        Node::Group(node) | Node::Not(node) => allowed(node),
        Node::All(nodes) | Node::Any(nodes) => nodes.iter().all(allowed),
        Node::Is(field, values) => PLUGIN_FIELDS.contains(field) && !matches!(values, Values::Within(_)),
    }
}

/// Lowercase words, without punctuation: "Thrash-Metal" is "thrash metal".
fn words(text: &str) -> String {
    text.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn contains_words(name: &str, wanted: &str) -> bool {
    !wanted.is_empty() && format!(" {name} ").contains(&format!(" {wanted} "))
}

fn split(joined: Option<String>) -> Vec<String> {
    joined.map(|s| s.split('\u{1f}').map(str::to_owned).collect()).unwrap_or_default()
}

impl Library {
    /// A model writes genres as words ("metal"); a library tags them its
    /// own way ("Heavy Metal", "Thrash Metal"). A genre a plugin writes
    /// stands for every genre of the library whose name holds its words.
    fn widen_genres(&self, node: &Node) -> rusqlite::Result<Node> {
        fn has_genre(node: &Node) -> bool {
            match node {
                Node::Group(inner) | Node::Not(inner) => has_genre(inner),
                Node::All(nodes) | Node::Any(nodes) => nodes.iter().any(has_genre),
                Node::Is(field, _) => *field == Field::Genre,
            }
        }
        fn walk(node: &Node, known: &[(String, String)]) -> Node {
            match node {
                Node::Group(inner) => Node::Group(Box::new(walk(inner, known))),
                Node::Not(inner) => Node::Not(Box::new(walk(inner, known))),
                Node::All(nodes) => Node::All(nodes.iter().map(|n| walk(n, known)).collect()),
                Node::Any(nodes) => Node::Any(nodes.iter().map(|n| walk(n, known)).collect()),
                Node::Is(Field::Genre, Values::Any(asked)) => {
                    let mut out: Vec<String> = asked.clone();
                    for wanted in asked.iter().map(|g| words(g)) {
                        out.extend(known.iter().filter(|(name, _)| contains_words(name, &wanted)).take(GENRE_NAMES).map(|(_, n)| n.clone()));
                    }
                    out.sort_by_key(|n| n.to_lowercase());
                    out.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
                    Node::Is(Field::ExactGenre, Values::Any(out))
                }
                other => other.clone(),
            }
        }
        if !has_genre(node) { return Ok(node.clone()); }
        let mut stmt = self.db.prepare("SELECT name FROM genres")?;
        let known: Vec<(String, String)> = stmt.query_map([], |r| r.get::<_, String>(0))?
            .map(|name| name.map(|n| (words(&n), n))).collect::<rusqlite::Result<_>>()?;
        Ok(walk(node, &known))
    }

    /// Every library track a query keeps, in shelf order, one edition of
    /// each record, and only what can play.
    pub(crate) fn library_ids(&self, query: Option<&Node>) -> rusqlite::Result<Vec<i64>> {
        let filter = Filter { query: query.map(|q| self.widen_genres(q)).transpose()?, ..Default::default() };
        let snapshot = self.browse_ids(&filter, TrackOrder::Artist)?;
        let mut stmt = self.db.prepare(&format!("SELECT t.id FROM tracks t JOIN sources s ON s.id = t.source_id WHERE {PLAYABLE}"))?;
        let playable: HashSet<i64> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        let catalog = self.version_catalog()?;
        let mut ids: Vec<i64> = snapshot.ids.into_iter().filter(|id| playable.contains(id)).collect();
        let mut seen = HashSet::new();
        let albums: Vec<i64> = ids.iter().filter_map(|id| catalog.track(*id).map(|(album, _)| album)).filter(|album| seen.insert(*album)).collect();
        let chosen: HashSet<i64> = catalog.collapse(&albums).into_iter().collect();
        ids.retain(|id| catalog.track(*id).is_none_or(|(album, _)| chosen.contains(&album)));
        Ok(ids)
    }

    /// The rows of these tracks, in their order. Callers pass ids that
    /// `library_ids` or a match gave.
    pub fn rows_by_id(&self, ids: &[i64]) -> rusqlite::Result<Vec<LibraryRow>> {
        let mut found: HashMap<i64, LibraryRow> = HashMap::new();
        for chunk in ids.chunks(PAGE) {
            let marks = vec!["?"; chunk.len()].join(",");
            let mut stmt = self.db.prepare(&format!("{ROW} WHERE t.id IN ({marks})"))?;
            let rows = stmt.query_map(params_from_iter(chunk.iter().map(|id| Value::Integer(*id))), |r| {
                let local: bool = r.get(14)?;
                let codec: Option<String> = r.get(10)?;
                let path: String = r.get(13)?;
                // A file's extension says its format when the scan kept no codec.
                let codec = codec.or_else(|| local.then(|| Path::new(&path).extension().and_then(|e| e.to_str()).map(str::to_lowercase)).flatten());
                Ok(LibraryRow {
                    id: r.get(0)?, title: r.get(1)?, artist: r.get::<_, Option<String>>(2)?.unwrap_or_default(), album: r.get(3)?,
                    album_id: r.get(4)?, year: r.get(5)?, genres: split(r.get(6)?), origin: r.get(7)?,
                    duration_ms: r.get::<_, i64>(8)?.max(0) as u64, isrc: r.get(9)?, codec, bits: r.get(11)?, rate: r.get(12)?,
                })
            })?;
            for row in rows {
                let row = row?;
                found.insert(row.id, row);
            }
        }
        Ok(ids.iter().filter_map(|id| found.remove(id)).collect())
    }

    fn albums_of(&self, ids: &[i64], tracks: &HashMap<i64, usize>) -> rusqlite::Result<Vec<LibraryAlbum>> {
        let catalog = self.version_catalog()?;
        let mut out = Vec::with_capacity(ids.len());
        let mut stmt = self.db.prepare("SELECT a.title, coalesce(nullif(a.album_artist, ''), (SELECT t.artist FROM tracks t WHERE t.album_id = a.id ORDER BY t.id LIMIT 1), ''), a.year,
            (SELECT group_concat(name, char(31)) FROM (SELECT DISTINCT g.name FROM tracks t JOIN track_genres tg ON tg.track_id = t.id JOIN genres g ON g.id = tg.genre_id WHERE t.album_id = a.id ORDER BY g.name))
            FROM albums a WHERE a.id = ?1")?;
        for id in ids {
            let Some(version) = catalog.versions.get(id) else { continue };
            let (title, artist, year, genres) = stmt.query_row([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, Option<String>>(3)?)))?;
            let origin = if version.local { "local".to_string() } else { version.source_label.clone() };
            out.push(LibraryAlbum { id: *id, title, artist, year, genres: split(genres), tracks: tracks.get(id).copied().unwrap_or(version.tracks), origin });
        }
        Ok(out)
    }

    /// One page of the library's tracks that `query` keeps, and how many
    /// there are in all.
    pub fn list_tracks(&self, query: Option<&Node>, after: usize, limit: usize) -> rusqlite::Result<(Vec<LibraryRow>, usize)> {
        let ids = self.library_ids(query)?;
        let page: Vec<i64> = ids.iter().skip(after).take(limit.clamp(1, PAGE)).copied().collect();
        Ok((self.rows_by_id(&page)?, ids.len()))
    }

    /// One page of the library's records that `query` keeps, in shelf
    /// order, each with the number of its tracks that can play.
    pub fn list_albums(&self, query: Option<&Node>, after: usize, limit: usize) -> rusqlite::Result<(Vec<LibraryAlbum>, usize)> {
        let ids = self.library_ids(query)?;
        let catalog = self.version_catalog()?;
        let mut order = Vec::new();
        let mut tracks: HashMap<i64, usize> = HashMap::new();
        for album in ids.iter().filter_map(|id| catalog.track(*id).map(|(album, _)| album)) {
            let count = tracks.entry(album).or_insert(0);
            if *count == 0 { order.push(album); }
            *count += 1;
        }
        let page: Vec<i64> = order.iter().skip(after).take(limit.clamp(1, PAGE)).copied().collect();
        Ok((self.albums_of(&page, &tracks)?, order.len()))
    }

    /// Up to `limit` library tracks for each item, in the items' order: by
    /// ISRC, then by the words of its title and artist. Another edition of a
    /// record already offered is not offered again.
    pub fn match_tracks(&self, items: &[MatchItem], limit: usize) -> rusqlite::Result<Vec<Vec<LibraryRow>>> {
        let limit = limit.clamp(1, 5);
        let catalog = self.version_catalog()?;
        let mut by_isrc = self.db.prepare(&format!(
            "SELECT t.id FROM tracks t JOIN sources s ON s.id = t.source_id WHERE t.isrc = ?1 COLLATE NOCASE AND {PLAYABLE} ORDER BY t.id LIMIT 20"))?;
        let mut by_words = self.db.prepare(&format!(
            "SELECT t.id FROM (SELECT rowid AS id, rank AS score FROM track_search WHERE track_search MATCH ?1 ORDER BY rank LIMIT 200) m
             JOIN tracks t ON t.id = m.id JOIN sources s ON s.id = t.source_id WHERE {PLAYABLE} ORDER BY m.score LIMIT 40"))?;
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            let mut ids: Vec<i64> = Vec::new();
            if !item.isrc.trim().is_empty() {
                ids.extend(by_isrc.query_map([item.isrc.trim()], |r| r.get::<_, i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?);
            }
            let mut words_of = |text: &str| -> rusqlite::Result<Vec<i64>> {
                match super::fts_query(text) {
                    Some(query) => by_words.query_map([query], |r| r.get(0))?.collect(),
                    None => Ok(Vec::new()),
                }
            };
            let mut found = words_of(&format!("{} {}", item.title, item.artist))?;
            // "Song (feat. Someone)" by "Band & Someone" finds nothing with
            // every word; its title alone still does, ranked by its artist below.
            if found.is_empty() && !item.artist.trim().is_empty() { found = words_of(item.title)?; }
            for id in found { if !ids.contains(&id) { ids.push(id); } }
            let mut seen = HashSet::new();
            let albums: Vec<i64> = ids.iter().filter_map(|id| catalog.track(*id).map(|(album, _)| album)).filter(|a| seen.insert(*a)).collect();
            let chosen: HashSet<i64> = catalog.collapse(&albums).into_iter().collect();
            ids.retain(|id| catalog.track(*id).is_none_or(|(album, _)| chosen.contains(&album)));
            let mut rows = self.rows_by_id(&ids)?;
            let isrc = item.isrc.trim().to_lowercase();
            let (title, artist) = (words(item.title), words(item.artist));
            let closeness = |row: &LibraryRow| {
                let same_isrc = !isrc.is_empty() && row.isrc.as_deref().is_some_and(|i| i.to_lowercase() == isrc);
                let credit = words(&row.artist);
                let by = if artist.is_empty() { 1 } else if credit == artist { 3 } else if contains_words(&credit, &artist) || contains_words(&artist, &credit) { 2 } else { 0 };
                (!same_isrc, std::cmp::Reverse(by), words(&row.title) != title)
            };
            rows.sort_by_key(closeness);
            rows.truncate(limit);
            out.push(rows);
        }
        Ok(out)
    }

    /// The library's record named `title` by `artist`, one per item, in
    /// their order: the edition that can play, the one on this computer
    /// first.
    pub fn match_albums(&self, items: &[(&str, &str)]) -> rusqlite::Result<Vec<Option<LibraryAlbum>>> {
        let catalog = self.version_catalog()?;
        let mut playable = self.db.prepare(&format!(
            "SELECT count(*) FROM tracks t JOIN sources s ON s.id = t.source_id WHERE t.album_id = ?1 AND {PLAYABLE}"))?;
        let mut out = Vec::with_capacity(items.len());
        for (title, artist) in items {
            let found = match catalog.best_of(title, artist) {
                Some(id) => {
                    let tracks: i64 = playable.query_row([id], |r| r.get(0))?;
                    if tracks > 0 { self.albums_of(&[id], &HashMap::from([(id, tracks as usize)]))?.pop() } else { None }
                }
                None => None,
            };
            out.push(found);
        }
        Ok(out)
    }

    /// Whether a track of the library can go into a playlist now: present,
    /// able to play, from the folders or a server that is on.
    pub fn is_available_library_track(&self, id: i64) -> rusqlite::Result<bool> {
        self.db.query_row(&format!("SELECT EXISTS(SELECT 1 FROM tracks t JOIN sources s ON s.id = t.source_id WHERE t.id = ?1 AND {PLAYABLE})"), [id], |r| r.get(0))
    }
}
