//! Covers for the records that have none: which release each one is, by its
//! MusicBrainz identity or by its exact title and artist, and the front
//! cover the Cover Art Archive has of it.
//!
//! One thread, one record at a time, until the list ends, the service stops
//! answering or whoever started it lets go. Network, disk, policy and which
//! records lack a cover are the host's.
use chilpa_meta::{cover_art, musicbrainz, Http, Net};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc, Mutex};
use std::time::Duration;

/// The side a cover is asked at, and as it was uploaded when there is none.
const SIDES: [u32; 2] = [1200, cover_art::ORIGINAL];
const LARGEST: usize = 25 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_secs(30);
/// Records in a row nobody answered for: the service is down.
const SILENT: usize = 5;
/// Covers that wait to be taken before the search does.
const WAITING: usize = 8;

/// A record without a cover.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub id: i64,
    pub title: String,
    pub artist: String,
    /// Its MusicBrainz release, or nothing.
    pub mbid: String,
    /// Zero when it is not known.
    pub year: i64,
}

/// What the application lends.
pub trait Host: Send + 'static {
    /// Whether MusicBrainz and the archive may be asked now.
    fn allowed(&self) -> bool;
    fn http(&self) -> &dyn Http;
    /// Writes the picture down; `None` when it is not one.
    fn keep(&self, record: i64, bytes: &[u8]) -> Option<PathBuf>;
    fn net(&self) -> Net<'_> { Net::musicbrainz(self.http()) }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress { pub running: bool, pub done: usize, pub total: usize,
    /// It ended early: nobody answered.
    pub stopped: bool }

/// A search on its way. Dropping it stops it.
pub struct Search { alive: Arc<AtomicBool>, progress: Arc<Mutex<Progress>>, found: mpsc::Receiver<(i64, PathBuf)> }

impl Search {
    /// Looks for the cover of everything `records` gives, which is asked on
    /// the search's own thread.
    pub fn start(host: impl Host, records: impl FnOnce() -> Vec<Record> + Send + 'static) -> Self {
        let alive = Arc::new(AtomicBool::new(true));
        let progress = Arc::new(Mutex::new(Progress { running: true, ..Default::default() }));
        let (give, found) = mpsc::sync_channel(WAITING);
        let (going, told) = (alive.clone(), progress.clone());
        let spawned = std::thread::Builder::new().name("chilpa-missing-covers".into()).spawn(move || {
            let tell = |change: &dyn Fn(&mut Progress)| change(&mut told.lock().unwrap_or_else(|error| error.into_inner()));
            let records = records();
            tell(&|progress| progress.total = records.len());
            let mut silent = 0;
            for record in &records {
                if !going.load(Ordering::Acquire) || !host.allowed() { break; }
                if silent == SILENT { tell(&|progress| progress.stopped = true); break; }
                match look(&host, record, &going) {
                    Ok(None) => silent = 0,
                    // Nobody takes it any more.
                    Ok(Some(path)) => if give.send((record.id, path)).is_err() { break } else { silent = 0 },
                    Err(()) => silent += 1,
                }
                tell(&|progress| progress.done += 1);
            }
            tell(&|progress| progress.running = false);
        });
        if spawned.is_err() { progress.lock().unwrap_or_else(|error| error.into_inner()).running = false; }
        Self { alive, progress, found }
    }

    pub fn progress(&self) -> Progress { *self.progress.lock().unwrap_or_else(|error| error.into_inner()) }

    /// The next cover found: whose it is, and where it was written.
    pub fn take(&self) -> Option<(i64, PathBuf)> { self.found.try_recv().ok() }
}

impl Drop for Search {
    fn drop(&mut self) { self.alive.store(false, Ordering::Release); }
}

/// `Err` when somebody did not answer.
fn look(host: &dyn Host, record: &Record, going: &AtomicBool) -> Result<Option<PathBuf>, ()> {
    if let Some(path) = front(host, record.id, going, &|side| cover_art::release_front(&record.mbid, side).ok())? { return Ok(Some(path)); }
    if record.artist.trim().is_empty() || !going.load(Ordering::Acquire) { return Ok(None); }
    let hits = musicbrainz::search(&host.net(), &record.title, &record.artist, "").map_err(|_| ())?;
    let Some(group) = group(record, &hits) else { return Ok(None) };
    front(host, record.id, going, &|side| cover_art::group_front(&group, side).ok())
}

