//! Four lists for the Home, chosen on Monday and the same until the next.
//!
//! They are templates run once a week. What each chose is kept beside the
//! library, in one small file the next week replaces: they are not playlists
//! until the listener saves one. Nothing runs by itself: the week's lists are
//! made the first time somebody looks at them.

use crate::compile;
use crate::eval::{evaluate, EvalError};
use crate::model::SourceScope;
use crate::presets::{preset_by_key, Preset};
use crate::validate::MAX_EVALUATED_TRACKS;
use crate::words;
use chilpa_i18n as i18n;
use chilpa_library::{BrowseTrack, Library};
use rusqlite::params_from_iter;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;

/// The templates, in the order shown. The list at `n` has the id `-1 - n`,
/// where no stored list is.
const KEYS: [&str; 4] = ["never_played", "most_played", "played_last_7_days", "added_last_30_days"];
const FILE: &str = "weekly-lists.json";
const VERSION: u32 = 1;
/// The largest file read back.
const MAX_FILE: u64 = 256 * 1024;
/// How many covers a card shows, and how many rows are read to find them.
const COVERS: usize = 4;
const COVER_ROWS: usize = 40;
const ROWS_AT_ONCE: usize = 500;

/// Two readers must not make the same week twice.
static MAKING: Mutex<()> = Mutex::new(());

#[derive(Default, Serialize, Deserialize)]
struct Week {
    version: u32,
    /// The Monday it began, where the listener is.
    monday: String,
    /// How many tracks the library had.
    tracks: i64,
    lists: BTreeMap<String, Vec<i64>>,
}

fn preset(id: i64) -> Option<Preset> {
    let at = usize::try_from(id.checked_add(1)?.checked_neg()?).ok()?;
    preset_by_key(KEYS.get(at)?)
}

/// The name of one of the week's lists; empty for any other id.
pub fn name(id: i64) -> String { preset(id).map(|preset| i18n::t(preset.name)).unwrap_or_default() }

fn monday(lib: &Library, now: i64) -> rusqlite::Result<String> {
    lib.connection().query_row("SELECT date(?1, 'unixepoch', 'localtime', '-6 days', 'weekday 1')", [now], |row| row.get(0))
}

/// Where the week is kept; nowhere for a library that is not a file.
fn file(lib: &Library) -> Option<PathBuf> {
    lib.connection().path().filter(|path| !path.is_empty()).map(|path| PathBuf::from(path).with_file_name(FILE))
}

