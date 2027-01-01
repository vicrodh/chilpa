//! Read-only work navigation. A title is grouped only with the same stated
//! composers; an unattributed title stays within its record. A track without
//! a work tag joins a work only when its title prints one before a part
//! marker ("Work: I. Part") and it has a composer; no composer is inferred.
use super::{performers::Beside, work_copies::WorkScope, Library};
use rusqlite::{params, Connection, functions::FunctionFlags};
use serde_json::{json, Value};

pub const PAGE_SIZE: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Composition {
    pub key: String,
    pub title: String,
    pub composers: Vec<String>,
    pub albums: usize,
    /// Those albums; a track on none adds nothing here.
    pub album_ids: Vec<i64>,
    pub tracks: usize,
    pub recordings: usize,
    pub duration_ms: u64,
    pub example_track: i64,
    pub sources: Vec<String>,
    /// Whether one of its tracks has a genre of the classical family asked for.
    pub classical_genre: bool,
    pub work_type: Option<String>,
    pub catalogue_number: Option<String>,
    pub composed_year: Option<i32>,
    pub instrumentation: Option<String>,
    pub has_sections: bool,
    /// Where it is on each of its albums, when that was asked for.
    pub places: Vec<Place>,
}

/// A work on one album: where it starts, and what the album holds of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub album: i64,
    pub disc: i64,
    pub number: i64,
    /// Its first track there.
    pub track: i64,
    pub tracks: usize,
    pub duration_ms: u64,
    /// The plugin that has the album; empty for the library's own.
    pub plugin: String,
    /// The source as it is shown.
    pub source: String,
}

impl Place {
    /// Counts one more track, given as a place of its own, in the place of
    /// its album. A track on no album has none.
    pub fn count(self, places: &mut Vec<Place>) {
        if self.album == 0 { return; }
        let Some(place) = places.iter_mut().find(|place| place.album == self.album) else { return places.push(self) };
        place.tracks += self.tracks;
        place.duration_ms += self.duration_ms;
        if (self.disc, self.number, self.track) < (place.disc, place.number, place.track) {
            (place.disc, place.number, place.track) = (self.disc, self.number, self.track);
        }
    }

