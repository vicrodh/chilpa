//! Queue entries that cannot be played this run, and what the queue does
//! when one comes up.
//!
//! The player passes over a track that will not open or breaks partway, and
//! says which and why (`PlayerEvent::Skipped`); it fails only on the output,
//! or when nothing it reached could play. The facade does not read the
//! failure's text. Before the player gets there, it judges the entries
//! itself: a local file it looks for, and a server's or a source's item the
//! opener reports when it fails to open it. What is found unavailable, or
//! what the player passed over, is marked for the run and left out of the
//! player's walk in the queue's own order, so shuffle, repeat and the stop
//! mark still hold. A failure once a track of the launch has started, or with
//! something playable where the player was going, is the output's, and stops
//! playback as it always did: an unplugged DAC must not walk the whole queue.

use std::collections::{HashMap, VecDeque};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::plays::Fate;
use crate::{Chilpa, NowPlaying, Relaunch, Repeat, TrackRow};

/// Why an entry cannot be played.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Unavailable {
    /// The file, or the disc image it is read from, is not where the queue
    /// says.
    Missing,
    /// It is there and may not be read.
    NoAccess,
    /// Its server or source could not open it, and said why.
    /// It is there and the player could not read it: it would not open, or
    /// it broke partway. The player passed over it and said why.
    Unreadable(String),
    /// The plugin of its source, named here by its id, said that its service
    /// is down. The player passed over it like any other.
    Outage(String),
}

impl Unavailable {
    /// For the playback trace.
    fn said(&self) -> &str {
        match self {
            Unavailable::Missing => "missing",
            Unavailable::NoAccess => "no access",
            Unavailable::Unreadable(why) => why,
            Unavailable::Outage(_) => "service outage",
        }
    }
}

/// What one look at an entry says.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Look {
    Available,
    Unavailable(Unavailable),
    /// It cannot be told without the network or the drive.
    Unknown,
}

/// Looks for an entry's file, the way the player opens it. A server's or a
/// source's item, an address and a disc are not looked at: the network or
/// the drive would have to answer, and the window thread asks neither.
pub(crate) fn look(path: &str) -> Look {
    if path.is_empty() || chilpa_models::RemoteEntry::is_remote(path) || path.contains("://") || path.starts_with("cdda:") {
        return Look::Unknown;
    }
    // A track inside a disc image or a CUE sheet is as there as its file.
    let file = chilpa_models::inside::container_of(path).map_or_else(|| PathBuf::from(path), PathBuf::from);
    let judged = |error: std::io::Error| match error.kind() {
        ErrorKind::NotFound | ErrorKind::NotADirectory => Look::Unavailable(Unavailable::Missing),
        ErrorKind::PermissionDenied => Look::Unavailable(Unavailable::NoAccess),
        _ => Look::Unknown,
    };
    match std::fs::metadata(&file) {
        // Only a plain file is opened: opening a pipe waits for a writer.
        Ok(found) if found.is_file() => std::fs::File::open(&file).map_or_else(judged, |_| Look::Available),
        Ok(_) => Look::Unknown,
        Err(error) => judged(error),
    }
}

/// Where a walk along the queue ended.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Walk {
    /// The first entry worth trying; none when the pass found nothing.
    pub target: Option<usize>,
    /// The unavailable entries passed over, in the order walked.
    pub passed: Vec<usize>,
    /// The stop mark was on one of them: nothing after it plays.
    pub reached_mark: bool,
}

/// Walks `order` from `from`, itself first when `include`, the way the
/// player goes: one pass at most, back to the start only with `wrap`, rows
/// the listener removed passed in silence and unavailable ones collected.
pub(crate) fn walk(
    order: &[usize],
    from: usize,
    include: bool,
    wrap: bool,
    stop_after: Option<usize>,
    removed: impl Fn(usize) -> bool,
    mut unavailable: impl FnMut(usize) -> bool,
) -> Walk {
    let mut walk = Walk::default();
    let Some(at) = order.iter().position(|&index| index == from) else {
        walk.target = Some(from);
        return walk;
    };
    let (count, first) = (order.len(), usize::from(!include));
    for step in first..first + count {
        if at + step >= count && !wrap {
            break;
        }
        let index = order[(at + step) % count];
        if removed(index) {
            continue;
        }
        if !unavailable(index) {
            walk.target = Some(index);
            break;
        }
        walk.passed.push(index);
        if stop_after == Some(index) {
            walk.reached_mark = true;
            break;
        }
    }
    walk
}