fn read(path: &std::path::Path) -> Option<Week> {
    if std::fs::metadata(path).ok()?.len() > MAX_FILE { return None; }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn write(path: &std::path::Path, week: &Week) -> std::io::Result<()> {
    let part = path.with_extension("json.part");
    std::fs::write(&part, serde_json::to_vec(week)?)?;
    std::fs::rename(&part, path)
}

/// Those of `ids` the listener still has and does not hide, in their order.
fn still_here(lib: &Library, ids: &[i64]) -> rusqlite::Result<Vec<i64>> {
    let scope = compile::eligible(&SourceScope::AllEnabled, &lib.blacklist_track_clause("t")?);
    let mut here = HashSet::new();
    for ids in ids.chunks(ROWS_AT_ONCE) {
        let marks = vec!["?"; ids.len()].join(",");
        let mut rows = lib.connection().prepare(&format!("SELECT t.id {} WHERE {} AND t.id IN ({marks})", compile::FROM, scope.text))?;
        let args = scope.args.iter().cloned().chain(ids.iter().map(|id| (*id).into()));
        for id in rows.query_map(params_from_iter(args), |row| row.get::<_, i64>(0))? { here.insert(id?); }
    }
    Ok(ids.iter().copied().filter(|id| here.contains(id)).collect())
}

/// What each list of the week has, making those that are missing. One that
/// chose nothing is tried again the next time; and a library that doubled
/// since Monday, as a new one does while it is scanned, starts over.
fn this_week(lib: &Library, now: i64) -> Result<Vec<Vec<i64>>, EvalError> {
    let _one = MAKING.lock().unwrap_or_else(|e| e.into_inner());
    let (monday, path) = (monday(lib, now)?, file(lib));
    let tracks: i64 = lib.connection().query_row("SELECT count(*) FROM tracks", [], |row| row.get(0))?;
    let mut week = path.as_deref().and_then(read)
        .filter(|week| week.version == VERSION && week.monday == monday && tracks <= week.tracks.saturating_mul(2))
        .unwrap_or(Week { version: VERSION, monday, tracks, lists: BTreeMap::new() });
    let (mut made, mut out) = (false, Vec::with_capacity(KEYS.len()));
    for key in KEYS {
        let kept = week.lists.get(key).map_or(&[][..], |ids| &ids[..ids.len().min(MAX_EVALUATED_TRACKS as usize)]);
        let mut ids = still_here(lib, kept)?;
        if let (true, Some(preset)) = (ids.is_empty(), preset_by_key(key)) {
            ids = evaluate(lib, &preset.definition, now)?.ids;
            if !ids.is_empty() { week.lists.insert(key.to_string(), ids.clone()); made = true; }
        }
        out.push(ids);
    }
    if let (true, Some(path)) = (made, path) {
        if let Err(error) = write(&path, &week) { eprintln!("smart-lists: the week's lists were not kept: {error}"); }
    }
    Ok(out)
}

/// The week's lists that have tracks, as the Home shows them:
/// `[{id, name, count, covers}]`.
pub fn shelf(lib: &Library, now: i64) -> Value {
    let lists = this_week(lib, now).unwrap_or_default();
    json!(lists.iter().zip(1i64..).filter(|(ids, _)| !ids.is_empty()).map(|(ids, n)| {
        let mut covers: Vec<String> = Vec::new();
        for row in lib.tracks_by_ids(&ids[..ids.len().min(COVER_ROWS)]).unwrap_or_default() {
            match row.artwork_path { Some(art) if covers.len() < COVERS && !covers.contains(&art) => covers.push(art), _ => {} }
        }
        json!({ "id": -n, "name": name(-n), "count": ids.len(), "covers": covers })
    }).collect::<Vec<_>>())
}

/// One of the week's lists: what its page says, and its tracks.
pub fn page(lib: &Library, id: i64, now: i64) -> (Value, Vec<BrowseTrack>) {
    let Some(preset) = preset(id) else { return (json!({ "id": 0 }), Vec::new()) };
    let read = this_week(lib, now).and_then(|lists| {
        let ids = lists.into_iter().nth((-1 - id) as usize).unwrap_or_default();
        let rows = ids.chunks(ROWS_AT_ONCE).map(|ids| lib.tracks_by_ids(ids)).collect::<Result<Vec<_>, _>>()?;
        Ok(rows.concat())
    });
    let (rows, error) = match read { Ok(rows) => (rows, String::new()), Err(error) => (Vec::new(), crate::document::failure(&error)) };
    let page = json!({ "id": id, "weekly": true, "name": i18n::t(preset.name), "description": "", "visible": false, "mode": "",
        "rules": [], "bounds": words::order_and_limit(&preset.definition), "error": error, "matched": rows.len(), "count": rows.len(),
        "duration_ms": rows.iter().map(|row| row.duration_ms).sum::<u64>(),
        "empty": if rows.is_empty() { i18n::t(i18n::mark("Nothing goes here this week.")) } else { String::new() } });
    (page, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Friday.
    const NOW: i64 = 1_800_000_000;
    const DAY: i64 = 86_400;

    struct Home(PathBuf, Library);
    impl Drop for Home { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    fn home(name: &str) -> Home {
        let folder = std::env::temp_dir().join(format!("chilpa-weekly-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let lib = Library::open(&folder.join("library.db")).unwrap();
        lib.source_id("local", "default").unwrap();
        let home = Home(folder, lib);
        add(&home.1, 1..=20);
        home
    }
    fn add(lib: &Library, ids: std::ops::RangeInclusive<i64>) {
        let source = lib.source_id("local", "default").unwrap();
        for id in ids {
            lib.connection().execute("INSERT INTO tracks(id, source_id, external_id, title, artist, duration_ms, added_at, present) VALUES (?1, ?2, ?3, 'T', 'A', 1000, ?4, 1)",
                rusqlite::params![id, source, format!("/{id}.flac"), NOW - DAY]).unwrap();
        }
    }
    fn listen(lib: &Library, id: i64, at: i64) {
        let source = lib.source_id("local", "default").unwrap();
        for i in 0..2 { lib.log_play(Some(id), Some(source), at + i, 1000, 1000, false, None, None, true).unwrap(); }
    }
    fn ids(lib: &Library, id: i64, now: i64) -> Vec<i64> { page(lib, id, now).1.iter().map(|row| row.id).collect() }
    fn shown(lib: &Library, now: i64) -> Vec<i64> { shelf(lib, now).as_array().unwrap().iter().map(|list| list["id"].as_i64().unwrap()).collect() }

    #[test]
    fn a_week_s_lists_stay_until_monday_whatever_is_played() {
        let home = home("stay");
        let lib = &home.1;
        assert_eq!(shown(lib, NOW), [-1, -4], "nothing was played yet");
        let never = ids(lib, -1, NOW);
        assert_eq!(never.len(), 20);
        listen(lib, never[0], NOW);
        assert_eq!(ids(lib, -1, NOW + DAY), never, "the same tracks in the same order");
        assert_eq!(ids(lib, -2, NOW + DAY), [never[0]], "one that had nothing is made when it has");
        assert_eq!(shown(lib, NOW + DAY), [-1, -2, -3, -4]);
        let next = ids(lib, -1, NOW + 4 * DAY);
        assert!(next.len() == 19 && !next.contains(&never[0]), "on Monday it is chosen again");
        assert!(crate::store::list(lib).unwrap().is_empty(), "none of them is a playlist");
    }

    #[test]
    fn the_week_begins_on_monday() {
        let home = home("monday");
        let day = |n: i64| monday(&home.1, NOW + n * DAY).unwrap();
        // Friday the 15th; the 17th is a Sunday and the 18th the next Monday.
        assert_eq!((day(0), day(2), day(3), day(4)), ("2027-01-11".into(), "2027-01-11".into(), "2027-01-18".into(), "2027-01-18".into()));
    }

    #[test]
    fn what_the_listener_no_longer_has_leaves_and_a_library_that_grew_starts_over() {
        let home = home("change");
        let lib = &home.1;
        assert_eq!(ids(lib, -4, NOW).len(), 20);
        lib.connection().execute("UPDATE tracks SET present = 0 WHERE id = 3", []).unwrap();
        let left = ids(lib, -4, NOW);
        assert!(left.len() == 19 && !left.contains(&3));
        add(lib, 21..=30);
        assert_eq!(ids(lib, -4, NOW).len(), 19, "a few more wait for Monday");
        add(lib, 31..=50);
        assert_eq!(ids(lib, -4, NOW).len(), 49);
    }

    #[test]
    fn any_other_id_is_no_list() {
        let home = home("other");
        for id in [-5, 0, i64::MIN, i64::MAX] {
            assert_eq!(page(&home.1, id, NOW).0["id"], 0);
            assert_eq!(name(id), "");
        }
        std::fs::write(home.0.join(FILE), "not a week").unwrap();
        assert_eq!(ids(&home.1, -1, NOW).len(), 20, "a file that cannot be read is made again");
    }
}
