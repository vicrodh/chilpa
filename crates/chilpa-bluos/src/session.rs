//! One player in use. A thread waits on the player's status the way the
//! document asks for (a long request that ends when something changes); the
//! session answers from the last one and carries the position forward.
use crate::{track::{Outcome, Phase, Track}, wire::Level, Error, Player, Result, Status, Sync, Word};
use std::{net::SocketAddr, sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex, MutexGuard}, time::{Duration, Instant}};

/// The first firmware whose `/Play` is known to take a title and a cover. On
/// 4.12 a title left the track impossible to seek.
const NAMES: (u32, u32) = (4, 16);
/// How long a seek waits for the player to be able to.
const SEEKABLE: Duration = Duration::from_secs(8);
/// How long after a command the player is asked briskly.
const BRISK: Duration = Duration::from_secs(10);
/// How long after a command an answer asked for before it may be from before
/// it. One that comes later was woken by what the command did.
const CROSSED: Duration = Duration::from_secs(1);
/// How long the player may leave requests unanswered before it is said: it
/// drops connections while it seeks, and one lost answer is no lost player.
const UNANSWERED: Duration = Duration::from_secs(4);
/// How long after its end what the player goes on with is still this
/// session's to stop.
const AFTERMATH: Duration = Duration::from_secs(10);
/// The longest one request waits for a change, in seconds.
const WAIT: f64 = 10.0;

/// A track to hand over.
#[derive(Clone, Debug, Default)]
pub struct Handed {
    pub url: String,
    /// One line: the player shows no more of what it is sent.
    pub title: String,
    pub image: String,
    pub duration: f64,
    pub wav: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report { pub word: Word, pub ended: bool, pub position: f64, pub duration: Option<f64>, pub level: Level }

/// The last answer: when it was asked for and when it came.
struct Latest { status: Status, asked: Instant, at: Instant, failing: Option<Instant>, lengths: [f64; 2], brisk: Option<Instant> }
impl Latest {
    /// How long the next request may wait: briefly after a command and near
    /// an end, where the position alone may tell it and does not wake a
    /// waiting request. The document asks for ten seconds or more, which
    /// holds the rest of the time.
    fn wait(&self, now: Instant) -> u64 {
        if self.brisk.is_some_and(|until| now < until) { return 1; }
        if self.status.word != Word::Playing { return WAIT as u64; }
        let clock = self.status.seconds + now.saturating_duration_since(self.at).as_secs_f64();
        let next = self.lengths.iter().copied().filter(|length| *length > 0.0 && clock < length + WAIT).fold(f64::INFINITY, f64::min);
        (next - clock - 8.0).clamp(1.0, WAIT) as u64
    }
}
struct Shared { latest: Mutex<Latest>, alive: AtomicBool }
impl Shared {
    fn latest(&self) -> MutexGuard<'_, Latest> { self.latest.lock().unwrap_or_else(|e| e.into_inner()) }
}

pub struct Session {
    player: Player, about: Sync, shared: Arc<Shared>,
    /// What was handed over and what became of it.
    front: Option<(Handed, Track)>,
    /// When the last command went through.
    fence: Instant,
    /// Until when a wished place waits for a player that cannot seek yet.
    patience: Instant,
    level: Level, level_at: Instant,
    position: f64,
}
impl Session {
    pub fn open(address: SocketAddr) -> Result<Self> { Self::open_at_pace(address, Duration::from_secs(1)) }
    /// `pace` is the least time between two status requests: a second, by
    /// the document; less only against a simulated player.
    pub fn open_at_pace(address: SocketAddr, pace: Duration) -> Result<Self> {
        let player = Player { address };
        let about = crate::describe(address, Duration::from_secs(4))?;
        let asked = Instant::now();
        let status = player.status()?;
        let level = player.level().unwrap_or(status.level);
        let now = Instant::now();
        let shared = Arc::new(Shared { latest: Mutex::new(Latest { status, asked, at: now, failing: None, lengths: [0.0; 2], brisk: None }), alive: AtomicBool::new(true) });
        let watched = shared.clone();
        std::thread::Builder::new().name("chilpa-bluos-status".into()).spawn(move || watch(player, &watched, pace)).map_err(|_| Error::Network)?;
        Ok(Self { player, about, shared, front: None, fence: now, patience: now, level, level_at: now, position: 0.0 })
    }
    pub fn about(&self) -> &Sync { &self.about }
    /// A track was handed over and neither ended nor was stopped.
    pub fn loaded(&self) -> bool { self.front.as_ref().is_some_and(|(_, track)| !matches!(track.phase, Phase::Over { .. })) }