/// An entry found unavailable, and the launch that found it.
struct Mark {
    why: Unavailable,
    launch: u64,
}

/// The run's unavailable entries.
#[derive(Default)]
pub(crate) struct State {
    /// By queue entry, so a track queued twice is judged once.
    marked: HashMap<String, Mark>,
    /// Launches so far. A mark made before the current one was handed to
    /// the player as a removed row, so it cannot be what the player failed on.
    launches: u64,
    /// Grows when the marks change, so the queue's rows are read again.
    revision: u64,
    reports: Reports,
}

impl State {
    pub(crate) fn reports(&self) -> Reports {
        self.reports.clone()
    }

    /// The source whose outage explains every mark of the run, when one does.
    fn outage(&self) -> Option<&str> {
        let mut marks = self.marked.values();
        let Unavailable::Outage(plugin) = &marks.next()?.why else { return None };
        marks.all(|mark| matches!(&mark.why, Unavailable::Outage(other) if other == plugin)).then_some(plugin.as_str())
    }
}

/// How fast the remote opener has been failing, told on the player's thread
/// as it happens. Every opener the facade installs shares it. What failed is
/// not kept here: the play that asked for the open says so itself, as a track
/// it passed over. Only that the last open of an entry met its source's
/// outage is, until that word comes or the entry is opened again.
#[derive(Clone, Default)]
pub(crate) struct Reports(Arc<Mutex<Held>>);

#[derive(Default)]
struct Held {
    failing: u32,
    last: Option<Instant>,
    /// Entries whose last open met an outage, oldest first, at most
    /// `OUTAGES`.
    outages: VecDeque<String>,
}

/// How many outages are kept. Opens that fail in a row are paced (`PACE`),
/// so this is over ten seconds of them, and the window reads every tick. One
/// dropped is counted as any other unavailable track.
const OUTAGES: usize = 64;

/// Failures further apart than this are not one burst.
const BURST: Duration = Duration::from_secs(3);
/// The wait before each remote open once a burst has failed twice: at most
/// five tries a second against a server that keeps saying no.
const PACE: Duration = Duration::from_millis(200);

impl Reports {
    /// The opener could not open an entry. `online` is false when no request
    /// went out, which is no reason to slow down.
    pub(crate) fn failed(&self, online: bool) {
        if online {
            let mut held = self.lock();
            let now = Instant::now();
            held.failing = if held.last.is_some_and(|at| now.duration_since(at) < BURST) { held.failing.saturating_add(1) } else { 1 };
            held.last = Some(now);
        }
    }

    /// An open of `entry` met its source's outage.
    pub(crate) fn outage(&self, entry: String) {
        let mut held = self.lock();
        held.outages.retain(|kept| *kept != entry);
        if held.outages.len() >= OUTAGES {
            held.outages.pop_front();
        }
        held.outages.push_back(entry);
    }

    /// Whether the last open of `entry` met an outage, which is then
    /// forgotten.
    pub(crate) fn take_outage(&self, entry: &str) -> bool {
        let mut held = self.lock();
        let at = held.outages.iter().position(|kept| kept == entry);
        at.is_some_and(|at| held.outages.remove(at).is_some())
    }

    /// How long the next remote open waits.
    pub(crate) fn pause(&self) -> Duration {
        let held = self.lock();
        pause(held.failing, held.last.map(|at| at.elapsed()))
    }

    fn lock(&self) -> MutexGuard<'_, Held> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Two failures in a burst open freely; from the third on, each open waits.
fn pause(failing: u32, since: Option<Duration>) -> Duration {
    match since {
        Some(since) if failing >= 2 && since < BURST => PACE,
        _ => Duration::ZERO,
    }
}

impl Chilpa {
    /// Before a launch: a run starts, unless this launch moves the output,
    /// and the start moves past what cannot be played. `None` when nothing
    /// from there can; the queue has then been ended.
    pub(crate) fn playable_start(&mut self, from: usize, why: Relaunch) -> Option<usize> {
        if why == Relaunch::Output {
            return Some(from);
        }
        // Moved to another output, what this run found unavailable stands.
        if why != Relaunch::Ahead { self.new_unavailable_run(); }
        let walk = self.walk_unavailable(from, true);
        match walk.target {
            Some(target) if !walk.reached_mark => Some(target),
            _ => {
                self.end_unplayable(from);
                None
            }
        }
    }

