//! One record kept by several sources is one recording of its works.
//!
//! A server that serves this computer's own folders has every record twice,
//! and often with poorer tags: the same suite by "Anonymous". Works are read
//! from one copy of each record, and the others only say which sources have it.
//!
//! Two records are copies when different sources keep them under the same
//! title, with as many tracks and nearly the same length: a pianist's two
//! takes of one work, years apart, share all but the last. Each source credits
//! a record its own way, all its soloists or the first, so the artist only
//! counts on a short record, which another could match by chance. Two records
//! of one source are never copies.
use super::Library;
use crate::store::query::fold;
use std::{collections::{HashMap, HashSet}, hash::{DefaultHasher, Hash, Hasher}, sync::Arc};

/// How far apart copies may be for each of their tracks: a server that counts
/// whole seconds.
const PER_TRACK_MS: u64 = 1_000;
/// With fewer tracks than these, copies must share a word of their artist.
const SHORT: usize = 5;

/// Which tracks works are read from.
#[derive(Clone, Copy, Debug, Default)]
pub struct WorkScope<'a> {
    /// Sources left out, as `provider:instance`.
    pub excluded: &'a [String],
    /// Reads every copy of a record: a recording opened by its own key.
    pub every_copy: bool,
}

/// A record as what tells a copy of it.
#[derive(Clone, Debug)]
pub struct Edition {
    pub title: String,
    pub artist: String,
    pub tracks: usize,
    pub duration_ms: u64,
}

impl Edition {
    /// What copies share to the letter, as a number: a library has thousands.
    fn key(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        (fold(self.title.trim()), self.tracks).hash(&mut hasher);
        hasher.finish()
    }
}

#[derive(Clone)]
struct Kept { album: i64, source: Arc<str>, artist: String, duration_ms: u64 }

fn share_a_word(a: &str, b: &str) -> bool {
    let words = |name: &str| fold(name).split(|c: char| !c.is_alphanumeric()).filter(|word| word.chars().count() > 2).map(str::to_string).collect::<HashSet<_>>();
    fold(a) == fold(b) || !words(a).is_disjoint(&words(b))
}

/// The records works are read from, and the copies left out for them.
#[derive(Clone, Default)]
pub struct WorkCopies {
    kept: HashMap<u64, Vec<Kept>>,
    hidden: HashSet<i64>,
    also: HashMap<i64, Vec<String>>,
}

impl WorkCopies {
    /// Counts one more record. It is left out when another source's copy of
    /// it came before; `label` is what its source is shown as.
    pub fn add(&mut self, album: i64, source: &str, label: &str, edition: &Edition) {
        if edition.title.trim().is_empty() || edition.duration_ms == 0 { return; }
        let near = |other: u64| other.abs_diff(edition.duration_ms) <= PER_TRACK_MS * edition.tracks as u64;
        let by_same = |artist: &str| edition.tracks >= SHORT || share_a_word(artist, &edition.artist);
        let records = self.kept.entry(edition.key()).or_default();
        // One kept record stands for one copy of each source.
        let own = |album: i64, also: &HashMap<i64, Vec<String>>| also.get(&album).is_some_and(|held| held.iter().any(|name| name == label));
        match records.iter().find(|kept| &*kept.source != source && near(kept.duration_ms) && by_same(&kept.artist) && !own(kept.album, &self.also)) {
            Some(kept) => {
                self.hidden.insert(album);
                self.also.entry(kept.album).or_default().push(label.to_string());
            }
            None => records.push(Kept { album, source: source.into(), artist: edition.artist.clone(), duration_ms: edition.duration_ms }),
        }
    }

    /// With every record counted: what is only needed to count more is freed.
    pub fn counted(mut self) -> Self { self.kept = HashMap::new(); self }

    pub fn hides(&self, album: i64) -> bool { self.hidden.contains(&album) }

    /// The other sources that have `album`, as they are shown.
    pub fn also(&self, album: i64) -> &[String] { self.also.get(&album).map_or(&[], Vec::as_slice) }

