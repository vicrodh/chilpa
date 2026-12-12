//! One service's thread: its account, and the listens waiting to go out.
//!
//! A listen that cannot go out now -- no network, the server down, its rate
//! limit -- is kept on disk and sent later, several to a request, oldest
//! first, waiting longer after each failure. What is playing now is never
//! kept: by the time it could be sent it is not playing any more. Only the
//! last of it is remembered, for an account that starts sending while that
//! track can still be playing.
//!
//! A listen heard while an account is being allowed on its site waits for
//! the answer: it goes out once the account is allowed, and is dropped if it
//! is not. With no account, or one turned off, a listen is dropped.
//!
//! What it sends, keeps and drops is said on stderr, by service and count:
//! never a track's name or anything of the account.
//!
//! The credential is sealed with the same key the plugins' credentials use.
//! The QBZ this comes from kept it in the clear in a database.

use super::{Failure, Kind, Listen, ScrobbleStatus};
use chilpa_secrets::SecretBox;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The most listens kept waiting. Past it the oldest go: a year offline at
/// forty listens a day still fits.
const KEPT: usize = 20_000;
/// The longest wait between two tries.
const MOST_WAIT: Duration = Duration::from_secs(30 * 60);
/// How often the thread wakes up on its own to send what is waiting.
const TICK: Duration = Duration::from_secs(5 * 60);
/// How long an account being connected is waited for, once its page opened.
const CONNECTING: Duration = Duration::from_secs(5 * 60);
/// The most listens held while an account is being allowed: five minutes of
/// the shortest tracks that count is twenty.
const HELD: usize = 32;

/// What one service does, apart from waiting and keeping.
#[derive(Clone, Copy)]
pub(crate) struct Service {
    /// For the person to read.
    pub label: &'static str,
    /// Listens in one request.
    pub batch: usize,
    /// For a service whose account is allowed on its own site: asks for a
    /// request token and the page where it is allowed, with whatever the
    /// person typed to reach it -- a server's address -- or nothing.
    pub begin: Option<fn(&str) -> Result<(String, String), Failure>>,
    /// Turns what is being connected with -- a pasted token, an allowed
    /// request token -- into the account's user and what is kept to send.
    pub check: fn(&str) -> Result<(String, String), Failure>,
    pub submit: fn(&str, Kind, &[Listen]) -> Result<(), Failure>,
}

pub(crate) enum Order {
    Playing(Listen),
    Listened(Listen),
    /// Connect with what was typed: a pasted token for a service that
    /// takes one, and for a service allowed on its own site, where to reach
    /// it, if anything.
    Connect(String),
    Disconnect,
    Enable(bool),
}

/// Starts a service's thread. `dir` holds what waits and the state;
/// `secrets` is where the key that seals the credential lives.
pub(crate) fn start(service: Service, dir: PathBuf, secrets: PathBuf) -> (Sender<Order>, Arc<Mutex<ScrobbleStatus>>) {
    let (orders, inbox) = mpsc::channel();
    let status = Arc::new(Mutex::new(ScrobbleStatus::default()));
    let shared = Arc::clone(&status);
    let _ = std::thread::Builder::new()
        .name("chilpa-scrobble".into())
        .spawn(move || Worker::open(service, dir, &secrets, shared).run(inbox));
    (orders, status)
}

/// What survives a restart, besides the credential.
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    enabled: bool,
    user: String,
}

/// An account being connected on the service's own site.
struct Connecting {
    token: String,
    until: Instant,
    /// What was heard meanwhile: it goes out with the account, and is
    /// dropped with the connection if the account is not allowed.
    held: Vec<Listen>,
}

pub(super) struct Worker {
    service: Service,
    dir: PathBuf,
    secrets: Option<SecretBox>,
    credential: Option<String>,
    saved: Saved,
    pending: Vec<Listen>,
    connecting: Option<Connecting>,
    /// The last track told to be playing, and when it was told, whether it
    /// could be sent or not.
    playing: Option<(Listen, Instant)>,
    /// When sending may be tried again, after a failure.
    retry_at: Option<Instant>,
    wait: Duration,
    status: Arc<Mutex<ScrobbleStatus>>,
}