    /// A launch went out: what is marked from here on is marked during it.
    pub(crate) fn launch_counted(&mut self) {
        self.unavailable.launches += 1;
        if self.now.error.is_empty() {
            self.say_skipped();
        }
    }

    /// The rows the player passes without opening: the ones the listener
    /// removed and the ones found unavailable.
    pub(crate) fn removed_for_player(&self) -> Vec<bool> {
        if self.unavailable.marked.is_empty() {
            return self.removed.clone();
        }
        let gone = |index: usize| self.removed.get(index).copied().unwrap_or(false);
        (0..self.queue.len()).map(|index| gone(index) || self.marked_at(index)).collect()
    }

    /// A track started: what comes after it is looked at now, while it
    /// plays, and what cannot be played is taken out of the player's walk.
    /// The output stays open and gapless holds across the gap.
    pub(crate) fn look_past_unavailable(&mut self) {
        let at = self.now.index;
        if self.casting.active() || self.repeat == Repeat::One || self.stop_after == Some(at) {
            return;
        }
        let walk = self.walk_unavailable(at, false);
        self.leave_out(&walk.passed);
        // The listener asked to stop before what follows the mark, and
        // nothing between here and the mark can play.
        if walk.reached_mark {
            self.set_stop_after(Some(at));
        }
        if !walk.passed.is_empty() {
            self.say_skipped();
        }
    }

    /// The play in front of the window passed over a queue entry it could
    /// not play -- it would not open, or it broke partway -- and went on. The
    /// entry is marked like one found missing, left out of the laps that
    /// follow, and counted. What a play behind the window passed over does
    /// not come here: the queue it was about is gone, and the same entry in
    /// this one may well play.
    pub(crate) fn player_skipped(&mut self, index: usize, path: &Path, why: String) {
        // The player left that position out itself. A copy of the entry
        // elsewhere is marked with it and passed when reached, or left out
        // ahead as a track starts; looking for copies here walked the whole
        // queue for every event.
        let Some(entry) = self.queue.get(self.base + index).filter(|entry| Path::new(entry.as_str()) == path).cloned() else { return };
        let outage = self.unavailable.reports.take_outage(&entry);
        if !self.unavailable.marked.contains_key(&entry) {
            let launch = self.unavailable.launches;
            let why = match crate::source_opener::of_plugin(&entry).filter(|_| outage) {
                Some((plugin, _)) => Unavailable::Outage(plugin),
                None => Unavailable::Unreadable(why),
            };
            self.unavailable.marked.insert(entry, Mark { why, launch });
            self.unavailable.revision += 1;
        }
        self.say_skipped();
    }

    /// The play in front of the window failed; it was launched from `from`
    /// and `started` says whether a track of it had started. When nothing it
    /// reached could be played, the queue ends as one that ran out; otherwise
    /// playback stops and says why.
    pub(crate) fn player_failed(&mut self, message: String, from: usize, started: bool) {
        if self.skip_failure(from, started) {
            return;
        }
        self.now.playing = false;
        // A device that leaves now takes this play with it, paused.
        self.routing.play_failed();
        // A Next the player had not answered goes with the play: what goes
        // on, waits or stands there is the track it goes to.
        let asked = self.leave_for_next();
        if let Some(asked) = asked { self.stand_at(asked); }
        let from = asked.unwrap_or(from);
        // The output would not open and is gone, or a listing is asked to
        // tell: the play goes on on another (`outputs/device_lock.rs`).
        if !started && self.fall_back_from_failure(from) {
            return;
        }
        self.stop_after = None;
        self.sleep_until = None;
        self.now.error = message;
    }

    /// Grows when the marks change: the queue's rows are read again.
    pub(crate) fn unavailable_revision(&self) -> u64 {
        self.unavailable.revision
    }

    /// Dims the rows of the playing queue that this run found unavailable.
    pub(crate) fn dim_unavailable(&self, buffer: u64, rows: &mut [TrackRow]) {
        if buffer != self.listen.active || self.unavailable.marked.is_empty() {
            return;
        }
        for row in rows.iter_mut().filter(|row| self.unavailable.marked.contains_key(&row.path)) {
            row.available = false;
        }
    }