    /// ` AND` and the condition that leaves the copies out, or nothing.
    fn clause(&self) -> String {
        if self.hidden.is_empty() { return String::new(); }
        let mut ids: Vec<_> = self.hidden.iter().copied().collect();
        ids.sort_unstable();
        format!(" AND coalesce(t.album_id, 0) NOT IN ({})", ids.iter().map(i64::to_string).collect::<Vec<_>>().join(","))
    }
}

/// The copies read last, for as long as the library stays as it was.
pub(super) type Held = std::cell::RefCell<Option<((i64, u64), Vec<String>, Arc<WorkCopies>)>>;

impl Library {
    /// The library's copies, without the `excluded` sources: the record with
    /// more tracks that name a composer or a work is read, then this
    /// computer's own, then the one added first.
    pub fn work_copies(&self, excluded: &[String]) -> rusqlite::Result<Arc<WorkCopies>> {
        let revision = self.read_revision().ok();
        if let Some((held, without, copies)) = &*self.copies.borrow() {
            if Some(*held) == revision && without == excluded { return Ok(copies.clone()); }
        }
        let mut statement = self.db.prepare(
            "SELECT t.album_id, a.title, a.album_artist, s.provider || ':' || s.instance AS source,
                CASE WHEN s.provider = 'local' THEN '' ELSE coalesce(nullif(s.label, ''), s.provider) END,
                count(*), sum(max(0, t.duration_ms))
             FROM tracks t JOIN sources s ON s.id = t.source_id JOIN albums a ON a.id = t.album_id
             WHERE t.present = 1 AND s.enabled = 1 AND source NOT IN (SELECT value FROM json_each(?1))
             GROUP BY t.album_id HAVING count(DISTINCT t.source_id) = 1
             ORDER BY sum(coalesce(t.work, '') <> '' OR EXISTS (SELECT 1 FROM track_composers c WHERE c.track_id = t.id)) DESC,
                s.provider <> 'local', t.album_id",
        )?;
        let mut rows = statement.query([serde_json::to_string(excluded).unwrap_or_else(|_| "[]".into())])?;
        let mut copies = WorkCopies::default();
        while let Some(row) = rows.next()? {
            let edition = Edition { title: row.get(1)?, artist: row.get(2)?, tracks: row.get::<_, i64>(5)? as usize, duration_ms: row.get::<_, i64>(6)?.max(0) as u64 };
            copies.add(row.get(0)?, &row.get::<_, String>(3)?, &row.get::<_, String>(4)?, &edition);
        }
        let copies = Arc::new(copies);
        if let Some(revision) = revision { *self.copies.borrow_mut() = Some((revision, excluded.to_vec(), copies.clone())); }
        Ok(copies)
    }