/// The one group of releases with that title and artist. Records that share
/// both are told apart by their year, or not at all. An answer cut short may
/// lack one of them, so there the year has to agree as well.
fn group(record: &Record, hits: &[chilpa_meta::release::Hit]) -> Option<String> {
    let same: Vec<_> = hits.iter().filter(|hit| !hit.release_group_id.is_empty() && alike(&hit.title, &record.title) && alike(&hit.artist, &record.artist)).collect();
    let only = |groups: BTreeSet<&str>| (groups.len() == 1).then(|| groups.into_iter().next().unwrap_or_default().to_string());
    let whole = hits.len() < musicbrainz::ROWS;
    only(same.iter().map(|hit| hit.release_group_id.as_str()).collect()).filter(|_| whole).or_else(|| {
        let year = (record.year > 0).then(|| record.year.to_string())?;
        only(same.iter().filter(|hit| hit.date.starts_with(&year)).map(|hit| hit.release_group_id.as_str()).collect())
    })
}

/// The same words, whatever their capitals and punctuation.
fn alike(a: &str, b: &str) -> bool {
    let plain = |text: &str| text.chars().filter(|letter| letter.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let (a, b) = ((plain(a), a.trim()), (plain(b), b.trim()));
    if a.0.is_empty() { a.1 == b.1 } else { a.0 == b.0 }
}

fn front(host: &dyn Host, id: i64, going: &AtomicBool, address: &dyn Fn(u32) -> Option<String>) -> Result<Option<PathBuf>, ()> {
    for side in SIDES {
        let Some(url) = address(side) else { return Ok(None) };
        if !going.load(Ordering::Acquire) || !host.allowed() { return Ok(None); }
        let reply = host.http().get(&url, "image/*", PATIENCE, LARGEST).map_err(|_| ())?;
        match reply.status {
            200 => if let Some(path) = host.keep(id, &reply.body) { return Ok(Some(path)); },
            status if status == 429 || status >= 500 => return Err(()),
            _ => {}
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chilpa_meta::Reply;

    const BLUE: &str = "ca891d65-d9b0-4258-89f7-e6ba29d83767";
    const GREEN: &str = "0b1c5b6e-6d1f-4a3a-9d8f-2f1c9b7f6a11";

    /// What MusicBrainz answers, which covers the archive has, and what was asked.
    struct Fake { releases: String, covers: Vec<String>, status: u16, asked: Arc<Mutex<Vec<String>>> }
    impl Http for Fake {
        fn get(&self, url: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            self.asked.lock().unwrap().push(url.into());
            let (status, body) = if self.status != 200 { (self.status, String::new()) }
                else if !url.starts_with(cover_art::HOST) { (200, self.releases.clone()) }
                else if self.covers.iter().any(|cover| url.ends_with(cover)) { (200, "picture".into()) }
                else { (404, String::new()) };
            Ok(Reply { status, headers: Default::default(), body: body.into() })
        }
    }
    impl Host for Fake {
        fn allowed(&self) -> bool { true }
        fn http(&self) -> &dyn Http { self }
        fn keep(&self, record: i64, bytes: &[u8]) -> Option<PathBuf> { (bytes == b"picture").then(|| format!("/{record}").into()) }
        fn net(&self) -> Net<'_> { Net::free(self) }
    }
    fn release(title: &str, artist: &str, date: &str, group: &str) -> String {
        format!(r#"{{"id":"{GREEN}","title":"{title}","date":"{date}","artist-credit":[{{"name":"{artist}"}}],"release-group":{{"id":"{group}"}}}}"#)
    }
    fn fake(releases: &[String], covers: &[&str], status: u16) -> Fake {
        Fake { releases: format!(r#"{{"releases":[{}]}}"#, releases.join(",")), covers: covers.iter().map(|cover| cover.to_string()).collect(), status, asked: Arc::default() }
    }
    fn record(title: &str, mbid: &str, year: i64) -> Record { Record { id: 7, title: title.into(), artist: "Weezer".into(), mbid: mbid.into(), year } }
    fn found(host: Fake, records: Vec<Record>) -> (Vec<i64>, Progress) {
        let search = Search::start(host, move || records);
        let mut ids = Vec::new();
        for _ in 0..2_000 {
            let running = search.progress().running;
            while let Some((id, _)) = search.take() { ids.push(id); }
            if !running { return (ids, search.progress()); }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the search never ended");
    }

    #[test]
    fn a_release_that_is_known_is_not_searched_for() {
        let host = fake(&[], &[&format!("release/{BLUE}/front-1200")], 200);
        let asked = host.asked.clone();
        assert_eq!(found(host, vec![record("Pinkerton", BLUE, 0)]).0, [7]);
        assert_eq!(asked.lock().unwrap().len(), 1);
    }

    #[test]
    fn only_the_same_title_and_artist_give_a_cover() {
        let covers = format!("release-group/{BLUE}/front-1200");
        let host = |title: &str, artist: &str| fake(&[release(title, artist, "1996", BLUE)], &[&covers], 200);
        assert_eq!(found(host("PINKERTON!", "Weezer"), vec![record("Pinkerton", "", 0)]).0, [7]);
        assert!(found(host("Pinkerton Live", "Weezer"), vec![record("Pinkerton", "", 0)]).0.is_empty());
        assert!(found(host("Pinkerton", "Somebody"), vec![record("Pinkerton", "", 0)]).0.is_empty());
    }

    #[test]
    fn two_records_of_one_name_are_told_apart_by_their_year_or_left_alone() {
        let both = [release("Weezer", "Weezer", "1994-05-10", BLUE), release("Weezer", "Weezer", "2001-05-15", GREEN)];
        let covers = [format!("release-group/{BLUE}/front-1200"), format!("release-group/{GREEN}/front-1200")];
        let host = || fake(&both, &[&covers[0], &covers[1]], 200);
        let one = host();
        let seen = one.asked.clone();
        assert_eq!(found(one, vec![record("Weezer", "", 2001)]).0, [7]);
        assert!(seen.lock().unwrap().last().unwrap().contains(GREEN));
        assert!(found(host(), vec![record("Weezer", "", 0)]).0.is_empty(), "either could be it");
    }

    #[test]
    fn a_full_answer_with_one_of_them_needs_the_year_to_agree() {
        let blue = vec![release("Weezer", "Weezer", "1994-05-10", BLUE); musicbrainz::ROWS];
        let covers = format!("release-group/{BLUE}/front-1200");
        assert!(found(fake(&blue, &[&covers], 200), vec![record("Weezer", "", 2001)]).0.is_empty());
        assert_eq!(found(fake(&blue, &[&covers], 200), vec![record("Weezer", "", 1994)]).0, [7]);
    }

    #[test]
    fn one_record_nobody_answered_for_does_not_end_the_search() {
        struct Once(Fake, Mutex<bool>);
        impl Http for Once {
            fn get(&self, url: &str, accept: &str, timeout: Duration, most: usize) -> Result<Reply, String> {
                if !std::mem::replace(&mut *self.1.lock().unwrap(), true) { return Err("cut".into()); }
                self.0.get(url, accept, timeout, most)
            }
        }
        impl Host for Once {
            fn allowed(&self) -> bool { true }
            fn http(&self) -> &dyn Http { self }
            fn keep(&self, record: i64, bytes: &[u8]) -> Option<PathBuf> { self.0.keep(record, bytes) }
        }
        let search = Search::start(Once(fake(&[], &[&format!("release/{BLUE}/front-1200")], 200), Mutex::new(false)), || vec![record("Pinkerton", BLUE, 0); 3]);
        for _ in 0..2_000 { if !search.progress().running { break; } std::thread::sleep(Duration::from_millis(5)); }
        assert_eq!(search.progress(), Progress { running: false, done: 3, total: 3, stopped: false });
        assert_eq!(std::iter::from_fn(|| search.take()).count(), 2);
    }

    #[test]
    fn a_service_that_is_down_ends_the_search_and_the_rest_is_not_counted() {
        let host = fake(&[], &[], 500);
        let asked = host.asked.clone();
        let (ids, progress) = found(host, vec![record("Pinkerton", BLUE, 0); 40]);
        assert_eq!((ids.len(), progress), (0, Progress { running: false, done: SILENT, total: 40, stopped: true }));
        assert_eq!(asked.lock().unwrap().len(), SILENT);
    }
}
