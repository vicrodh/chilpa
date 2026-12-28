//! The covers a mixed playlist's mosaic lacks, asked of its sources a list at
//! a time and kept with the records, so they are there the next time.

use crate::source_catalog::ListCover;
use crate::{source_opener, Chilpa};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::time::{Duration, Instant};

const MOSAIC: usize = 4;
/// Records asked of a list before leaving it with what it has.
const TRIED: usize = 12;
const STEP: Duration = Duration::from_millis(500);
const PATIENCE: Duration = Duration::from_secs(30);
/// How long a record without an answer is left alone, and how many times all
/// of them are looked at again: a source may start after the window does.
const REST: Duration = Duration::from_secs(60);
const ROUNDS: u8 = 5;

#[derive(Default)]
pub(crate) struct State {
    stale: bool,
    lists: VecDeque<i64>,
    list: Option<List>,
    failed: HashMap<String, Instant>,
    pub(crate) next: Option<Instant>,
    again: Option<Instant>,
    rounds: u8,
}

struct List {
    need: usize,
    waiting: VecDeque<(i64, String)>,
    asked: Vec<(i64, String, Instant)>,
    here: Vec<(i64, String)>,
}

impl State {
    /// The playlists were read: one may be new, or hold something else.
    pub(crate) fn look_again(&mut self) { self.stale = true; }
}

impl Chilpa {
    /// One step, asked with every tick of the window. True when a list got
    /// covers and whoever shows it has to read them.
    pub(crate) fn fill_playlist_covers(&mut self) -> bool {
        let now = Instant::now();
        if self.playlist_covers.next.is_some_and(|at| now < at) || !self.catalog.loaded() { return false; }
        self.playlist_covers.next = Some(now + STEP);
        if self.playlist_covers.list.is_none() {
            let Some(id) = self.next_list_to_fill(now) else { return false };
            self.playlist_covers.list = self.list_to_fill(id, now);
        }
        let Some(mut list) = self.playlist_covers.list.take() else { return false };
        for (album, entry, since) in std::mem::take(&mut list.asked) { self.ask_cover(&mut list, album, entry, since, now); }
        while list.here.len() + list.asked.len() < list.need {
            let Some((album, entry)) = list.waiting.pop_front() else { break };
            self.ask_cover(&mut list, album, entry, now, now);
        }
        if !list.asked.is_empty() {
            self.playlist_covers.list = Some(list);
            return false;
        }
        if list.here.is_empty() { return false; }
        match self.library().map(|lib| lib.keep_source_covers(&list.here)) {
            Some(Ok(())) => true,
            Some(Err(error)) => { eprintln!("playlists: the covers of a list were not kept: {error}"); false }
            None => false,
        }
    }

    fn ask_cover(&mut self, list: &mut List, album: i64, entry: String, since: Instant, now: Instant) {
        match self.catalog.cover_for_list(&entry) {
            ListCover::Here(path) if Path::new(&path).is_absolute() => list.here.push((album, path)),
            ListCover::Coming if now.duration_since(since) < PATIENCE => list.asked.push((album, entry, since)),
            _ => {
                let state = &mut self.playlist_covers;
                state.failed.insert(entry, now);
                if state.rounds < ROUNDS { state.again = Some(now + REST); }
            }
        }
    }

    fn next_list_to_fill(&mut self, now: Instant) -> Option<i64> {
        if let Some(id) = self.playlist_covers.lists.pop_front() { return Some(id); }
        let state = &mut self.playlist_covers;
        let due = state.again.is_some_and(|at| at <= now);
        if !state.stale && !due { return None; }
        state.stale = false;
        if due { state.again = None; state.rounds += 1; }
        state.failed.retain(|_, at| now.duration_since(*at) < REST);
        let lists = self.library()?.playlists().ok()?.into_iter()
            .filter(|list| list.provider == "local" && list.shown_artwork().is_none_or(str::is_empty)).map(|list| list.id).collect();
        self.playlist_covers.lists = lists;
        self.playlist_covers.lists.pop_front()
    }

    fn list_to_fill(&mut self, id: i64, now: Instant) -> Option<List> {
        let lib = self.library()?;
        let need = MOSAIC.saturating_sub(lib.playlist_covers(id, MOSAIC).ok()?.len());
        if need == 0 { return None; }
        let missing = lib.playlist_records_without_cover(id, source_opener::PROVIDER).ok()?;
        let failed = &self.playlist_covers.failed;
        let waiting: VecDeque<_> = missing.into_iter().take(TRIED)
            .filter(|record| failed.get(&record.entry).is_none_or(|at| now.duration_since(*at) >= REST))
            .map(|record| (record.album_id, record.entry)).collect();
        (!waiting.is_empty()).then(|| List { need, waiting, asked: Vec::new(), here: Vec::new() })
    }
}