    /// The steps every reading of works starts with, over `scope`.
    pub(super) fn works_in(&self, scope: WorkScope<'_>) -> rusqlite::Result<String> {
        let mut condition = self.blacklist_shown()?.track("t");
        if !scope.excluded.is_empty() {
            let names: Vec<_> = scope.excluded.iter().map(|name| format!("'{}'", name.replace('\'', "''"))).collect();
            condition += &format!(" AND s.provider || ':' || s.instance NOT IN ({})", names.join(","));
        }
        if !scope.every_copy { condition += &self.work_copies(scope.excluded)?.clause(); }
        Ok(super::compositions::WORKS.replacen("/* shown */", &condition, 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Library {
        let lib = Library::in_memory().unwrap();
        lib.connection().execute_batch("INSERT INTO sources(id,provider,instance,label) VALUES (1,'local','default',''),(2,'subsonic','x','Attic');
            INSERT INTO albums(id,title,album_artist,folder) VALUES (1,'Duologues','Trio','a'),(2,'Duologues','Trio','b'),(3,'Suites','Cellist','c'),(4,'Suites','Cellist','d'),(5,'Suites','Cellist','e');
            INSERT INTO tracks(id,source_id,external_id,title,album_id,track_number,work,added_at,duration_ms) VALUES
            (1,1,'/1','Suite: I. A',1,1,'Suite',1,60000),(2,1,'/2','Suite: II. B',1,2,'Suite',1,60000),
            (3,2,'3','Suite: I. A',2,1,'Suite',1,60200),(4,2,'4','Suite: II. B',2,2,'Suite',1,60100),
            (5,1,'/5','Solo',3,1,'Solo',1,60000),(6,2,'6','Solo',4,1,'Solo',1,90000),(7,1,'/7','Solo',5,1,'Solo',1,60000);").unwrap();
        for (id, name) in [(1, "Writer"), (2, "Writer"), (3, "Anonymous"), (4, "Anonymous"), (5, "Other"), (6, "Other"), (7, "Other")] {
            lib.set_track_composers(id, &[name.into()]).unwrap();
        }
        lib.rebuild_composers().unwrap();
        lib
    }

    fn found(lib: &Library, scope: WorkScope<'_>) -> Vec<(String, Vec<String>, usize)> {
        let mut found = Vec::new();
        lib.visit_compositions_filtered(scope, "", "", "".into(), "", false, &[], false, |work| found.push((work.title, work.composers, work.recordings))).unwrap();
        found
    }

    #[test]
    fn a_record_two_sources_keep_is_one_recording() {
        let lib = library();
        let one = |title: &str, name: &str, recordings| (title.to_string(), vec![name.to_string()], recordings);
        assert_eq!(found(&lib, WorkScope::default()), [one("Solo", "Other", 3), one("Suite", "Writer", 1)],
            "another length is another take, and two records of one source stay two");
        assert_eq!(lib.composition_count("", "").unwrap(), 2);
        let copies = lib.work_copies(&[]).unwrap();
        assert_eq!(copies.also(1), ["Attic"]);
        assert!(copies.hides(2) && !copies.hides(1));
        assert_eq!(found(&lib, WorkScope { every_copy: true, ..Default::default() }).len(), 3);
    }

    #[test]
    fn the_artist_only_tells_short_records_apart() {
        let record = |artist: &str, tracks: usize| Edition { title: "Duologues".into(), artist: artist.into(), tracks, duration_ms: 200_000 * tracks as u64 };
        let hidden = |a: &str, b: &str, tracks| {
            let mut copies = WorkCopies::default();
            copies.add(1, "local:default", "", &record(a, tracks));
            copies.add(2, "server:x", "Attic", &record(b, tracks));
            copies.hides(2)
        };
        assert!(hidden("Rachel & Lucie", "Rachel", 34) && hidden("Various Artists", "J.S.Bach", 12));
        assert!(hidden("Rachel & Lucie", "Rachel", 1) && !hidden("Rachel", "Another", 1), "two singles of one title");
    }

    #[test]
    fn a_copy_stands_when_the_other_source_is_left_out() {
        let lib = library();
        let without = ["local:default".to_string()];
        let found = found(&lib, WorkScope { excluded: &without, ..Default::default() });
        assert_eq!(found.iter().map(|(title, by, _)| (title.as_str(), by[0].as_str())).collect::<Vec<_>>(), [("Solo", "Other"), ("Suite", "Anonymous")]);
        lib.connection().execute("UPDATE tracks SET present = 0 WHERE source_id = 1", []).unwrap();
        assert!(!lib.work_copies(&[]).unwrap().hides(2), "a copy no longer left is read again");
    }

    #[test]
    fn the_copy_with_credits_is_read_before_this_computer_s() {
        let lib = library();
        lib.connection().execute_batch("DELETE FROM track_composers WHERE track_id IN (1, 2); UPDATE tracks SET work = NULL WHERE id IN (1, 2);").unwrap();
        let copies = lib.work_copies(&[]).unwrap();
        assert!(copies.hides(1));
        assert_eq!(copies.also(2), [""]);
    }
}