    /// The key of what this album holds of the work, however many times it is
    /// played there: a recording key whose third part is text names the album.
    pub fn recording(&self) -> String {
        let source = if self.plugin.is_empty() { "library".to_string() } else { format!("source:{}", self.plugin) };
        json!([source, self.album, ""]).to_string()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleFacet {
    pub entity_key: String,
    pub name: String,
    pub works: usize,
    pub recordings: usize,
    pub albums: usize,
    pub roles: Vec<String>,
}

pub struct RoleCompositionPart {
    pub work_key: String,
    pub work_title: String,
    pub composers: Vec<String>,
    pub part: CompositionPart,
}

pub struct CompositionPart {
    pub id: i64,
    pub album: i64,
    pub name: String,
    pub artist: String,
    pub album_artist: String,
    pub track_title: String,
    pub disc: i64,
    pub number: i64,
    pub duration_ms: u64,
    pub source: String,
    pub year: Option<i32>,
    pub section_title: Option<String>,
    pub section_ordinal: Option<i64>,
    pub movement_number: Option<i64>,
    pub movement_total: Option<i64>,
    pub part_title: Option<String>,
    pub conductors: Vec<String>,
    pub ensembles: Vec<String>,
    pub soloists: Vec<String>,
}

fn canonical_authors(composers: &[String]) -> Vec<String> {
    let mut authors: Vec<String> = composers
        .iter()
        .map(|name| crate::classical::canonical_composer_key(name))
        .filter(|key| !key.is_empty())
        .collect();
    authors.sort();
    authors.dedup();
    authors
}

/// Work tags share an identity across composer aliases and composer-aware
/// catalogue numbers. Unattributed titles stay scoped to `unknown`.
pub fn work_key(title: &str, composers: &[String], unknown: Value) -> String {
    let authors = canonical_authors(composers);
    let trimmed = title.trim();
    if authors.is_empty() {
        return json!([trimmed.to_lowercase(), authors, unknown]).to_string();
    }
    let known = crate::classical::known_work(trimmed, composers).unwrap_or(trimmed);
    let stripped = crate::work_titles::strip_leading_composer(known, composers);
    let is_classical_author = composers.iter().any(|name| crate::classical::composer(name).is_some());
    if is_classical_author || crate::work_titles::has_catalogue(stripped) {
        if let Some(cat) = crate::classical::catalogue_identity(stripped, composers) {
            return json!(["cat", cat, authors]).to_string();
        }
    }
    json!([known.to_lowercase(), authors, Value::Null]).to_string()
}

/// Upgrades a persisted work key whose composer entries used raw lowercase
/// names (or legacy title-keyed format) to canonical composer and catalogue keys.
pub fn canonical_work_key(key: &str) -> String {
    let Ok(Value::Array(mut parts)) = serde_json::from_str::<Value>(key) else {
        return key.to_string();
    };
    if parts.len() != 3 { return key.to_string(); }
    let strings = |value: &Value| {
        value.as_array().and_then(|list| list.iter().map(|v| v.as_str().map(str::to_string)).collect::<Option<Vec<_>>>())
    };
    let Some(first) = parts[0].as_str().map(str::to_string) else { return key.to_string(); };
    if first == "cat" && parts[1].is_string() {
        if let Some(authors) = strings(&parts[2]) {
            return json!(["cat", parts[1], canonical_authors(&authors)]).to_string();
        }
        return key.to_string();
    }
    let Some(authors) = strings(&parts[1]) else {
        return key.to_string();
    };
    let title = crate::classical::known_work(&first, &authors).map_or(first, str::to_string);
    work_key(&title, &authors, parts.pop().unwrap_or(Value::Null))
}

pub(crate) fn register(db: &Connection) -> rusqlite::Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    db.create_scalar_function("chilpa_work_sort", 1, flags, |ctx| Ok(ctx.get::<String>(0)?.to_lowercase()))?;
    db.create_scalar_function("chilpa_part_ordinal", 1, flags, |ctx| {
        Ok(crate::work_titles::top_level_part_ordinal(&ctx.get::<String>(0)?).map(i64::from))
    })?;
    db.create_scalar_function("chilpa_composer_key", 1, flags, |ctx| {
        Ok(crate::classical::canonical_composer_key(&ctx.get::<String>(0)?))
    })?;
    db.create_scalar_function("chilpa_title_work", 3, flags, |ctx| {
        let title: String = ctx.get(0)?;
        let authors: String = ctx.get(1)?;
        let classical_flag: i64 = ctx.get(2)?;
        if classical_flag == 0 {
            let Some(work) = crate::work_titles::work_of_part(&title) else { return Ok(String::new()); };
            let authors: Vec<String> = serde_json::from_str(&authors).map_err(|error| rusqlite::Error::UserFunctionError(Box::new(error)))?;
            if authors.iter().all(|name| name.trim().is_empty()) { return Ok(String::new()); }
            return Ok(crate::work_titles::strip_leading_composer(work, &authors).to_string());
        }
        let authors: Vec<String> = serde_json::from_str(&authors).map_err(|error| rusqlite::Error::UserFunctionError(Box::new(error)))?;
        Ok(crate::work_titles::work_from_title_classical(&title, &authors, true).unwrap_or_default())
    })?;
    db.create_scalar_function("chilpa_work_base", 2, flags, |ctx| {
        let work: String = ctx.get(0)?;
        let classical_flag: i64 = ctx.get(1)?;
        Ok(crate::work_titles::work_without_section(&work, classical_flag != 0).to_string())
    })?;
    db.create_scalar_function("chilpa_known_work", 2, flags, |ctx| {
        let title: String = ctx.get(0)?;
        if title.is_empty() { return Ok(title); }
        let authors: String = ctx.get(1)?;
        let authors: Vec<String> = serde_json::from_str(&authors).map_err(|error| rusqlite::Error::UserFunctionError(Box::new(error)))?;
        Ok(crate::classical::known_work(&title, &authors).map_or(title, str::to_string))
    })?;
    db.create_scalar_function("chilpa_work_section_ordinal", 2, flags, |ctx| {
        let work: String = ctx.get(0)?;
        let classical_flag: i64 = ctx.get(1)?;
        if classical_flag == 0 { return Ok(None); }
        Ok(crate::work_titles::split_work_section(&work).map(|(_, ord)| i64::from(ord)))
    })?;
    db.create_scalar_function("chilpa_work_key", 3, flags, |ctx| {
        let authors: String = ctx.get(1)?;
        let authors: Vec<String> = serde_json::from_str(&authors).map_err(|error| rusqlite::Error::UserFunctionError(Box::new(error)))?;
        Ok(work_key(&ctx.get::<String>(0)?, &authors, json!(ctx.get::<i64>(2)?)))
    })?;
    db.create_scalar_function("chilpa_choose_title", 2, flags, |ctx| {
        let titles_json: String = ctx.get(0)?;
        let authors_json: String = ctx.get(1)?;
        let titles: Vec<String> = serde_json::from_str(&titles_json).map_err(|error| rusqlite::Error::UserFunctionError(Box::new(error)))?;
        let authors: Vec<String> = serde_json::from_str(&authors_json).map_err(|error| rusqlite::Error::UserFunctionError(Box::new(error)))?;
        let mut counts = std::collections::HashMap::<String, usize>::new();
        for title in &titles {
            let stripped = crate::work_titles::strip_leading_composer(title.trim(), &authors).trim();
            let chosen = if stripped.is_empty() { title.trim() } else { stripped };
            if !chosen.is_empty() { *counts.entry(chosen.to_string()).or_insert(0) += 1; }
        }
        Ok(crate::work_titles::choose_display_title(counts.iter().map(|(t, c)| (t.as_str(), *c))))
    })
}

// Display credits stay separate from the normalized comparison key. Unknown
// authors cannot make unrelated records share an identity. `works_in` puts the
// blacklist's condition where `/* shown */` stands, or nothing. The first two
// steps are materialized: SQLite would otherwise read a track's composers and
// work out its title again for every expression that names them.
pub(super) const WORKS: &str = "WITH classical_tracks(track_id) AS (
    SELECT DISTINCT tg.track_id FROM track_genres tg
    JOIN genres g ON g.id = tg.genre_id
    WHERE g.name IN (SELECT value FROM json_each(?3))
), tagged AS MATERIALIZED (
    SELECT t.id, t.album_id, t.title AS track_title, coalesce(t.release_disc, t.disc_number, 0) AS disc,
        coalesce(t.track_number, 0) AS number,
        coalesce(nullif(trim(coalesce(rw.title, '')), ''), trim(coalesce(t.work, ''))) AS work,
        t.artist, t.duration_ms,
        CASE WHEN s.provider = 'local' THEN '' ELSE coalesce(nullif(s.label, ''), s.provider) END AS source,
        (SELECT json_group_array(name) FROM (SELECT c.name FROM composers c
            JOIN track_composers tc ON tc.composer_id = c.id
            WHERE tc.track_id = t.id ORDER BY c.name COLLATE NATURAL_ORDER, c.id)) AS composers,
        t.id IN (SELECT track_id FROM classical_tracks) AS classical,
        (t.id IN (SELECT track_id FROM classical_tracks)
            OR EXISTS (SELECT 1 FROM track_composers tc JOIN composers c ON c.id = tc.composer_id
                WHERE tc.track_id = t.id AND c.classical = 1)) AS classical_work,
        coalesce(nullif(rw.work_type, ''), nullif(t.work_type, '')) AS work_type,
        coalesce(nullif(rw.catalogue_number, ''), nullif(rw.opus, ''), nullif(t.opus, '')) AS catalogue_number,
        rw.composed_year AS composed_year,
        nullif(rw.instrumentation, '') AS instrumentation,
        CASE WHEN tw.section_work_id IS NOT NULL OR trim(coalesce(t.section, '')) <> '' THEN 1 ELSE 0 END AS has_section,
        coalesce(nullif(sw.title, ''), nullif(trim(coalesce(t.section, '')), '')) AS section_title,
        tw.section_ordinal AS section_ordinal,
        coalesce(tw.movement_number, t.movement_number) AS movement_number,
        coalesce(tw.movement_total, t.movement_total) AS movement_total,
        coalesce(nullif(tw.part_title, ''), nullif(trim(coalesce(t.movement, '')), '')) AS part_title
    FROM tracks t
    JOIN sources s ON s.id = t.source_id
    LEFT JOIN track_works tw ON tw.track_id = t.id AND tw.ordinal = 0
    LEFT JOIN works rw ON rw.id = tw.root_work_id
    LEFT JOIN works sw ON sw.id = tw.section_work_id
    WHERE t.present = 1 AND s.enabled = 1/* shown */ AND (trim(coalesce(t.work, '')) <> '' OR tw.track_id IS NOT NULL
        OR (instr(t.title, ': ') > 0 OR instr(t.title, ' - ') > 0 OR instr(t.title, ' – ') > 0 OR instr(t.title, ' — ') > 0
            OR t.id IN (SELECT track_id FROM classical_tracks))
            AND EXISTS (SELECT 1 FROM track_composers tc WHERE tc.track_id = t.id))
), credited AS MATERIALIZED (
    SELECT id, album_id, track_title, disc, number,
        chilpa_known_work(CASE WHEN work <> '' THEN chilpa_work_base(work, classical_work) ELSE chilpa_title_work(track_title, composers, classical) END, composers) AS title,
        artist, duration_ms, source, composers, classical,
        work_type, catalogue_number, composed_year, instrumentation, has_section,
        section_title,
        coalesce(section_ordinal, CASE WHEN work <> '' THEN chilpa_work_section_ordinal(work, classical_work) END) AS section_ordinal,
        movement_number, movement_total, part_title
    FROM tagged
), identified AS (
    SELECT *, chilpa_work_key(title, composers, coalesce(album_id, -id)) AS work_key
    FROM credited WHERE title <> ''
) ";

// A local album holds one recording per run of parts: the part ordinal
// starting again at 1 after a higher one opens the next. This is the rule
// `assign_recording_runs` applies to the recordings page. A part without an
// ordinal never opens a run; the first part of an album always does. A part's
// run is how many opened up to it, so a filter that leaves some parts out
// still counts the recording.
const RUNS: &str = ", sequenced AS (
    SELECT id, album_id, title, duration_ms, source, composers, classical, work_key,
        work_type, catalogue_number, composed_year, instrumentation, has_section,
        coalesce(album_id, -id) AS recording_album, disc, number,
        coalesce(section_ordinal, movement_number, chilpa_part_ordinal(track_title)) AS ord
    FROM identified
), turns AS MATERIALIZED (
    SELECT work_key, recording_album, disc, number, id FROM (
        SELECT work_key, recording_album, disc, number, id, ord,
            lag(ord) OVER (PARTITION BY work_key, recording_album ORDER BY disc, number, id) AS previous_ordinal
        FROM sequenced WHERE ord IS NOT NULL
    ) WHERE ord = 1 AND previous_ordinal > 1
) ";