impl Worker {
    fn open(service: Service, dir: PathBuf, secrets_dir: &Path, status: Arc<Mutex<ScrobbleStatus>>) -> Self {
        let secrets = SecretBox::open("chilpa", secrets_dir).map_err(|e| eprintln!("chilpa-scrobble: no box: step={} ({e})", e.kind())).ok();
        let credential = std::fs::read(dir.join("credential.sealed"))
            .ok()
            .and_then(|sealed| {
                let secrets = secrets.as_ref()?;
                let opened = secrets.open_sealed(&sealed);
                opened.map_err(|e| eprintln!("chilpa-scrobble: {} sign-in not opened: step={} backend={:?}", service.label, e.kind(), secrets.backend())).ok()
            })
            .and_then(|plain| String::from_utf8(plain).ok());
        let saved = read_json(&dir.join("state.json")).unwrap_or_default();
        let pending = read_json(&dir.join("pending.json")).unwrap_or_default();
        let worker = Self {
            service,
            dir,
            secrets,
            credential,
            saved,
            pending,
            connecting: None,
            playing: None,
            retry_at: None,
            wait: Duration::from_secs(60),
            status,
        };
        worker.publish(String::new());
        worker
    }

    fn run(mut self, inbox: Receiver<Order>) {
        // Whatever an earlier run left waiting goes first.
        self.flush();
        loop {
            // While an account is being allowed, it is asked about often.
            let tick = if self.connecting.is_some() { Duration::from_secs(3) } else { TICK };
            match inbox.recv_timeout(tick) {
                Ok(order) => self.handle(order),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            self.poll_connecting();
            self.flush();
        }
    }

    fn sending(&self) -> Option<String> {
        self.credential.clone().filter(|_| self.saved.enabled)
    }

    pub(super) fn handle(&mut self, order: Order) {
        match order {
            Order::Playing(listen) => {
                if let Some(credential) = self.sending() {
                    // Best effort: a failure here is not worth keeping.
                    let _ = (self.service.submit)(&credential, Kind::PlayingNow, std::slice::from_ref(&listen));
                }
                self.playing = Some((listen, Instant::now()));
            }
            Order::Listened(listen) => {
                if self.sending().is_none() {
                    let label = self.service.label;
                    match &mut self.connecting {
                        Some(connecting) => {
                            connecting.held.push(listen);
                            if connecting.held.len() > HELD {
                                connecting.held.remove(0);
                            }
                            eprintln!("scrobble.held service={label:?} listens={} why=connecting", connecting.held.len());
                        }
                        None => {
                            let why = if self.credential.is_some() { "disabled" } else { "no_account" };
                            eprintln!("scrobble.dropped service={label:?} listens=1 why={why}");
                        }
                    }
                    return;
                }
                self.pending.push(listen);
                if self.pending.len() > KEPT {
                    let extra = self.pending.len() - KEPT;
                    self.pending.drain(..extra);
                }
                self.save_pending();
                self.publish(String::new());
            }
            Order::Connect(typed) => match self.service.begin {
                Some(begin) => match begin(&typed) {
                    Ok((token, link)) => {
                        // Asked again while waiting: what was held still waits.
                        let held = self.connecting.take().map(|c| c.held).unwrap_or_default();
                        self.connecting = Some(Connecting { token, until: Instant::now() + CONNECTING, held });
                        if let Ok(mut s) = self.status.lock() {
                            s.link = link;
                        }
                    }
                    Err(Failure::Refused(why)) => self.checked(why),
                    Err(_) => self.checked(chilpa_i18n::t_args("{} could not be reached; try again", &[self.service.label])),
                },
                None if typed.is_empty() => self.checked(String::new()),
                None => self.check(&typed),
            },
            Order::Disconnect => {
                self.credential = None;
                self.drop_held("disconnected");
                let _ = std::fs::remove_file(self.dir.join("credential.sealed"));
                self.saved.user.clear();
                self.save_state();
                self.checked(String::new());
            }
            Order::Enable(on) => {
                let was_sending = self.sending().is_some();
                self.saved.enabled = on;
                self.save_state();
                self.publish(String::new());
                if !was_sending {
                    self.playing_again();
                }
            }
        }
    }

    /// An account started sending: the track last told to be playing goes
    /// out as what plays now, if it can still be playing -- told less than
    /// its length ago. One of a length nobody knows is not sent.
    fn playing_again(&self) {
        let (Some(credential), Some((listen, told))) = (self.sending(), &self.playing) else { return };
        if told.elapsed() >= Duration::from_millis(listen.duration_ms) {
            return;
        }
        let sent = (self.service.submit)(&credential, Kind::PlayingNow, std::slice::from_ref(listen));
        eprintln!("scrobble.playing_now service={:?} again=true sent={}", self.service.label, sent.is_ok());
    }

    /// The connection being waited for is over without an account: what
    /// was held for it is dropped.
    fn drop_held(&mut self, why: &str) {
        let held = self.connecting.take().map(|c| c.held.len()).unwrap_or(0);
        if held > 0 {
            eprintln!("scrobble.dropped service={:?} listens={held} why={why}", self.service.label);
        }
    }

    /// Asks whether the account being connected was allowed yet.
    fn poll_connecting(&mut self) {
        let Some(c) = &self.connecting else { return };
        if Instant::now() > c.until {
            self.drop_held("not_allowed_in_time");
            self.checked(chilpa_i18n::t_args("{} was not allowed in time; connect again", &[self.service.label]));
            return;
        }
        let token = c.token.clone();
        match (self.service.check)(&token) {
            // Not allowed yet, or the network: ask again on the next tick.
            Err(Failure::Later(_)) => {}
            // A request token answers once: what came back is the answer,
            // and asking again with it would fail.
            answer => self.accept(answer),
        }
    }

    fn check(&mut self, token: &str) {
        let answer = (self.service.check)(token);
        self.accept(answer);
    }

    fn accept(&mut self, answer: Result<(String, String), Failure>) {
        let held = self.connecting.take().map(|c| c.held).unwrap_or_default();
        if answer.is_err() && !held.is_empty() {
            eprintln!("scrobble.dropped service={:?} listens={} why=not_allowed", self.service.label, held.len());
        }
        match answer {
            Ok((user, credential)) => {
                let sealed = self.secrets.as_ref().and_then(|s| s.seal(credential.as_bytes()).ok());
                let kept = sealed.is_some_and(|bytes| {
                    std::fs::create_dir_all(&self.dir).is_ok()
                        && std::fs::write(self.dir.join("credential.sealed"), bytes).is_ok()
                });
                self.credential = Some(credential);
                self.saved = Saved { enabled: true, user };
                self.save_state();
                self.retry_at = None;
                // What was heard while it was being allowed goes out with
                // what waits, oldest first.
                if !held.is_empty() {
                    self.pending.extend(held);
                    if self.pending.len() > KEPT {
                        let extra = self.pending.len() - KEPT;
                        self.pending.drain(..extra);
                    }
                    self.save_pending();
                }
                let note = if kept { String::new() } else { chilpa_i18n::t("the account could not be kept for next time") };
                self.checked(note);
                self.playing_again();
            }
            Err(Failure::Token) => {
                self.checked(chilpa_i18n::t_args("{} did not accept the account", &[self.service.label]))
            }
            // What was typed cannot be an account: the reason is the answer.
            Err(Failure::Refused(why)) if !why.is_empty() => self.checked(why),
            Err(_) => self.checked(chilpa_i18n::t_args("{} could not be reached; try again", &[self.service.label])),
        }
    }

    /// Sends what is waiting, oldest first, until it is all gone or the
    /// other side says to stop.
    pub(super) fn flush(&mut self) {
        while !self.pending.is_empty() {
            let Some(credential) = self.sending() else { return };
            if self.retry_at.is_some_and(|at| Instant::now() < at) {
                return;
            }
            let n = self.pending.len().min(self.service.batch);
            let kind = if n == 1 { Kind::Single } else { Kind::Import };
            let label = self.service.label;
            match (self.service.submit)(&credential, kind, &self.pending[..n]) {
                Ok(()) => {
                    self.pending.drain(..n);
                    self.wait = Duration::from_secs(60);
                    self.retry_at = None;
                    self.save_pending();
                    self.publish(String::new());
                    eprintln!("scrobble.sent service={label:?} listens={n}");
                }
                Err(Failure::Later(seconds)) => {
                    let wait = self.wait.max(Duration::from_secs(seconds));
                    self.retry_at = Some(Instant::now() + wait);
                    self.wait = (wait * 2).min(MOST_WAIT);
                    eprintln!("scrobble.kept service={label:?} listens={} why=later retry_s={}", self.pending.len(), wait.as_secs());
                    return;
                }
                Err(Failure::Token) => {
                    // Kept, not sent: a new account sends them.
                    self.credential = None;
                    let why = chilpa_i18n::t_args("{} no longer accepts the account; connect again", &[self.service.label]);
                    self.publish(why);
                    eprintln!("scrobble.kept service={label:?} listens={} why=token", self.pending.len());
                    return;
                }
                Err(Failure::Refused(why)) if n > 1 => {
                    // One bad listen refuses the whole batch: send them one
                    // at a time, so only that one is lost.
                    let batch: Vec<Listen> = self.pending.drain(..n).collect();
                    let (mut sent, mut refused, mut kept) = (0, 0, Vec::new());
                    for listen in batch {
                        match (self.service.submit)(&credential, Kind::Single, std::slice::from_ref(&listen)) {
                            Ok(()) => sent += 1,
                            Err(Failure::Refused(_)) => refused += 1,
                            Err(_) => kept.push(listen),
                        }
                    }
                    eprintln!("scrobble.sent service={label:?} listens={sent} refused={refused} kept={}", kept.len());
                    kept.append(&mut self.pending);
                    self.pending = kept;
                    self.save_pending();
                    self.publish(why);
                }
                Err(Failure::Refused(why)) => {
                    self.pending.remove(0);
                    self.save_pending();
                    self.publish(why);
                    eprintln!("scrobble.refused service={label:?} listens=1");
                }
            }
        }
    }

    /// Updates the status. Whether an account is being connected is left as
    /// it is: the facade raises it when it asks, and only the answer lowers
    /// it.
    fn publish(&self, error: String) {
        if let Ok(mut s) = self.status.lock() {
            *s = ScrobbleStatus {
                enabled: self.saved.enabled,
                user: if self.credential.is_some() { self.saved.user.clone() } else { String::new() },
                checking: s.checking,
                link: std::mem::take(&mut s.link),
                pending: self.pending.len(),
                error,
            };
        }
    }

    /// The answer to connecting an account.
    fn checked(&self, error: String) {
        if let Ok(mut s) = self.status.lock() {
            s.checking = false;
            s.link.clear();
        }
        self.publish(error);
    }

    fn save_pending(&self) {
        write_json(&self.dir.join("pending.json"), &self.pending);
    }

    fn save_state(&self) {
        write_json(&self.dir.join("state.json"), &self.saved);
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Written beside and moved over, so a crash mid write leaves the old file
/// and not half of the new one.
fn write_json<T: Serialize>(path: &Path, value: &T) {
    let Ok(bytes) = serde_json::to_vec(value) else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let next = path.with_extension("json.new");
    if std::fs::write(&next, bytes).is_ok() {
        let _ = std::fs::rename(&next, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn service(submit: fn(&str, Kind, &[Listen]) -> Result<(), Failure>) -> Service {
        Service { label: "Test", batch: 100, begin: None, check: |t| Ok(("someone".into(), t.to_string())), submit }
    }

    fn worker(dir: &str, submit: fn(&str, Kind, &[Listen]) -> Result<(), Failure>, waiting: usize) -> Worker {
        let dir = std::env::temp_dir().join(dir);
        let _ = std::fs::remove_dir_all(&dir);
        Worker {
            service: service(submit),
            dir,
            secrets: None,
            credential: Some("token".into()),
            saved: Saved { enabled: true, user: "someone".into() },
            pending: (0..waiting)
                .map(|i| Listen { artist: "A".into(), track: format!("T{i}"), listened_at: i as i64, ..Listen::default() })
                .collect(),
            connecting: None,
            playing: None,
            retry_at: None,
            wait: Duration::from_secs(60),
            status: Arc::new(Mutex::new(ScrobbleStatus::default())),
        }
    }

    /// A three-minute track called `track`.
    fn listen(track: &str) -> Listen {
        Listen { artist: "A".into(), track: track.into(), duration_ms: 180_000, ..Listen::default() }
    }

    #[test]
    fn what_is_heard_while_an_account_is_being_allowed_goes_out_once_it_is_and_never_if_it_is_not() {
        static SENT: Mutex<Vec<(Kind, String)>> = Mutex::new(Vec::new());
        static ALLOWED: AtomicBool = AtomicBool::new(false);
        let mut w = worker("chilpa-scrobble-held", |_, kind, l| {
            SENT.lock().unwrap().extend(l.iter().map(|l| (kind, l.track.clone())));
            Ok(())
        }, 0);
        w.credential = None;
        w.saved = Saved::default();
        w.service.begin = Some(|_| Ok(("request".into(), "https://example.org/allow".into())));
        w.service.check = |token| match ALLOWED.load(Ordering::SeqCst) {
            true => Ok(("someone".into(), format!("session-for-{token}"))),
            false => Err(Failure::Later(3)),
        };
        // A first try that is not allowed in time drops what it held.
        w.handle(Order::Connect(String::new()));
        w.handle(Order::Listened(listen("Lost")));
        w.connecting.as_mut().expect("being allowed").until = Instant::now() - Duration::from_secs(1);
        w.poll_connecting();
        assert!(w.connecting.is_none(), "the first try is over");
        // The second: a track plays, and counts, while the person allows
        // Chilpa on the site.
        w.handle(Order::Connect(String::new()));
        w.handle(Order::Playing(listen("Now")));
        w.handle(Order::Listened(listen("Now")));
        w.poll_connecting();
        w.flush();
        assert!(SENT.lock().unwrap().is_empty(), "nothing goes before the account is allowed");
        ALLOWED.store(true, Ordering::SeqCst);
        w.poll_connecting();
        w.flush();
        let sent = SENT.lock().unwrap().clone();
        assert_eq!(sent, [(Kind::PlayingNow, "Now".to_string()), (Kind::Single, "Now".to_string())], "what plays, then the listen held for it, and nothing of the first try");
        assert!(w.pending.is_empty());
    }

    #[test]
    fn what_plays_goes_out_when_sending_is_turned_on_while_it_can_still_be_playing() {
        static SENT: Mutex<Vec<(Kind, String)>> = Mutex::new(Vec::new());
        let mut w = worker("chilpa-scrobble-turned-on", |_, kind, l| {
            SENT.lock().unwrap().extend(l.iter().map(|l| (kind, l.track.clone())));
            Ok(())
        }, 0);
        w.handle(Order::Enable(false));
        w.handle(Order::Playing(listen("Now")));
        w.handle(Order::Listened(listen("Off")));
        w.handle(Order::Enable(true));
        w.handle(Order::Enable(true));
        w.flush();
        let sent = SENT.lock().unwrap().clone();
        assert_eq!(sent, [(Kind::PlayingNow, "Now".to_string())], "told while off, sent once on, once; a listen heard while off is dropped");
        // Told longer ago than it lasts, it is over.
        w.handle(Order::Enable(false));
        w.handle(Order::Playing(Listen { duration_ms: 1, ..listen("Short") }));
        std::thread::sleep(Duration::from_millis(5));
        w.handle(Order::Enable(true));
        assert_eq!(SENT.lock().unwrap().len(), 1, "a track that cannot still be playing is not sent");
    }

    #[test]
    fn what_waits_goes_out_a_batch_at_a_time_oldest_first() {
        static SIZES: Mutex<Vec<(usize, i64)>> = Mutex::new(Vec::new());
        let mut w = worker("chilpa-scrobble-batches", |_, _, l| {
            SIZES.lock().unwrap().push((l.len(), l[0].listened_at));
            Ok(())
        }, 150);
        w.flush();
        assert!(w.pending.is_empty());
        assert_eq!(*SIZES.lock().unwrap(), [(100, 0), (50, 100)]);
        assert_eq!(w.status.lock().unwrap().pending, 0);
    }

    #[test]
    fn a_server_that_says_later_is_left_alone_until_then() {
        let mut w = worker("chilpa-scrobble-later", |_, _, _| Err(Failure::Later(120)), 3);
        w.flush();
        assert_eq!(w.pending.len(), 3, "kept");
        let wait = w.retry_at.unwrap() - Instant::now();
        assert!(wait > Duration::from_secs(110), "it asked for two minutes");
        // Before then, nothing is tried.
        w.service.submit = |_, _, _| panic!("tried before it was time");
        w.flush();
    }

    #[test]
    fn one_refused_listen_does_not_take_the_rest_with_it() {
        // A batch with T1 in it is refused; T1 alone is refused; the rest go.
        let mut w = worker("chilpa-scrobble-refused", |_, _, l| {
            if l.iter().any(|x| x.track == "T1") { Err(Failure::Refused("bad".into())) } else { Ok(()) }
        }, 3);
        w.flush();
        assert!(w.pending.is_empty(), "T0 and T2 went; T1 was dropped");
        assert_eq!(w.status.lock().unwrap().error, "bad");
    }

    #[test]
    fn an_account_that_stopped_working_keeps_the_listens_for_the_next() {
        let mut w = worker("chilpa-scrobble-token", |_, _, _| Err(Failure::Token), 2);
        w.flush();
        assert_eq!(w.pending.len(), 2);
        assert!(w.credential.is_none());
        assert!(w.status.lock().unwrap().user.is_empty(), "shown as not connected");
    }

    #[test]
    fn an_account_allowed_on_its_site_is_kept_once_allowed() {
        static ASKED: Mutex<u32> = Mutex::new(0);
        let mut w = worker("chilpa-scrobble-allow", |_, _, _| Ok(()), 0);
        w.credential = None;
        w.service.begin = Some(|_| Ok(("request".into(), "https://example.org/allow".into())));
        // Not allowed the first time it is asked, allowed the second, and
        // the token does not answer a third: it is used up.
        w.service.check = |token| {
            let mut n = ASKED.lock().unwrap();
            *n += 1;
            match *n {
                1 => Err(Failure::Later(3)),
                2 => Ok(("someone".into(), format!("session-for-{token}"))),
                _ => Err(Failure::Token),
            }
        };
        w.handle(Order::Connect(String::new()));
        assert_eq!(w.status.lock().unwrap().link, "https://example.org/allow", "the page to allow it on");
        w.poll_connecting();
        assert!(w.credential.is_none(), "not allowed yet");
        w.poll_connecting();
        assert_eq!(w.credential.as_deref(), Some("session-for-request"));
        let s = w.status.lock().unwrap().clone();
        assert_eq!((s.user.as_str(), s.checking, s.link.as_str()), ("someone", false, ""));
    }

    #[test]
    fn what_waits_survives_a_restart_and_a_crash_mid_write() {
        let dir = std::env::temp_dir().join("chilpa-scrobble-pending");
        let _ = std::fs::remove_dir_all(&dir);
        let listens = vec![Listen { artist: "A".into(), track: "T".into(), listened_at: 1, ..Listen::default() }];
        write_json(&dir.join("pending.json"), &listens);
        // A write that died before the move leaves the last good file.
        std::fs::write(dir.join("pending.json.new"), b"{half").unwrap();
        let back: Vec<Listen> = read_json(&dir.join("pending.json")).unwrap();
        assert_eq!(back, listens);
        let _ = std::fs::remove_dir_all(dir);
    }
}
