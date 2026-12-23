//! One player in use. A thread waits on the player's status the way the
//! document asks for (a long request that ends when something changes); the
//! session answers from the last one and carries the position forward.
use crate::{track::{Track, Verdict}, wire::Level, Error, Player, Result, Status, Sync, Word};
use std::{net::SocketAddr, sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex, MutexGuard}, time::{Duration, Instant}};

/// The first firmware whose `/Play` is known to take a title and a cover. On
/// 4.12 a title left the track impossible to seek.
const NAMES: (u32, u32) = (4, 16);
/// How long a seek waits for the player to be able to.
const SEEKABLE: Duration = Duration::from_secs(8);
/// How long the player has to be where it was sent.
const ARRIVE: Duration = Duration::from_secs(10);
/// How long a command stands for the state it asked for.
const ECHO: Duration = Duration::from_secs(5);
/// How long the player may leave requests unanswered before it is said: it
/// drops connections while it seeks, and one lost answer is no lost player.
const UNANSWERED: Duration = Duration::from_secs(4);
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

struct Latest { status: Status, at: Instant, failing: Option<Instant>, length: f64, brisk: Option<Instant> }
impl Latest {
    fn clock(&self, now: Instant) -> f64 {
        self.status.seconds + if self.status.word == Word::Playing { now.saturating_duration_since(self.at).as_secs_f64() } else { 0.0 }
    }
    /// How long the next request may wait: briefly after a command and near
    /// the end of a track, where the position alone may tell the end and does
    /// not wake a waiting request. The document asks for ten seconds or more,
    /// which holds the rest of the time.
    fn wait(&self, now: Instant) -> u64 {
        if self.brisk.is_some_and(|until| now < until) { return 1; }
        if self.status.word != Word::Playing || self.length <= 0.0 { return WAIT as u64; }
        (self.length - self.clock(now) - 8.0).clamp(1.0, WAIT) as u64
    }
}
struct Shared { latest: Mutex<Latest>, alive: AtomicBool }
impl Shared {
    fn latest(&self) -> MutexGuard<'_, Latest> { self.latest.lock().unwrap_or_else(|e| e.into_inner()) }
}

struct Seek { to: f64, sent: Option<Instant>, until: Instant }