const CONDITION: &str = " WHERE (?1 = '' OR EXISTS (SELECT 1 FROM json_each(composers) WHERE value = ?1 COLLATE NOCASE))
    AND (?2 = '' OR instr(chilpa_fold(title), chilpa_fold(?2)) > 0 OR EXISTS
        (SELECT 1 FROM json_each(composers) WHERE instr(chilpa_fold(value), chilpa_fold(?2)) > 0))";

const SUMMARY: &str = "SELECT work_key, chilpa_choose_title(json_group_array(title), composers) AS chosen_title, composers, count(DISTINCT recording_album), count(*),
    count(DISTINCT recording_album || ':' || (SELECT count(*) FROM turns
        WHERE turns.work_key = sequenced.work_key AND turns.recording_album = sequenced.recording_album
            AND (turns.disc, turns.number, turns.id) <= (sequenced.disc, sequenced.number, sequenced.id))),
    sum(max(0, duration_ms)), min(id), json_group_array(DISTINCT source), max(classical),
    max(work_type), max(catalogue_number), max(composed_year), max(instrumentation), max(has_section),
    json_group_array(DISTINCT CASE WHEN recording_album > 0 THEN recording_album ELSE 0 END), '[]'
    FROM sequenced";

/// What stands where `SUMMARY` has '[]' when the places are asked for.
const PLACES: &str = "json_group_array(json_array(recording_album, disc, number, id, max(0, duration_ms), source))";

fn composition(row: &rusqlite::Row<'_>) -> rusqlite::Result<Composition> {
    let composers: String = row.get(2)?;
    let sources: String = row.get(8)?;
    let album_ids: String = row.get(15)?;
    let mut album_ids: Vec<i64> = serde_json::from_str(&album_ids).unwrap_or_default();
    album_ids.retain(|id| *id != 0);
    album_ids.sort_unstable();
    let tracks: Vec<(i64, i64, i64, i64, u64, String)> = serde_json::from_str(&row.get::<_, String>(16)?).unwrap_or_default();
    let mut places = Vec::new();
    for (album, disc, number, track, duration_ms, source) in tracks {
        Place { album: album.max(0), disc, number, track, tracks: 1, duration_ms, plugin: String::new(), source }.count(&mut places);
    }
    Ok(Composition {
        key: row.get(0)?,
        title: row.get(1)?,
        composers: serde_json::from_str(&composers).unwrap_or_default(),
        albums: row.get::<_, i64>(3)? as usize,
        album_ids,
        tracks: row.get::<_, i64>(4)? as usize,
        recordings: row.get::<_, i64>(5)? as usize,
        duration_ms: row.get::<_, i64>(6)?.max(0) as u64,
        example_track: row.get(7)?,
        sources: serde_json::from_str(&sources).unwrap_or_default(),
        classical_genre: row.get::<_, i64>(9)? != 0,
        work_type: row.get(10)?,
        catalogue_number: row.get(11)?,
        composed_year: row.get(12)?,
        instrumentation: row.get(13)?,
        has_sections: row.get::<_, i64>(14)? != 0,
        places,
    })
}

impl Library {
    /// A header count does not materialize or sort a page of work cards.
    pub fn composition_count(&self, composer: &str, text: &str) -> rusqlite::Result<usize> {
        self.db.query_row(&format!("{} SELECT count(DISTINCT work_key) FROM identified{CONDITION}", self.works_in(WorkScope::default())?),
            params![composer, text.trim(), "[]"], |row| row.get::<_, i64>(0).map(|total| total as usize))
    }