    pub fn load(&mut self, handed: Handed) -> Result<()> {
        self.front = None; self.position = 0.0;
        let dropped = handed.wav && self.about.paired;
        let before = self.shared.latest().status.clone();
        self.hand_over(&handed)?;
        let track = Track::new(&handed.url, handed.duration, dropped, &before, self.fence);
        self.front = Some((handed, track));
        Ok(())
    }
    /// An answer that got lost is not a refusal: the track may be opening,
    /// and if it is not, its time runs out and says so.
    fn hand_over(&mut self, handed: &Handed) -> Result<()> {
        let named = (self.about.version >= NAMES).then_some((handed.title.as_str(), handed.image.as_str()));
        self.brisk();
        match self.player.stream(&handed.url, named) {
            Ok(()) | Err(Error::Network) => { self.commanded(); Ok(()) }
            Err(error) => Err(error),
        }
    }
    pub fn play(&mut self) -> Result<()> {
        self.absorb();
        let Some((handed, track)) = &mut self.front else { return Ok(()) };
        track.pause = false;
        // Somebody else may have the player: it waits until that is told.
        track.play = track.doubtful();
        if track.play { return Ok(()); }
        if let Phase::Paused { place } = track.phase {
            // The bare command resumes a pause. A player that let go of the
            // track would begin its own queue, so the last answer counts here
            // even if it crossed the pause.
            let latest = self.shared.latest();
            if latest.status.word == Word::Stopped { track.phase = Phase::Held { place, since: latest.at }; }
        }
        match track.phase {
            Phase::Paused { place } => {
                self.brisk();
                self.player.play()?;
                self.commanded();
                let now = self.fence;
                self.turn(Phase::Sounding { place, at: now, moved: now, connecting: false });
            }
            Phase::Held { .. } => {
                let handed = handed.clone();
                let before = self.shared.latest().status.clone();
                self.hand_over(&handed)?;
                if let Some((_, track)) = &mut self.front { *track = track.again(&before, self.fence); }
            }
            Phase::Opening { .. } | Phase::Sounding { .. } | Phase::Seeking { .. } | Phase::Over { .. } => {}
        }
        Ok(())
    }
    pub fn pause(&mut self) -> Result<()> {
        self.absorb();
        let Some((_, track)) = &mut self.front else { return Ok(()) };
        track.play = false;
        match track.phase {
            // There is nothing to pause yet.
            Phase::Opening { .. } => track.pause = true,
            // Somebody else may have the player: it waits until that is told.
            Phase::Sounding { .. } | Phase::Seeking { .. } if track.doubtful() => track.pause = true,
            Phase::Sounding { .. } | Phase::Seeking { .. } => return self.pause_now(),
            Phase::Paused { .. } | Phase::Held { .. } | Phase::Over { .. } => {}
        }
        Ok(())
    }
    fn pause_now(&mut self) -> Result<()> {
        let place = self.front.as_ref().map_or(0.0, |(_, track)| track.place(Instant::now()));
        self.brisk();
        self.player.pause()?;
        self.commanded();
        if let Some((_, track)) = &mut self.front { track.pause = false; track.phase = Phase::Paused { place }; }
        Ok(())
    }
    /// Stops what was handed over. Anything else the player plays is not
    /// this session's to stop, so the player is asked first.
    pub fn stop(&mut self) -> Result<()> {
        self.absorb();
        if let Some((_, track)) = &mut self.front { track.play = false; }
        let now = Instant::now();
        let answers = self.shared.latest().failing.is_none();
        let Some((_, track)) = &self.front else { return Ok(()) };
        let ask = || if answers { self.player.status_now().ok() } else { None };
        let send = match track.phase {
            Phase::Held { .. } | Phase::Over { outcome: Outcome::Taken, .. } => false,
            // Some players go on by themselves once the track is over.
            Phase::Over { outcome: Outcome::Ended, since } => now.saturating_duration_since(since) < AFTERMATH && ask().is_some_and(|status| track.goes_on(&status)),
            _ => !ask().is_some_and(|status| track.foreign(&status)),
        };
        if send { self.player.stop()?; self.commanded(); }
        self.front = None;
        self.shared.latest().lengths = [0.0; 2];
        Ok(())
    }
    /// Goes to `seconds` as soon as the player can. A player that says it
    /// cannot, some seconds into the track, never will.
    pub fn seek(&mut self, seconds: f64) -> Result<()> {
        self.absorb();
        let now = Instant::now();
        let Some((_, track)) = &mut self.front else { return Err(Error::Unsupported) };
        match track.phase {
            // It ended meanwhile: there is nowhere to go, and nothing wrong.
            Phase::Over { .. } => return Ok(()),
            Phase::Sounding { .. } | Phase::Seeking { .. } => {
                let never = { let latest = self.shared.latest(); latest.status.word == Word::Playing && track.ours(&latest.status) && !latest.status.can_seek };
                if never && track.since(now) > SEEKABLE { return Err(Error::Unsupported); }
            }
            _ => {}
        }
        track.wish = Some(seconds.max(0.0));
        self.patience = now + SEEKABLE;
        self.follow(now)
    }
    pub fn set_level(&mut self, percent: u8) -> Result<()> {
        if self.level.fixed { return Err(Error::Unsupported); }
        self.player.set_level(percent)?;
        self.level.percent = Some(percent.min(100)); self.level_at = Instant::now();
        Ok(())
    }
    pub fn mute(&mut self, muted: bool) -> Result<()> {
        self.player.mute(muted)?;
        self.level.muted = muted; self.level_at = Instant::now();
        Ok(())
    }