    /// One confirmation-time look, never a network request or a heartbeat poll.
    pub(crate) fn channel_target_available(&self,index:usize)->bool {
        let Some(path)=self.queue.get(index) else { return false };
        match look(path) {
            Look::Available=>true,
            Look::Unavailable(_)=>false,
            Look::Unknown=>chilpa_models::RemoteEntry::is_remote(path) || path.contains("://") || path.starts_with("cdda:"),
        }
    }

    /// Whether a position of the queue was found unavailable this run.
    pub(crate) fn marked_at(&self, index: usize) -> bool {
        self.queue.get(index).is_some_and(|path| self.unavailable.marked.contains_key(path))
    }

    /// Whether this run skipped anything, so its count is still said once
    /// the queue is over.
    pub(crate) fn skipped_any(&self) -> bool {
        !self.unavailable.marked.is_empty()
    }

    pub(crate) fn new_unavailable_run(&mut self) {
        if !self.unavailable.marked.is_empty() {
            self.unavailable.marked.clear();
            self.unavailable.revision += 1;
        }
    }

    /// Walks the queue as the player would, marking what cannot be played.
    fn walk_unavailable(&mut self, from: usize, include: bool) -> Walk {
        let order = self.full_queue_order();
        let (wrap, stop_after, launch) = (self.repeat == Repeat::All, self.stop_after, self.unavailable.launches);
        let (queue, removed, marked) = (&self.queue, &self.removed, &mut self.unavailable.marked);
        let mut changed = false;
        let walk = walk(&order, from, include, wrap, stop_after, |index| removed.get(index).copied().unwrap_or(false), |index| {
            let Some(path) = queue.get(index) else { return false };
            if marked.contains_key(path) {
                return true;
            }
            let Look::Unavailable(why) = look(path) else { return false };
            chilpa_core::trace_playback("facade", "unavailable_marked", format_args!("index={index} why={why:?}"));
            marked.insert(path.clone(), Mark { why, launch });
            changed = true;
            true
        });
        if changed {
            self.unavailable.revision += 1;
        }
        walk
    }

    /// Takes positions out of the player's walk; it passes them unopened.
    fn leave_out(&self, positions: &[usize]) {
        let Some(launch) = self.current_launch() else { return };
        for &index in positions.iter().filter(|&&index| index >= self.base) {
            launch.remove(index - self.base);
        }
    }

    /// The run's skips, said as one count, or as their source not responding
    /// when its outage explains them all. The same text set again is no
    /// change, so the window's toast updates in place instead of stacking.
    fn say_skipped(&mut self) {
        if let Some(plugin) = self.unavailable.outage() {
            self.now.error = crate::source_opener::outage_notice(&self.catalog, plugin);
            return;
        }
        let count = self.unavailable.marked.len();
        if count > 0 {
            self.now.error = chilpa_i18n::tf("Skipped {} unavailable track", "Skipped {} unavailable tracks", count as i64, &[&count.to_string()]);
        }
    }

    /// Whether the failure was the player running out of what it could play
    /// in this launch; if so, the queue ended as a finished one. The player
    /// passes over what will not open or breaks partway and says so as it
    /// goes, so it fails on a track only when nothing it reached played: once
    /// a track of the launch has started, or where something playable stands
    /// on its way, the failure is the output's and is not skipped.
    fn skip_failure(&mut self, from: usize, started: bool) -> bool {
        if started || self.casting.active() || self.queue.is_empty() {
            return false;
        }
        let walk = self.walk_unavailable(from, true);
        // Only an entry marked during this launch can be what the player
        // failed on: one marked before was handed to it as a removed row.
        let current = self.unavailable.launches;
        let fresh = walk.passed.iter().any(|&index| {
            self.queue.get(index).and_then(|path| self.unavailable.marked.get(path)).is_some_and(|mark| mark.launch == current)
        });
        if !fresh || (walk.target.is_some() && !walk.reached_mark) {
            return false;
        }
        let why: Vec<&str> = walk.passed.iter()
            .filter_map(|&index| self.queue.get(index).and_then(|path| self.unavailable.marked.get(path)))
            .map(|mark| mark.why.said()).collect();
        chilpa_core::trace_playback("facade", "unavailable_skipped", format_args!("passed={:?} why={why:?} mark={}", walk.passed, walk.reached_mark));
        self.say_skipped();
        // The player has returned and closed its output.
        self.now.playing = false;
        self.finish_unheard_queue();
        true
    }