    /// Sixty entries per page, plus a total, with filtering before pagination.
    /// SQLite owns grouping temporaries; only the requested page crosses here.
    pub fn compositions(&self, composer: &str, text: &str, page: usize) -> rusqlite::Result<(Vec<Composition>, usize)> {
        let condition = CONDITION;
        let total = self.composition_count(composer, text)?;
        let sql = format!("{}{RUNS} {SUMMARY}{condition}
            GROUP BY work_key ORDER BY chilpa_work_sort(chosen_title) COLLATE NATURAL_ORDER, work_key LIMIT ?4 OFFSET ?5", self.works_in(WorkScope::default())?);
        let mut statement = self.db.prepare(&sql)?;
        let rows = statement.query_map(params![composer, text.trim(), "[]", PAGE_SIZE as i64, page.saturating_mul(PAGE_SIZE).min(i64::MAX as usize) as i64], composition)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((rows, total))
    }

    /// Stream ordered works so a merged source page retains only 60 entries.
    /// This does not materialize the library's complete work inventory in Rust.
    pub fn visit_compositions(&self, composer: &str, text: &str, mut visit: impl FnMut(Composition)) -> rusqlite::Result<()> {
        self.visit_compositions_ordered(composer, text, false, &[], &mut visit)
    }

    /// `classical` names the genres whose tracks mark a work as classical.
    pub fn visit_compositions_ordered(&self, composer: &str, text: &str, descending: bool, classical: &[String], mut visit: impl FnMut(Composition)) -> rusqlite::Result<()> {
        self.visit_compositions_filtered(WorkScope::default(), composer, "", "".into(), text, descending, classical, false, &mut visit)
    }

    /// Stream ordered works filtered by composer, conductor, ensemble, and text,
    /// with their place on each album when `places` asks for it.
    #[allow(clippy::too_many_arguments)]
    pub fn visit_compositions_filtered(
        &self,
        scope: WorkScope<'_>,
        composer: &str,
        conductor: &str,
        ensemble: Beside<'_>,
        text: &str,
        descending: bool,
        classical: &[String],
        places: bool,
        mut visit: impl FnMut(Composition),
    ) -> rusqlite::Result<()> {
        let direction = if descending { "DESC" } else { "ASC" };
        let (beside, value) = ensemble.condition();
        let role_filter = if conductor.trim().is_empty() && ensemble.is_empty() {
            String::new()
        } else {
            format!(" AND (?4 = '' OR EXISTS (SELECT 1 FROM track_credits tc WHERE tc.track_id = id AND tc.role = 'conductor' AND tc.entity_key = chilpa_fold(?4))) AND {beside}")
        };
        let summary = if places { SUMMARY.replacen("'[]'", PLACES, 1) } else { SUMMARY.to_string() };
        let sql = format!("{}{RUNS} {summary}{CONDITION}{role_filter}
            GROUP BY work_key ORDER BY chilpa_work_sort(chosen_title) COLLATE NATURAL_ORDER {direction}, work_key {direction}",
            self.works_in(scope)?);
        let mut statement = self.db.prepare(&sql)?;
        let genres = serde_json::to_string(classical).unwrap_or_else(|_| "[]".into());
        if role_filter.is_empty() {
            for row in statement.query_map(params![composer, text.trim(), genres], composition)? { visit(row?); }
        } else {
            for row in statement.query_map(params![composer, text.trim(), genres, conductor.trim(), value], composition)? { visit(row?); }
        }
        Ok(())
    }

    /// The composers the Classical switch lists: of the ones credited on a
    /// classical record (`composer_identity`), those with a track that makes
    /// them one ([`crate::classical::stands`]). The rest of the record says
    /// nothing of them.
    pub fn classical_composers(&self) -> rusqlite::Result<Vec<String>> {
        let mut statement = self.db.prepare(
            "SELECT DISTINCT c.name, (SELECT json_group_array(name) FROM (SELECT g.name FROM track_genres tg
                JOIN genres g ON g.id = tg.genre_id WHERE tg.track_id = t.id ORDER BY g.name))
             FROM composers c JOIN track_composers tc ON tc.composer_id = c.id JOIN tracks t ON t.id = tc.track_id
             WHERE c.classical = 1 AND t.present = 1 ORDER BY c.name",
        )?;
        let mut rows = statement.query([])?;
        let mut found: Vec<String> = Vec::new();
        while let Some(row) = rows.next()? {
            let name: String = row.get(0)?;
            if found.last() == Some(&name) { continue; }
            let genres: Vec<String> = serde_json::from_str(&row.get::<_, String>(1)?).unwrap_or_default();
            if crate::classical::stands(&name, &genres) { found.push(name); }
        }
        Ok(found)
    }

    /// Every part of the selected work, in recording/disc/track order.
    pub fn composition_parts(&self, key: &str) -> rusqlite::Result<Vec<CompositionPart>> {
        self.composition_parts_in_genres(key, &[])
    }

    /// Every part of the selected work, with `classical` genres evaluated for
    /// title-parsed works.
    pub fn composition_parts_in_genres(&self, key: &str, classical: &[String]) -> rusqlite::Result<Vec<CompositionPart>> {
        self.composition_parts_filtered(WorkScope::default(), key, classical, "", "")
    }

    /// Every part of the selected work, optionally filtered by conductor or ensemble key.
    pub fn composition_parts_filtered(&self, scope: WorkScope<'_>, key: &str, classical: &[String], conductor: &str, ensemble: &str) -> rusqlite::Result<Vec<CompositionPart>> {
        let sql = format!(
            "{} SELECT t.id, coalesce(t.album_id, 0), coalesce(nullif(a.title, ''), t.title),
                t.artist, coalesce(a.album_artist, ''), t.title, coalesce(t.release_disc, t.disc_number, 0),
                coalesce(t.track_number, 0), max(0, t.duration_ms), w.source, a.year,
                w.section_title, w.section_ordinal, w.movement_number, w.movement_total, w.part_title
             FROM identified w JOIN tracks t ON t.id = w.id
             LEFT JOIN albums a ON a.id = t.album_id
             WHERE w.work_key = ?1
               AND (?4 = '' OR EXISTS (SELECT 1 FROM track_credits tc WHERE tc.track_id = t.id AND tc.role = 'conductor' AND tc.entity_key = chilpa_fold(?4)))
               AND (?5 = '' OR EXISTS (SELECT 1 FROM track_credits tc WHERE tc.track_id = t.id AND tc.role IN ('orchestra', 'ensemble', 'choir') AND tc.entity_key = chilpa_fold(?5)))
             ORDER BY a.year, a.title_key, coalesce(t.album_id, -t.id),
                coalesce(t.release_disc, t.disc_number), t.track_number, t.id",
            self.works_in(scope)?
        );
        let mut statement = self.db.prepare(&sql)?;
        let work_id = canonical_work_key(key);
        let genres = serde_json::to_string(classical).unwrap_or_else(|_| "[]".into());
        let mut parts: Vec<CompositionPart> = statement.query_map(params![work_id, "", genres, conductor.trim(), ensemble.trim()], |row| {
            Ok(CompositionPart {
                id: row.get(0)?,
                album: row.get(1)?,
                name: row.get(2)?,
                artist: row.get(3)?,
                album_artist: row.get(4)?,
                track_title: row.get(5)?,
                disc: row.get(6)?,
                number: row.get(7)?,
                duration_ms: row.get::<_, i64>(8)?.max(0) as u64,
                source: row.get(9)?,
                year: row.get(10)?,
                section_title: row.get(11)?,
                section_ordinal: row.get(12)?,
                movement_number: row.get(13)?,
                movement_total: row.get(14)?,
                part_title: row.get(15)?,
                conductors: Vec::new(),
                ensembles: Vec::new(),
                soloists: Vec::new(),
            })
        })?.collect::<rusqlite::Result<_>>()?;
        if !parts.is_empty() {
            let mut credit_stmt = self.db.prepare_cached(
                "SELECT role, name FROM track_credits
                 WHERE track_id = ?1 AND role IN ('conductor', 'orchestra', 'ensemble', 'choir', 'soloist')
                 ORDER BY ordering",
            )?;
            for part in &mut parts {
                let rows = credit_stmt.query_map([part.id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
                for row in rows {
                    let (role, name) = row?;
                    match role.as_str() {
                        "conductor" if !part.conductors.contains(&name) => part.conductors.push(name),
                        "orchestra" | "ensemble" | "choir" if !part.ensembles.contains(&name) => part.ensembles.push(name),
                        "soloist" if !part.soloists.contains(&name) => part.soloists.push(name),
                        _ => {}
                    }
                }
            }
        }
        Ok(parts)
    }

    /// Compositions filtered by composer, conductor, ensemble, and search text.
    pub fn compositions_filtered(
        &self,
        composer: &str,
        conductor: &str,
        ensemble: &str,
        text: &str,
        page: usize,
    ) -> rusqlite::Result<(Vec<Composition>, usize)> {
        if conductor.trim().is_empty() && ensemble.trim().is_empty() {
            return self.compositions(composer, text, page);
        }
        let works = self.works_in(WorkScope::default())?;
        let role_filter = " AND (?4 = '' OR EXISTS (SELECT 1 FROM track_credits tc WHERE tc.track_id = id AND tc.role = 'conductor' AND tc.entity_key = chilpa_fold(?4)))
            AND (?5 = '' OR EXISTS (SELECT 1 FROM track_credits tc WHERE tc.track_id = id AND tc.role IN ('orchestra', 'ensemble', 'choir') AND tc.entity_key = chilpa_fold(?5)))";
        let total: usize = self.db.query_row(
            &format!("{} SELECT count(DISTINCT work_key) FROM identified{CONDITION}{role_filter}", works),
            params![composer, text.trim(), "[]", conductor.trim(), ensemble.trim()],
            |row| row.get::<_, i64>(0).map(|n| n as usize),
        )?;
        let sql = format!(
            "{}{RUNS} {SUMMARY}{CONDITION}{role_filter}
             GROUP BY work_key ORDER BY chilpa_work_sort(chosen_title) COLLATE NATURAL_ORDER, work_key LIMIT ?6 OFFSET ?7",
            works
        );
        let mut statement = self.db.prepare(&sql)?;
        let rows = statement
            .query_map(
                params![
                    composer,
                    text.trim(),
                    "[]",
                    conductor.trim(),
                    ensemble.trim(),
                    PAGE_SIZE as i64,
                    page.saturating_mul(PAGE_SIZE).min(i64::MAX as usize) as i64
                ],
                composition,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((rows, total))
    }

    /// Paginated conductor facet from `track_credits`.
    pub fn facet_conductors(&self, text: &str, page: usize) -> rusqlite::Result<(Vec<RoleFacet>, usize)> {
        self.facet_conductors_ordered(text, "name", page)
    }

    /// Paginated conductor facet ordered by name or album count.
    pub fn facet_conductors_ordered(&self, text: &str, order: &str, page: usize) -> rusqlite::Result<(Vec<RoleFacet>, usize)> {
        self.facet_roles(&["conductor"], text, order, page)
    }

    /// Paginated orchestra/ensemble/choir facet from `track_credits`.
    pub fn facet_ensembles(&self, text: &str, page: usize) -> rusqlite::Result<(Vec<RoleFacet>, usize)> {
        self.facet_ensembles_ordered(text, "name", page)
    }

    /// Paginated orchestra/ensemble/choir facet ordered by name or album count.
    pub fn facet_ensembles_ordered(&self, text: &str, order: &str, page: usize) -> rusqlite::Result<(Vec<RoleFacet>, usize)> {
        self.facet_roles(&["orchestra", "ensemble", "choir"], text, order, page)
    }

    /// The people credited under any of `roles`, on any kind of record.
    pub fn facet_roles(&self, roles: &[&str], text: &str, order: &str, page: usize) -> rusqlite::Result<(Vec<RoleFacet>, usize)> {
        let role_list = roles.iter().map(|r| format!("'{r}'")).collect::<Vec<_>>().join(", ");
        let hidden = self.blacklist_shown()?;
        let (shown, named) = (hidden.track("t"), hidden.name("tc.name"));
        let base = format!(
            "FROM track_credits tc
             JOIN tracks t ON t.id = tc.track_id AND t.present = 1{shown}
             JOIN sources s ON s.id = t.source_id AND s.enabled = 1
             LEFT JOIN track_works tw ON tw.track_id = t.id AND tw.ordinal = 0
             WHERE tc.role IN ({role_list})
               AND (?1 = '' OR instr(tc.entity_key, chilpa_fold(?1)) > 0){named}"
        );
        let total: usize = self.db.query_row(
            &format!("SELECT count(DISTINCT tc.entity_key) {base}"),
            params![text.trim()],
            |row| row.get::<_, i64>(0).map(|n| n as usize),
        )?;
        let order_sql = match order {
            "name-desc" => "min(tc.name) COLLATE NATURAL_ORDER DESC, tc.entity_key DESC",
            "albums" => "count(DISTINCT coalesce(t.album_id, -t.id)) DESC, min(tc.name) COLLATE NATURAL_ORDER, tc.entity_key",
            _ => "min(tc.name) COLLATE NATURAL_ORDER, tc.entity_key",
        };
        let sql = format!(
            "SELECT tc.entity_key, min(tc.name),
                    count(DISTINCT tw.root_work_id),
                    count(DISTINCT coalesce(t.album_id, -t.id) || ':' || coalesce(tw.root_work_id, -t.id)),
                    count(DISTINCT coalesce(t.album_id, -t.id)),
                    json_group_array(DISTINCT tc.role)
             {base}
             GROUP BY tc.entity_key
             ORDER BY {order_sql}
             LIMIT ?2 OFFSET ?3"
        );
        let mut stmt = self.db.prepare(&sql)?;
        let rows = stmt
            .query_map(
                params![text.trim(), PAGE_SIZE as i64, page.saturating_mul(PAGE_SIZE).min(i64::MAX as usize) as i64],
                |row| {
                    let raw_roles: String = row.get(5)?;
                    let mut role_kinds: Vec<String> = serde_json::from_str(&raw_roles).unwrap_or_default();
                    role_kinds.sort();
                    role_kinds.dedup();
                    Ok(RoleFacet {
                        entity_key: row.get(0)?,
                        name: row.get(1)?,
                        works: row.get::<_, i64>(2)? as usize,
                        recordings: row.get::<_, i64>(3)? as usize,
                        albums: row.get::<_, i64>(4)? as usize,
                        roles: role_kinds,
                    })
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((rows, total))
    }

    /// The work parts among `tracks`, for the Recordings tab of a person.
    pub fn role_credit_parts(&self, tracks: &[i64], classical: &[String]) -> rusqlite::Result<Vec<RoleCompositionPart>> {
        if tracks.is_empty() { return Ok(Vec::new()); }
        let sql = format!(
            "{} SELECT w.work_key, w.title, w.composers,
                t.id, coalesce(t.album_id, 0), coalesce(nullif(a.title, ''), t.title),
                t.artist, coalesce(a.album_artist, ''), t.title, coalesce(t.release_disc, t.disc_number, 0),
                coalesce(t.track_number, 0), max(0, t.duration_ms), w.source, a.year,
                w.section_title, w.section_ordinal, w.movement_number, w.movement_total, w.part_title
             FROM identified w JOIN tracks t ON t.id = w.id
             LEFT JOIN albums a ON a.id = t.album_id
             WHERE t.id IN (SELECT value FROM json_each(?1))
             ORDER BY a.year, a.title_key, coalesce(t.album_id, -t.id),
                coalesce(t.release_disc, t.disc_number), t.track_number, t.id",
            self.works_in(WorkScope::default())?
        );
        let mut statement = self.db.prepare(&sql)?;
        let genres = serde_json::to_string(classical).unwrap_or_else(|_| "[]".into());
        let mut rows: Vec<RoleCompositionPart> = statement.query_map(params![json!(tracks).to_string(), "", genres], |row| {
            let composers: String = row.get(2)?;
            Ok(RoleCompositionPart {
                work_key: row.get(0)?,
                work_title: row.get(1)?,
                composers: serde_json::from_str(&composers).unwrap_or_default(),
                part: CompositionPart {
                    id: row.get(3)?,
                    album: row.get(4)?,
                    name: row.get(5)?,
                    artist: row.get(6)?,
                    album_artist: row.get(7)?,
                    track_title: row.get(8)?,
                    disc: row.get(9)?,
                    number: row.get(10)?,
                    duration_ms: row.get::<_, i64>(11)?.max(0) as u64,
                    source: row.get(12)?,
                    year: row.get(13)?,
                    section_title: row.get(14)?,
                    section_ordinal: row.get(15)?,
                    movement_number: row.get(16)?,
                    movement_total: row.get(17)?,
                    part_title: row.get(18)?,
                    conductors: Vec::new(),
                    ensembles: Vec::new(),
                    soloists: Vec::new(),
                },
            })
        })?.collect::<rusqlite::Result<_>>()?;
        if !rows.is_empty() {
            let mut credit_stmt = self.db.prepare_cached(
                "SELECT role, name FROM track_credits
                 WHERE track_id = ?1 AND role IN ('conductor', 'orchestra', 'ensemble', 'choir', 'soloist')
                 ORDER BY ordering",
            )?;
            for item in &mut rows {
                let credits = credit_stmt.query_map([item.part.id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
                for row in credits {
                    let (role, name) = row?;
                    match role.as_str() {
                        "conductor" if !item.part.conductors.contains(&name) => item.part.conductors.push(name),
                        "orchestra" | "ensemble" | "choir" if !item.part.ensembles.contains(&name) => item.part.ensembles.push(name),
                        "soloist" if !item.part.soloists.contains(&name) => item.part.soloists.push(name),
                        _ => {}
                    }
                }
            }
        }
        Ok(rows)
    }

    /// Those of `tracks` that are shown, by album, and their albums.
    pub fn role_credit_snapshot(&self, tracks: &[i64]) -> rusqlite::Result<crate::Snapshot> {
        if tracks.is_empty() { return Ok(crate::Snapshot::default()); }
        let shown = self.blacklist_shown()?.track("t");
        let sql = format!(
            "SELECT DISTINCT t.id, coalesce(t.album_id, 0), max(0, t.duration_ms),
                    a.title, coalesce(t.release_disc, t.disc_number, 0), coalesce(t.track_number, 0)
             FROM tracks t
             JOIN sources s ON s.id = t.source_id AND s.enabled = 1
             LEFT JOIN albums a ON a.id = t.album_id
             WHERE t.id IN (SELECT value FROM json_each(?1)) AND t.present = 1{shown}
             ORDER BY a.title_key, coalesce(t.album_id, -t.id),
                      coalesce(t.release_disc, t.disc_number, 0), coalesce(t.track_number, 0), t.id"
        );
        let mut stmt = self.db.prepare(&sql)?;
        let mut ids = Vec::new();
        let mut album_ids = Vec::new();
        let mut seen_albums = std::collections::HashSet::new();
        let mut duration_ms = 0u64;
        for row in stmt.query_map([json!(tracks).to_string()], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?.max(0) as u64)))? {
            let (id, album, dur) = row?;
            ids.push(id);
            duration_ms += dur;
            if album != 0 && seen_albums.insert(album) { album_ids.push(album); }
        }
        Ok(crate::Snapshot {
            totals: crate::Totals { albums: album_ids.len(), tracks: ids.len(), duration_ms },
            ids,
            album_ids,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Library {
        let lib = Library::in_memory().unwrap();
        lib.db.execute_batch("INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default');
            INSERT INTO albums(id,title,album_artist) VALUES (1,'First','Player'), (2,'Second','Orchestra');
            INSERT INTO composers(id,name) VALUES (1,'First writer'), (2,'Second writer');
            INSERT INTO tracks(id,source_id,external_id,title,album_id,work,added_at) VALUES
            (1,1,'/1','I',1,'Sonata',1), (2,1,'/2','II',1,'Sonata',1),
            (3,1,'/3','I',2,'Sonata',1), (4,1,'/4','Unrelated',2,NULL,1);
            INSERT INTO track_composers(track_id,composer_id) VALUES (1,1),(2,1),(3,2);").unwrap();
        lib
    }

    #[test]
    fn the_blacklist_has_one_place_in_the_works() {
        assert_eq!(WORKS.matches("/* shown */").count(), 1);
        let lib = library();
        let works = || lib.works_in(WorkScope::default()).unwrap();
        assert_eq!(works(), WORKS.replacen("/* shown */", "", 1), "nothing hidden, nothing added");
        lib.db.execute("INSERT INTO blacklist_hidden_tracks(track_id) VALUES (1)", []).unwrap();
        assert!(works().contains("s.enabled = 1 AND t.id NOT IN (SELECT track_id FROM blacklist_hidden_tracks) AND (trim("));
    }

    #[test]
    fn equal_titles_by_different_composers_remain_different_works() {
        let lib = library();
        let changes = lib.db.total_changes();
        let (works, total) = lib.compositions("", "", 0).unwrap();
        assert_eq!(total, 2);
        assert_eq!(lib.composition_count("", "").unwrap(), 2);
        assert_eq!(lib.composition_count("first writer", "son").unwrap(), 1);
        assert_eq!(works.iter().map(|work| work.tracks).sum::<usize>(), 3);
        let (works, total) = lib.compositions("first writer", "son", 0).unwrap();
        assert_eq!((total, works[0].tracks), (1, 2));
        assert_eq!(lib.composition_parts(&works[0].key).unwrap().into_iter().map(|part| part.id).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(works[0].recordings, 1);
        assert_eq!(lib.db.total_changes(), changes);
    }

    #[test]
    fn descending_stream_reverses_title_ties_without_merging_authors() {
        let lib = library();
        let mut ascending = Vec::new();
        let mut descending = Vec::new();
        lib.visit_compositions_ordered("", "", false, &[], |work| ascending.push(work)).unwrap();
        lib.visit_compositions_ordered("", "", true, &[], |work| descending.push(work)).unwrap();
        assert_eq!(ascending.len(), 2);
        assert_eq!(ascending[0].title, ascending[1].title);
        assert_ne!(ascending[0].key, ascending[1].key);
        ascending.reverse();
        assert_eq!(descending, ascending);
    }

    #[test]
    fn missing_authors_do_not_join_unrelated_records_or_absent_tracks() {
        let lib = library();
        lib.db.execute_batch("DELETE FROM track_composers; UPDATE tracks SET present = 0 WHERE id = 2;").unwrap();
        let (works, total) = lib.compositions("", "", 0).unwrap();
        assert_eq!(total, 2);
        assert!(works.iter().all(|work| work.tracks == 1 && work.composers.is_empty()));
        lib.db.execute("UPDATE sources SET enabled = 0", []).unwrap();
        assert_eq!(lib.compositions("", "", 0).unwrap(), (vec![], 0));
    }

    #[test]
    fn filters_apply_before_the_page_limit() {
        let lib = library();
        for n in 0..125 {
            lib.db.execute("INSERT INTO tracks(source_id,external_id,title,work,added_at) VALUES (1,?1,'Part',?2,1)",
                params![format!("/extra/{n}"), format!("Work {n:03}")]).unwrap();
        }
        let (first, total) = lib.compositions("", "Work", 0).unwrap();
        let (last, _) = lib.compositions("", "Work", 2).unwrap();
        assert_eq!((first.len(), total, last.len()), (60, 125, 5));
        assert_eq!(last[0].title, "Work 120");
    }

    #[test]
    fn a_part_title_with_a_composer_joins_its_work_and_a_song_does_not() {
        let lib = library();
        lib.db.execute_batch("INSERT INTO albums(id,title,album_artist) VALUES (3,'Cantatas','Choir'), (4,'Live','Band');
            INSERT INTO tracks(id,source_id,external_id,title,album_id,added_at) VALUES
            (10,1,'/10','Cantata, JLB 5: I. Chorus',3,1), (11,1,'/11','Cantata, JLB 5: II. Aria',3,1),
            (12,1,'/12','Song - Live',4,1), (13,1,'/13','Untitled: I. Intro',4,1);
            INSERT INTO composers(id,name) VALUES (3,'Ludwig Writer'), (4,'Band Member');
            INSERT INTO track_composers(track_id,composer_id) VALUES (10,3),(11,3),(12,4);").unwrap();
        let (works, _) = lib.compositions("", "Cantata", 0).unwrap();
        assert_eq!(works.len(), 1);
        assert_eq!((works[0].title.as_str(), works[0].tracks), ("Cantata, JLB 5", 2));
        assert_eq!(lib.compositions("", "Song", 0).unwrap().1, 0, "a song title names no work");
        assert_eq!(lib.compositions("", "Untitled", 0).unwrap().1, 0, "a part title without a composer stays a track");
    }

    #[test]
    fn a_classical_genre_marks_its_works_and_names_their_composers() {
        let lib = library();
        lib.db.execute_batch("INSERT INTO genres(id,name) VALUES (1,'Baroque');
            INSERT INTO track_genres(track_id,genre_id) VALUES (1,1);").unwrap();
        let mut seen = Vec::new();
        lib.visit_compositions_ordered("", "", false, &["baroque".into()], |work| seen.push((work.composers.clone(), work.classical_genre))).unwrap();
        assert!(seen.contains(&(vec!["First writer".into()], true)));
        assert!(seen.contains(&(vec!["Second writer".into()], false)));
        lib.db.execute("UPDATE composers SET classical = 1 WHERE id = 1", []).unwrap();
        assert_eq!(lib.classical_composers().unwrap(), ["First writer"]);
    }

    #[test]
    fn a_local_album_with_two_performances_counts_two_recordings() {
        let lib = Library::in_memory().unwrap();
        lib.db.execute_batch("INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default');
            INSERT INTO albums(id,title,album_artist) VALUES (1,'Twice',''), (2,'Once','');
            INSERT INTO composers(id,name) VALUES (1,'Writer');
            INSERT INTO tracks(id,source_id,external_id,title,album_id,track_number,work,added_at) VALUES
            (1,1,'/1','Mass: I. Kyrie',1,1,'Mass',1), (2,1,'/2','Mass: II. Gloria',1,2,'Mass',1),
            (3,1,'/3','Mass: I. Kyrie',1,3,'Mass',1), (4,1,'/4','Mass: II. Gloria',1,4,'Mass',1),
            (5,1,'/5','Hymn: I. Open',2,1,'Hymn',1), (6,1,'/6','Hymn: II. Close',2,2,'Hymn',1);
            INSERT INTO track_composers(track_id,composer_id) VALUES (1,1),(2,1),(3,1),(4,1),(5,1),(6,1);").unwrap();
        let (works, _) = lib.compositions("", "", 0).unwrap();
        let by = |title: &str| works.iter().find(|work| work.title == title).unwrap().recordings;
        assert_eq!((by("Mass"), by("Hymn")), (2, 1));
        let mut streamed = Vec::new();
        lib.visit_compositions_ordered("", "", false, &[], |work| streamed.push((work.title, work.recordings))).unwrap();
        assert_eq!(streamed, [("Hymn".to_string(), 1), ("Mass".to_string(), 2)]);
    }

    #[test]
    fn classical_tempo_and_standalone_titles_are_parsed_only_with_classical_genre() {
        let lib = library();
        lib.db.execute_batch("INSERT INTO albums(id,title,album_artist) VALUES (5,'Suites','Soloist');
            INSERT INTO composers(id,name) VALUES (5,'Classical Composer'), (6,'Pop Writer');
            INSERT INTO genres(id,name) VALUES (2,'Classical');
            INSERT INTO tracks(id,source_id,external_id,title,album_id,added_at) VALUES
            (20,1,'/20','Partita No. 1, BWV 825: Allemande',5,1),
            (21,1,'/21','Nocturne in C minor',5,1),
            (22,1,'/22','Symphony No. 8 - Part One: Hymnus',5,1),
            (23,1,'/23','Lohengrin, WWV 75, Act I: Prelude',5,1),
            (24,1,'/24','Ballad: Allegro',5,1),
            (25,1,'/25','Song: Part One',5,1),
            (26,1,'/26','Cocaine, Part 2',5,1),
            (27,1,'/27','Hello, Act I',5,1);
            INSERT INTO track_composers(track_id,composer_id) VALUES (20,5),(21,5),(22,5),(23,5),(24,6),(25,6),(26,6),(27,6);
            INSERT INTO track_genres(track_id,genre_id) VALUES (20,2),(21,2),(22,2),(23,2);").unwrap();
        let genres = vec!["Classical".to_string()];
        let mut found = Vec::new();
        lib.visit_compositions_ordered("", "", false, &genres, |work| found.push(work)).unwrap();
        let suite = found.iter().find(|w| w.title == "Partita No. 1, BWV 825").expect("suite");
        let nocturne = found.iter().find(|w| w.title == "Nocturne in C minor").expect("nocturne");
        let symphony = found.iter().find(|w| w.title == "Symphony No. 8").expect("symphony");
        let opera = found.iter().find(|w| w.title == "Lohengrin, WWV 75").expect("opera");
        for rejected in ["Ballad", "Song", "Cocaine", "Hello"] {
            assert!(found.iter().all(|w| w.title != rejected), "{rejected}");
        }
        assert_eq!(lib.composition_parts_in_genres(&suite.key, &genres).unwrap().len(), 1);
        assert_eq!(lib.composition_parts_in_genres(&nocturne.key, &genres).unwrap().len(), 1);
        assert_eq!(lib.composition_parts_in_genres(&symphony.key, &genres).unwrap().len(), 1);
        assert_eq!(lib.composition_parts_in_genres(&opera.key, &genres).unwrap().len(), 1);
        assert!(lib.composition_parts(&suite.key).unwrap().is_empty());
    }

    #[test]
    fn spellings_of_one_composer_join_identical_work_titles_and_filter_by_the_person() {
        let lib = library();
        lib.db.execute_batch("INSERT INTO tracks(id,source_id,external_id,title,album_id,work,added_at) VALUES
            (30,1,'/30','I',1,'Mass in B minor',1), (31,1,'/31','I',2,'Mass in B minor',1);").unwrap();
        for track in [30, 31] {
            lib.set_track_genres(track, &["Classical".to_string()]).unwrap();
        }
        lib.set_track_composers(30, &["J.S. Bach".to_string()]).unwrap();
        lib.set_track_composers(31, &["Bach, Johann Sebastian".to_string()]).unwrap();
        lib.rebuild_composers().unwrap();
        let (works, total) = lib.compositions("Johann Sebastian Bach", "", 0).unwrap();
        assert_eq!(total, 1);
        assert_eq!(works[0].tracks, 2);
        let legacy_key = json!(["mass in b minor", ["j.s. bach"], null]).to_string();
        assert_eq!(lib.composition_parts(&legacy_key).unwrap().len(), 2);
    }

    #[test]
    fn structured_three_level_works_and_role_facets_query_cleanly() {
        let lib = Library::in_memory().unwrap();
        let source = lib.source_id("local", "default").unwrap();
        let album = lib.source_edition(source, "figaro", "Figaro", "Solti", Some(1982)).unwrap();
        lib.db.execute(
            "INSERT INTO tracks(id, source_id, external_id, title, album_id, disc_number, track_number, duration_ms, added_at)
             VALUES (1, ?1, '/m/1.flac', 'Duettino', ?2, 1, 1, 180000, 1)",
            params![source, album],
        ).unwrap();
        let tags = chilpa_tags::Tags {
            work: Some("The Marriage of Figaro".into()),
            section: Some("Act I".into()),
            movement: Some("No. 1 Duettino".into()),
            movement_number: Some(1),
            movement_total: Some(28),
            work_type: Some("Opera".into()),
            opus: Some("K. 492".into()),
            composers: vec!["Wolfgang Amadeus Mozart".into()],
            roles: vec![
                chilpa_tags::RoleCredit { role: "conductor", name: "Sir Georg Solti".into() },
                chilpa_tags::RoleCredit { role: "orchestra", name: "London Philharmonic Orchestra".into() },
                chilpa_tags::RoleCredit { role: "choir", name: "London Opera Chorus".into() },
                chilpa_tags::RoleCredit { role: "soloist", name: "Example Singer".into() },
            ],
            ..Default::default()
        };
        lib.save_track_classical_records(1, Some(album), &tags, "tag").unwrap();

        let (works, total) = lib.compositions_filtered("", "Sir Georg Solti", "London Opera Chorus", "", 0).unwrap();
        assert_eq!(total, 1);
        assert_eq!(works[0].title, "The Marriage of Figaro");
        assert_eq!(works[0].work_type.as_deref(), Some("Opera"));
        assert_eq!(works[0].catalogue_number.as_deref(), Some("K. 492"));
        assert!(works[0].has_sections);

        let parts = lib.composition_parts_filtered(WorkScope::default(), &works[0].key, &[], "Sir Georg Solti", "").unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].section_title.as_deref(), Some("Act I"));
        assert_eq!(parts[0].part_title.as_deref(), Some("No. 1 Duettino"));
        assert_eq!((parts[0].movement_number, parts[0].movement_total), (Some(1), Some(28)));
        assert_eq!(parts[0].conductors, ["Sir Georg Solti"]);
        assert_eq!(parts[0].ensembles, ["London Philharmonic Orchestra", "London Opera Chorus"]);
        assert_eq!(parts[0].soloists, ["Example Singer"]);

        let (conductors, c_total) = lib.facet_conductors("", 0).unwrap();
        assert_eq!(c_total, 1);
        assert_eq!(conductors[0].name, "Sir Georg Solti");
        assert_eq!((conductors[0].works, conductors[0].recordings, conductors[0].albums), (1, 1, 1));

        let (ensembles, e_total) = lib.facet_ensembles("", 0).unwrap();
        assert_eq!(e_total, 2, "orchestra and choir grouped under ensembles facet");
        let names: Vec<&str> = ensembles.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"London Philharmonic Orchestra"));
        assert!(names.contains(&"London Opera Chorus"));
        let chorus = ensembles.iter().find(|e| e.name == "London Opera Chorus").unwrap();
        assert_eq!(chorus.roles, ["choir"]);

        let snap = lib.role_credit_snapshot(&lib.role_tracks(&["conductor"], "Sir Georg Solti").unwrap()).unwrap();
        assert_eq!(snap.ids, [1]);
        assert_eq!(snap.album_ids, [album]);
        let role_parts = lib.role_credit_parts(&lib.role_tracks(&["orchestra", "ensemble", "choir"], "London Opera Chorus").unwrap(), &[]).unwrap();
        assert_eq!(role_parts.len(), 1);
        assert_eq!(role_parts[0].work_title, "The Marriage of Figaro");
        assert_eq!(role_parts[0].part.section_title.as_deref(), Some("Act I"));
    }

    #[test]
    fn explicit_classical_work_tags_strip_section_suffixes_and_track_section_ordinals() {
        let lib = Library::in_memory().unwrap();
        lib.db.execute_batch("
            INSERT INTO sources(id, provider, instance) VALUES (1, 'local', 'default');
            INSERT INTO albums(id, title, album_artist) VALUES (1, 'Mahler 8', 'Orchestra'), (2, 'Pop Album', 'Band');
            INSERT INTO composers(id, name, classical) VALUES (1, 'Gustav Mahler', 1), (2, 'Pop Writer', 0);
            INSERT INTO tracks(id, source_id, external_id, title, album_id, disc_number, track_number, work, added_at) VALUES
                (1, 1, '/1', 'I. Hymnus', 1, 1, 1, 'Symphony No. 8 in E-Flat Major \"Symphony of a Thousand\", Erster Teil', 1),
                (2, 1, '/2', 'II. Allegro', 1, 1, 2, 'Symphony No. 8 in E-Flat Major \"Symphony of a Thousand\", Erster Teil', 1),
                (3, 1, '/3', 'I. Adagio', 1, 1, 3, 'Symphony No. 8 in E-Flat Major \"Symphony of a Thousand\", Zweiter Teil', 1),
                (4, 1, '/4', 'II. Finale', 1, 1, 4, 'Symphony No. 8 in E-Flat Major \"Symphony of a Thousand\", Zweiter Teil', 1),
                (5, 1, '/5', 'I. Hymnus', 1, 2, 1, 'Symphony No. 8 in E-Flat Major \"Symphony of a Thousand\", Erster Teil', 1),
                (6, 1, '/6', 'I. Adagio', 1, 2, 2, 'Symphony No. 8 in E-Flat Major \"Symphony of a Thousand\", Zweiter Teil', 1),
                (7, 1, '/7', 'Cocaine, Part 2', 2, 1, 1, 'Cocaine, Part 2', 1);
            INSERT INTO track_composers(track_id, composer_id) VALUES
                (1, 1), (2, 1), (3, 1), (4, 1), (5, 1), (6, 1), (7, 2);
        ").unwrap();

        let (works, total) = lib.compositions("", "", 0).unwrap();
        assert_eq!(total, 2);
        let symphony = works.iter().find(|w| w.composers == ["Gustav Mahler"]).unwrap();
        assert_eq!(symphony.title, "Symphony No. 8 in E-Flat Major \"Symphony of a Thousand\"");
        assert_eq!(symphony.tracks, 6);
        assert_eq!(symphony.recordings, 2, "two full performances on the same album");
        let parts = lib.composition_parts(&symphony.key).unwrap();
        assert_eq!(parts.iter().map(|p| p.id).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6]);
        assert_eq!(parts.iter().map(|p| p.section_ordinal).collect::<Vec<_>>(), [Some(1), Some(1), Some(2), Some(2), Some(1), Some(2)]);

        let pop = works.iter().find(|w| w.composers == ["Pop Writer"]).unwrap();
        assert_eq!(pop.title, "Cocaine, Part 2");
        assert_eq!(pop.tracks, 1);

        // Single performance where Part 2 restarts at I. counts as 1 recording.
        lib.db.execute_batch("DELETE FROM track_composers WHERE track_id IN (5, 6); DELETE FROM tracks WHERE id IN (5, 6);").unwrap();
        let (works, _) = lib.compositions("Gustav Mahler", "", 0).unwrap();
        assert_eq!(works[0].tracks, 4);
        assert_eq!(works[0].recordings, 1);
    }

    #[test]
    fn a_work_tagged_with_and_without_its_catalogue_number_is_one_work() {
        let lib = library();
        lib.db.execute_batch("INSERT INTO composers(id,name) VALUES (7,'Richard Wagner'), (8,'Edvard Grieg');
            INSERT INTO tracks(id,source_id,external_id,title,album_id,work,added_at) VALUES
            (40,1,'/40','a',1,'Lohengrin',1), (41,1,'/41','b',2,'Lohengrin, WWV 75',1),
            (42,1,'/42','c',1,'Siegfried',1), (43,1,'/43','d',2,'Siegfried Idyll',1),
            (44,1,'/44','e',1,'Lohengrin',1),
            (45,1,'/45','f',1,'Lyric Pieces, Op. 12',1), (46,1,'/46','g',2,'Lyric Pieces, Op. 38',1), (47,1,'/47','h',2,'Lyric Pieces',1);
            INSERT INTO track_composers(track_id,composer_id) VALUES (40,7),(41,7),(42,7),(43,7),(44,1),(45,8),(46,8),(47,8);").unwrap();
        let (works, _) = lib.compositions("Richard Wagner", "", 0).unwrap();
        assert_eq!(works.iter().map(|work| (work.title.as_str(), work.tracks)).collect::<Vec<_>>(),
            [("Lohengrin, WWV 75", 2), ("Siegfried Idyll", 1), ("Siegfried, WWV 86C", 1)]);
        let saved = work_key("Lohengrin", &["Richard Wagner".to_string()], Value::Null);
        assert_eq!(lib.composition_parts(&saved).unwrap().len(), 2, "a work saved under its old key opens whole");
        assert_eq!(lib.compositions("First writer", "Lohengrin", 0).unwrap().0[0].title, "Lohengrin", "another composer's work keeps its title");
        assert_eq!(lib.compositions("Edvard Grieg", "", 0).unwrap().1, 3);
    }

    #[test]
    fn a_recording_counts_for_a_conductor_whom_its_first_part_does_not_credit() {
        let lib = library();
        lib.db.execute_batch("INSERT INTO track_credits(track_id, role, name, entity_key, source, ordering) VALUES (2,'conductor','Baton','baton','tag',0);").unwrap();
        let mut seen = Vec::new();
        lib.visit_compositions_filtered(WorkScope::default(), "", "Baton", "".into(), "", false, &[], false, |work| seen.push((work.tracks, work.recordings))).unwrap();
        assert_eq!(seen, [(1, 1)]);
        let (works, _) = lib.compositions_filtered("", "Baton", "", "", 0).unwrap();
        assert_eq!(works[0].recordings, 1);
    }

    #[test]
    fn catalogue_identities_merge_spellings_and_choose_cleanest_title() {
        let lib = library();
        lib.db.execute_batch("
            INSERT INTO composers(id, name) VALUES (10, 'J.S. Bach'), (11, 'Bach, Johann Sebastian');
            INSERT INTO tracks(id, source_id, external_id, title, album_id, work, added_at) VALUES
            (50, 1, '/50', 'I', 1, 'Mass in B minor, BWV 232 (Live, 2005)', 1),
            (51, 1, '/51', 'I', 2, 'Messe h-Moll, BWV 232', 1);
            INSERT INTO track_composers(track_id, composer_id) VALUES (50, 10), (51, 11);
        ").unwrap();
        let (all, _) = lib.compositions("", "", 0).unwrap();
        let bach: Vec<_> = all.iter().filter(|w| w.key.contains("bwv:232")).collect();
        assert_eq!(bach.len(), 1);
        assert_eq!((bach[0].tracks, bach[0].recordings), (2, 2));
        assert_eq!(bach[0].title, "Messe h-Moll, BWV 232");
    }
}