    fn turn(&mut self, phase: Phase) { if let Some((_, track)) = &mut self.front { track.phase = phase; } }
    fn brisk(&self) { self.shared.latest().brisk = Some(Instant::now() + BRISK); }
    /// A command went through: what the player said before it is no longer
    /// about now.
    fn commanded(&mut self) { self.fence = Instant::now(); self.brisk(); }
    /// Judges the track by the last answer, unless it is from before the
    /// last command or the player stopped answering.
    fn absorb(&mut self) {
        let Some((_, track)) = &mut self.front else { return };
        let (status, at) = {
            let latest = self.shared.latest();
            if latest.failing.is_some() || !counts(latest.asked, latest.at, self.fence) { return; }
            (latest.status.clone(), latest.at)
        };
        track.look(&status, at, Instant::now());
        self.shared.latest().lengths = track.lengths();
    }
    /// Sends the player where the listener wants it, once: it drops
    /// connections while it seeks, its own answer among them, so where it is
    /// afterwards is what says whether it arrived.
    fn follow(&mut self, now: Instant) -> Result<()> {
        let Some((_, track)) = &mut self.front else { return Ok(()) };
        let Some(to) = track.wish else { return Ok(()) };
        // A seek would set a paused player going.
        if track.pause || !matches!(track.phase, Phase::Sounding { .. } | Phase::Seeking { .. }) { self.patience = now + SEEKABLE; return Ok(()); }
        let able = { let latest = self.shared.latest(); latest.status.word == Word::Playing && latest.status.can_seek && track.ours(&latest.status) };
        if !able {
            if now >= self.patience { track.wish = None; }
            return Ok(());
        }
        if track.doubtful() { return Ok(()); }
        track.wish = None;
        self.brisk();
        match self.player.seek(to as u64) {
            Ok(()) | Err(Error::Network) => {}
            Err(error) => return Err(error),
        }
        self.commanded();
        if let Some((_, track)) = &mut self.front { track.sent(to, self.fence); }
        Ok(())
    }