    /// Nothing from `from` on can be played: whatever played stops, and the
    /// window shows the queue as one that ran out, with the count.
    pub(crate) fn end_unplayable(&mut self, from: usize) {
        // What played stops and leaves the window: what it says from here on
        // is about a queue that is over. The rows may already have been
        // swapped under it and the play told to stop for a launch that, as
        // it turns out, does not come.
        let timer = self.sleep_until.filter(|_| self.more_to_come());
        if self.player.is_some() {
            self.halt();
        }
        self.plays.retire(Fate::Stopped);
        self.set_stop_after(None);
        (self.sleep_until, self.rows.timer_left) = (timer, timer);
        let lyrics_revision = self.now.lyrics_revision + 1;
        self.now = NowPlaying { index: from, queue_len: self.queue.len(), lyrics_revision, ..NowPlaying::default() };
        self.rows.ran_out = true;
        self.say_skipped();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unavailable_in(gone: &'static [usize]) -> impl FnMut(usize) -> bool {
        move |index| gone.contains(&index)
    }

    #[test]
    fn a_file_that_is_not_there_is_missing_and_one_that_is_is_available() {
        let folder = tempfile::tempdir().unwrap();
        let here = folder.path().join("here.flac");
        std::fs::write(&here, b"x").unwrap();
        assert_eq!(look(&here.display().to_string()), Look::Available);
        let gone = folder.path().join("gone.flac").display().to_string();
        assert_eq!(look(&gone), Look::Unavailable(Unavailable::Missing));
        let under_a_file = here.join("inner.flac").display().to_string();
        assert_eq!(look(&under_a_file), Look::Unavailable(Unavailable::Missing));
        let image = format!("sacd:{}#2", folder.path().join("gone.iso").display());
        assert_eq!(look(&image), Look::Unavailable(Unavailable::Missing), "a disc image track is its image");
        assert_eq!(look(&folder.path().display().to_string()), Look::Unknown, "only a plain file is opened");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_may_not_be_read_is_unavailable() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let locked = folder.path().join("locked.flac");
        std::fs::write(&locked, b"x").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Whoever can read anything reads it anyway.
        if std::fs::File::open(&locked).is_err() {
            assert_eq!(look(&locked.display().to_string()), Look::Unavailable(Unavailable::NoAccess));
        }
    }

    #[test]
    fn what_needs_the_network_or_a_drive_is_not_judged() {
        let entry = chilpa_models::RemoteEntry::new(chilpa_models::SourceId::new("plugin", "app.example"), "gone").to_entry();
        assert_eq!(look(&entry), Look::Unknown);
        assert_eq!(look("https://radio.example/stream"), Look::Unknown);
        assert_eq!(look("cdda:/dev/sr0"), Look::Unknown);
        assert_eq!(look(""), Look::Unknown);
    }

    #[test]
    fn a_walk_follows_the_order_and_stops_at_the_first_playable() {
        let order = [3, 0, 4, 1, 2];
        let walk = walk(&order, 0, false, false, None, |_| false, unavailable_in(&[4, 1]));
        assert_eq!(walk, Walk { target: Some(2), passed: vec![4, 1], reached_mark: false });
    }

    #[test]
    fn an_inclusive_walk_judges_its_own_start() {
        let walk = walk(&[0, 1, 2], 0, true, false, None, |_| false, unavailable_in(&[0]));
        assert_eq!(walk.target, Some(1));
        assert_eq!(walk.passed, [0]);
    }

    #[test]
    fn removed_rows_are_passed_without_being_judged() {
        let walk = walk(&[0, 1, 2], 0, false, false, None, |index| index == 1, |index| {
            assert_ne!(index, 1, "a removed row is not looked at");
            false
        });
        assert_eq!(walk, Walk { target: Some(2), passed: Vec::new(), reached_mark: false });
    }

    #[test]
    fn the_end_of_the_queue_ends_the_walk_unless_it_wraps() {
        let unwrapped = walk(&[0, 1, 2], 1, false, false, None, |_| false, unavailable_in(&[2]));
        assert_eq!(unwrapped.target, None);
        let wrapped = walk(&[0, 1, 2], 1, false, true, None, |_| false, unavailable_in(&[2]));
        assert_eq!(wrapped.target, Some(0));
        let alone = walk(&[0, 1, 2], 1, false, true, None, |_| false, unavailable_in(&[0, 2]));
        assert_eq!(alone.target, Some(1), "with repeat-all the playing track comes round again");
    }

    #[test]
    fn a_walk_over_a_queue_where_nothing_plays_is_one_pass() {
        let mut looked = 0;
        let walk = walk(&[0, 1, 2, 3], 2, true, true, None, |_| false, |_| {
            looked += 1;
            true
        });
        assert_eq!(walk.target, None);
        assert_eq!(walk.passed, [2, 3, 0, 1]);
        assert_eq!(looked, 4, "each entry once");
    }

    #[test]
    fn the_stop_mark_on_an_unavailable_entry_ends_the_walk() {
        let walk = walk(&[0, 1, 2], 0, false, false, Some(1), |_| false, unavailable_in(&[1]));
        assert_eq!(walk, Walk { target: None, passed: vec![1], reached_mark: true });
    }

    #[test]
    fn an_entry_outside_the_order_is_tried_as_it_is() {
        let walk = walk(&[0, 1], 7, true, false, None, |_| false, |_| panic!("nothing to judge"));
        assert_eq!(walk.target, Some(7));
    }

    #[test]
    fn a_burst_of_failures_slows_the_next_opens_and_a_quiet_spell_resets_it() {
        assert_eq!(pause(0, None), Duration::ZERO);
        assert_eq!(pause(1, Some(Duration::ZERO)), Duration::ZERO, "one failure is no burst");
        assert_eq!(pause(2, Some(Duration::from_millis(50))), PACE);
        assert_eq!(pause(40, Some(BURST)), Duration::ZERO, "the burst is over");
        let reports = Reports::default();
        reports.failed(true);
        assert_eq!(reports.pause(), Duration::ZERO);
        reports.failed(true);
        assert_eq!(reports.pause(), PACE);
        let offline = Reports::default();
        for _ in 0..3 {
            offline.failed(false);
        }
        assert_eq!(offline.pause(), Duration::ZERO, "nothing went out, nothing to slow down");
    }

    #[test]
    fn an_outage_is_taken_once_and_only_the_latest_are_kept() {
        let reports = Reports::default();
        for n in 0..=OUTAGES {
            reports.outage(format!("entry:{n}"));
        }
        assert_eq!(reports.lock().outages.len(), OUTAGES);
        assert!(!reports.take_outage("entry:0"), "the oldest gave way");
        let last = format!("entry:{OUTAGES}");
        reports.outage(last.clone());
        assert!(reports.take_outage(&last));
        assert!(!reports.take_outage(&last), "told twice, it is still one");
    }

    #[test]
    fn an_outage_is_said_only_while_it_explains_every_mark() {
        let marked = |whys: &[Unavailable]| State {
            marked: whys.iter().enumerate().map(|(n, why)| (n.to_string(), Mark { why: why.clone(), launch: 1 })).collect(),
            ..State::default()
        };
        let outage = |plugin: &str| Unavailable::Outage(plugin.into());
        assert_eq!(marked(&[]).outage(), None);
        assert_eq!(marked(&[outage("a"), outage("a")]).outage(), Some("a"));
        assert_eq!(marked(&[outage("a"), outage("b")]).outage(), None, "two sources");
        assert_eq!(marked(&[outage("a"), Unavailable::Missing]).outage(), None, "a missing file is no outage");
    }

    #[test]
    fn a_burst_of_skips_costs_no_walk_of_the_queue() {
        let mut api = crate::Chilpa::new();
        let count = 10_000;
        api.queue = (0..count).map(|n| format!("/nowhere/{n:05}.flac")).collect();
        let started = Instant::now();
        for index in 0..count {
            let path = PathBuf::from(&api.queue[index]);
            api.player_skipped(index, &path, "refused".into());
        }
        let took = started.elapsed();
        assert_eq!(api.unavailable.marked.len(), count, "each one is marked");
        // Walking the whole queue for each one took tens of seconds here.
        assert!(took < Duration::from_secs(2), "{count} skips took {took:?}");
    }
}