pub struct Session {
    player: Player, about: Sync, shared: Arc<Shared>,
    handed: Option<(Handed, Track, Instant)>,
    seek: Option<Seek>,
    /// Paused from here, and since when.
    held: Option<Instant>,
    /// A pause asked for before the track began: a player still opening the
    /// address has nothing to pause yet.
    pause_due: bool,
    echo: Option<(Word, Instant)>,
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
        let status = player.status()?;
        let level = player.level().unwrap_or(status.level);
        let now = Instant::now();
        let shared = Arc::new(Shared { latest: Mutex::new(Latest { status, at: now, failing: None, length: 0.0, brisk: None }), alive: AtomicBool::new(true) });
        let watched = shared.clone();
        std::thread::Builder::new().name("chilpa-bluos-status".into()).spawn(move || watch(player, &watched, pace)).map_err(|_| Error::Network)?;
        Ok(Self { player, about, shared, handed: None, seek: None, held: None, pause_due: false, echo: None, level, level_at: now, position: 0.0 })
    }
    pub fn about(&self) -> &Sync { &self.about }
    /// A track was handed over and neither ended nor was stopped.
    pub fn loaded(&self) -> bool { self.handed.is_some() }

    pub fn load(&mut self, track: Handed) -> Result<()> {
        self.seek = None; self.held = None; self.pause_due = false; self.position = 0.0;
        self.handed = None;
        let named = (self.about.version >= NAMES).then_some((track.title.as_str(), track.image.as_str()));
        let before = self.shared.latest().status.url.clone();
        self.player.stream(&track.url, named)?;
        let now = Instant::now();
        { let mut latest = self.shared.latest(); latest.length = track.duration; latest.brisk = Some(now + ARRIVE); }
        self.echo = None;
        self.handed = Some((track.clone(), Track::new(&track.url, track.duration, before, now), now));
        Ok(())
    }
    pub fn play(&mut self) -> Result<()> {
        if std::mem::take(&mut self.pause_due) { return Ok(()); }
        let stopped = self.shared.latest().status.word == Word::Stopped;
        if let (Some(_), true, Some((track, _, _))) = (self.held, stopped, &self.handed) {
            // The player let go of a track paused for long: it is handed
            // over again and taken to where it was.
            let (track, position) = (track.clone(), self.position);
            self.load(track)?;
            if position > 1.0 { self.aim(position); }
            return Ok(());
        }
        self.player.play()?;
        self.held = None;
        self.expect(Word::Playing);
        Ok(())
    }
    pub fn pause(&mut self) -> Result<()> {
        if self.handed.as_ref().is_some_and(|(_, track, _)| !track.begun()) { self.pause_due = true; return Ok(()); }
        self.player.pause()?;
        self.held = Some(Instant::now());
        if let Some((_, track, _)) = &mut self.handed { track.rest(); }
        self.expect(Word::Paused);
        Ok(())
    }
    /// Stops what was handed over. Anything else the player plays is not
    /// this session's to stop, so the player is asked first.
    pub fn stop(&mut self) -> Result<()> {
        self.seek = None; self.held = None; self.pause_due = false; self.echo = None;
        let Some((_, track, _)) = self.handed.take() else { return Ok(()) };
        let answers = { let mut latest = self.shared.latest(); latest.length = 0.0; latest.failing.is_none() };
        if answers && self.player.status_now().is_ok_and(|status| track.foreign(&status, Instant::now())) { return Ok(()); }
        self.player.stop()
    }
    /// Goes to `seconds` as soon as the player can. A player that says it
    /// cannot, some seconds into the track, never will.
    pub fn seek(&mut self, seconds: f64) -> Result<()> {
        let Some((_, track, since)) = &self.handed else { return Err(Error::Unsupported) };
        let now = Instant::now();
        let never = { let latest = self.shared.latest(); latest.status.word == Word::Playing && track.ours(&latest.status) && !latest.status.can_seek };
        if never && track.begun() && now.saturating_duration_since(*since) > SEEKABLE { return Err(Error::Unsupported); }
        self.aim(seconds.max(0.0));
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

    fn aim(&mut self, to: f64) { self.seek = Some(Seek { to, sent: None, until: Instant::now() + SEEKABLE }); }
    fn expect(&mut self, word: Word) {
        let now = Instant::now();
        self.echo = Some((word, now));
        self.shared.latest().brisk = Some(now + ARRIVE);
    }
    /// Takes a waiting seek one step further. The command goes out once: the
    /// player drops connections while it seeks, its own answer among them,
    /// so where it is afterwards is what says whether it arrived.
    fn follow(&mut self, now: Instant) -> Result<()> {
        let (Some(seek), Some((_, track, _))) = (&mut self.seek, &mut self.handed) else { return Ok(()) };
        let (word, able, at, clock) = {
            let latest = self.shared.latest();
            (latest.status.word, latest.status.can_seek && track.ours(&latest.status), latest.at, latest.clock(now))
        };
        match seek.sent {
            None if self.held.is_some() || self.pause_due => seek.until = now + SEEKABLE,
            None if word == Word::Playing && able => {
                match self.player.seek(seek.to as u64) {
                    Ok(()) | Err(Error::Network) => {}
                    Err(error) => { self.seek = None; return Err(error); }
                }
                let sent = Instant::now();
                seek.sent = Some(sent);
                track.moved(seek.to);
                self.shared.latest().brisk = Some(sent + ARRIVE);
            }
            None => if now >= seek.until { self.seek = None; },
            Some(sent) => {
                let since = now.saturating_duration_since(sent);
                if at > sent && (clock - seek.to - since.as_secs_f64()).abs() <= 4.0 { track.arrived(Some(clock)); self.seek = None; }
                else if since >= ARRIVE { track.arrived(None); self.seek = None; }
            }
        }
        Ok(())
    }

    /// Where things are now. Asked once a second; asks the player nothing.
    pub fn report(&mut self) -> Result<Report> {
        let now = Instant::now();
        let (status, at, clock, failing) = {
            let latest = self.shared.latest();
            if latest.failing.is_some_and(|since| now.saturating_duration_since(since) >= UNANSWERED) { return Err(Error::Network); }
            (latest.status.clone(), latest.at, latest.clock(now), latest.failing.is_some())
        };
        if at > self.level_at && !self.about.grouped {
            let kept = self.level.percent;
            self.level = status.level;
            if self.level.muted && self.level.percent.is_none() { self.level.percent = kept; }
        }
        let level = self.level;
        self.follow(now)?;
        let Some((handed, track, _)) = &mut self.handed else {
            return Ok(Report { word: Word::Stopped, ended: false, position: 0.0, duration: None, level });
        };
        if self.held.is_some_and(|since| at > since) && status.word == Word::Playing && track.ours(&status) { self.held = None; }
        let duration = Some(handed.duration).filter(|d| *d > 0.0).or(status.total.filter(|_| track.ours(&status)));
        let mut held = self.held.is_some() && matches!(status.word, Word::Stopped | Word::Paused);
        let moving = self.seek.as_ref().is_some_and(|seek| seek.sent.is_some_and(|sent| at <= sent));
        // An answer from before the pause still says it plays.
        let earlier = self.held.is_some_and(|since| at <= since);
        if held { track.rest(); }
        let verdict = if held || earlier || moving || failing { Verdict::Going } else { track.look(&status, at, clock, now) };
        let ended = match verdict {
            Verdict::Going => false,
            Verdict::Ended => true,
            Verdict::Cut | Verdict::Held if handed.wav && self.about.paired && !track.resting() && track.furthest() < 10.0 => { self.handed = None; return Err(Error::PairedWav); }
            Verdict::Cut => true,
            // As if paused from here: played again, it goes on from there.
            Verdict::Held => { self.held = Some(at); held = true; false }
            Verdict::Taken => { self.handed = None; return Err(Error::Taken); }
            // Said at every look, until the track begins after all or whoever
            // handed it over gives up.
            Verdict::Silent => return Err(Error::Silent),
        };
        let word = match self.echo {
            _ if self.pause_due => Word::Paused,
            Some((word, since)) if at <= since && now.saturating_duration_since(since) < ECHO => word,
            _ if held => Word::Paused,
            _ if !track.begun() => Word::Connecting,
            // Too soon to tell what this stop is.
            _ if status.word == Word::Stopped && !ended => Word::Connecting,
            _ => status.word,
        };
        self.position = match &self.seek {
            Some(seek) => seek.to + seek.sent.map_or(0.0, |sent| now.saturating_duration_since(sent).as_secs_f64()),
            None if held => self.position,
            None if track.begun() && track.ours(&status) && status.word != Word::Stopped => clock,
            None => self.position,
        };
        if let Some(duration) = duration { self.position = self.position.min(duration); }
        let position = self.position;
        let begun = track.begun();
        if self.pause_due && begun && !ended { self.pause_due = false; self.pause()?; }
        if ended { self.handed = None; self.seek = None; self.shared.latest().length = 0.0; }
        Ok(Report { word: if ended { Word::Stopped } else { word }, ended, position, duration, level })
    }
}
impl Drop for Session {
    /// The thread ends with the request it has in flight, seconds from now
    /// at most; nobody waits for it.
    fn drop(&mut self) { self.shared.alive.store(false, Ordering::Release); }
}

fn watch(player: Player, shared: &Shared, pace: Duration) {
    std::thread::sleep(pace);
    while shared.alive.load(Ordering::Acquire) {
        let asked = Instant::now();
        let (etag, wait) = { let latest = shared.latest(); (if latest.failing.is_some() { String::new() } else { latest.status.etag.clone() }, latest.wait(asked)) };
        let answer = if etag.is_empty() { player.status() } else { player.status_after(&etag, wait) };
        {
            let mut latest = shared.latest();
            match answer {
                Ok(status) => { latest.status = status; latest.at = Instant::now(); latest.failing = None; }
                Err(_) => { latest.failing.get_or_insert_with(Instant::now); }
            }
        }
        std::thread::sleep(pace.saturating_sub(asked.elapsed()));
    }
}