    /// Where things are now. Asked once a second; asks the player nothing,
    /// but sends what was waiting for the track to begin.
    pub fn report(&mut self) -> Result<Report> {
        let now = Instant::now();
        {
            let latest = self.shared.latest();
            if latest.failing.is_some_and(|since| now.saturating_duration_since(since) >= UNANSWERED) { return Err(Error::Network); }
            if latest.at > self.level_at && !self.about.grouped {
                let kept = self.level.percent;
                self.level = latest.status.level;
                if self.level.muted && self.level.percent.is_none() { self.level.percent = kept; }
            }
        }
        let level = self.level;
        self.absorb();
        if self.front.as_ref().is_some_and(|(_, track)| track.pause && !track.doubtful() && matches!(track.phase, Phase::Sounding { .. })) {
            // Not sent, it is asked again at the next look.
            let _ = self.pause_now();
        }
        if self.front.as_ref().is_some_and(|(_, track)| track.play && !track.doubtful()) { let _ = self.play(); }
        // Nobody asked for this now: a seek refused leaves the track playing.
        let _ = self.follow(now);
        let Some((_, track)) = &self.front else {
            return Ok(Report { word: Word::Stopped, ended: false, position: 0.0, duration: None, level });
        };
        let word = match track.phase {
            Phase::Over { outcome: Outcome::Taken, .. } => return Err(Error::Taken),
            Phase::Over { outcome: Outcome::PairedWav, .. } => return Err(Error::PairedWav),
            Phase::Over { outcome: Outcome::Silent, .. } => return Err(Error::Silent),
            Phase::Over { outcome: Outcome::Stalled, .. } => return Err(Error::Network),
            Phase::Over { outcome: Outcome::Ended, .. } => Word::Stopped,
            Phase::Paused { .. } | Phase::Held { .. } => Word::Paused,
            _ if track.pause => Word::Paused,
            Phase::Opening { .. } | Phase::Sounding { connecting: true, .. } => Word::Connecting,
            Phase::Sounding { .. } | Phase::Seeking { .. } => Word::Playing,
        };
        let ended = word == Word::Stopped;
        if !ended { self.position = track.wish.unwrap_or_else(|| track.place(now)); }
        let duration = track.lengths().into_iter().find(|length| *length > 0.0);
        Ok(Report { word, ended, position: self.position, duration, level })
    }
}
impl Drop for Session {
    /// The thread ends with the request it has in flight, seconds from now
    /// at most; nobody waits for it.
    fn drop(&mut self) { self.shared.alive.store(false, Ordering::Release); }
}

/// Whether an answer is about what the player does after the last command.
fn counts(asked: Instant, at: Instant, fence: Instant) -> bool { asked >= fence || at >= fence + CROSSED }

fn watch(player: Player, shared: &Shared, pace: Duration) {
    std::thread::sleep(pace);
    while shared.alive.load(Ordering::Acquire) {
        let asked = Instant::now();
        let (etag, wait) = { let latest = shared.latest(); (if latest.failing.is_some() { String::new() } else { latest.status.etag.clone() }, latest.wait(asked)) };
        let answer = if etag.is_empty() { player.status() } else { player.status_after(&etag, wait) };
        {
            let mut latest = shared.latest();
            match answer {
                Ok(status) => { latest.status = status; latest.asked = asked; latest.at = Instant::now(); latest.failing = None; }
                Err(_) => { latest.failing.get_or_insert_with(Instant::now); }
            }
        }
        std::thread::sleep(pace.saturating_sub(asked.elapsed()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_answer_asked_before_a_command_judges_nothing_unless_it_comes_well_after() {
        let fence = Instant::now() + Duration::from_secs(60);
        let (before, short, long) = (fence - Duration::from_secs(3), fence + Duration::from_millis(900), fence + CROSSED);
        for (asked, at, counted) in [(before, before, false), (before, short, false), (before, long, true), (fence, fence, true), (fence, short, true)] {
            assert_eq!(counts(asked, at, fence), counted);
        }
    }
}
