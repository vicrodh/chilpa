//! Reads a plugin's package from wherever a catalog says it is.
//!
//! This crate has no HTTP client: whoever has one asks for what it is told to,
//! within a time and a size. A package comes in parts, each one a request that
//! ends by itself, so one of any size arrives over any connection worth
//! waiting for, and between two parts the listener can leave.
//!
//! A server that cannot send a part sends everything, which is asked for once
//! and whole. Nothing is known of that one until it ends, and nothing ends it
//! before its time: it runs on a thread, so that whoever leaves need not wait.

use crate::package::MAX_PACKAGE_BYTES;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, RecvTimeoutError};
use std::time::{Duration, Instant};

/// The first part. The next ones grow while they come quickly.
const FIRST: u64 = 256 * 1024;
const MOST: u64 = 4 * 1024 * 1024;
/// The smallest part. With `PART` to come in, it is the slowest a download may
/// go: 240 KiB a minute.
const LEAST: u64 = 120 * 1024;
/// How long a reply, and then its body, may take. A silence ends there too.
const PART: Duration = Duration::from_secs(30);
/// A part is to take about this long.
const QUICK: Duration = Duration::from_secs(1);
const LONG: Duration = Duration::from_secs(2);
/// The same for a package that comes whole.
const WHOLE: Duration = Duration::from_secs(10 * 60);
/// Requests to get to where the package is.
const HOPS: usize = 6;
/// The longest a cancel waits while a package comes whole.
const LOOK: Duration = Duration::from_millis(100);

/// One `GET`.
pub struct Ask<'a> {
    pub url: &'a str,
    /// The first byte and how many, for `Range`. `None` asks for everything.
    pub part: Option<(u64, u64)>,
    /// For the reply to begin, and again for its body.
    pub time: Duration,
    pub most: usize,
}

/// What came back, with its body whole.
#[derive(Debug, Default)]
pub struct Reply {
    pub status: u16,
    /// Its `Location`.
    pub location: Option<String>,
    /// Its `Content-Range`.
    pub range: Option<String>,
    pub body: Vec<u8>,
}

#[derive(Debug)]
pub enum Refused {
    /// The body is larger than `most`.
    TooLarge,
    Failed(String),
}

/// Why nothing was downloaded.
#[derive(Debug, PartialEq)]
pub enum Halt {
    /// It was told to stop.
    Left,
    Failed(String),
}

pub struct Limits {
    /// For each part.
    pub part: Duration,
    /// In all, for whoever has no way to leave.
    pub total: Option<Duration>,
    pub bytes: usize,
}

impl Limits {
    /// Those of a plugin's package.
    pub fn package() -> Self {
        Self { part: PART, total: None, bytes: MAX_PACKAGE_BYTES }
    }
}

fn failed(reason: String) -> Halt {
    Halt::Failed(reason)
}

fn too_large() -> Halt {
    failed(chilpa_i18n::t("The plugin package is too large."))
}

fn too_slow() -> Halt {
    failed(chilpa_i18n::t("The plugin download is too slow to go on."))
}

fn too_long() -> Halt {
    failed(chilpa_i18n::t("The plugin download took too long."))
}

fn not_it() -> Halt {
    failed("The plugin repository did not return the package.".into())
}

/// The first and last byte and the size of the whole, of a `Content-Range`.
fn range_of(text: &str) -> Option<(u64, u64, u64)> {
    let (span, total) = text.trim().strip_prefix("bytes ")?.split_once('/')?;
    let (first, last) = span.split_once('-')?;
    Some((first.trim().parse().ok()?, last.trim().parse().ok()?, total.trim().parse().ok()?))
}

/// Reads what is at `address`, whole or not at all. `told` is given the bytes
/// that have come, or `None` while that is not known, and answers whether to go
/// on. It is asked between two parts.
pub fn download(
    address: &str,
    ask: impl Fn(&Ask) -> Result<Reply, Refused> + Send + 'static,
    limits: Limits,
    told: &mut dyn FnMut(Option<u64>) -> bool,
) -> Result<Vec<u8>, Halt> {
    let began = Instant::now();
    let left = || limits.total.map(|total| total.saturating_sub(began.elapsed()));
    let mut bytes: Vec<u8> = Vec::new();
    let mut total = None;
    let mut at = address.to_owned();
    let (mut size, mut hops) = (FIRST, 0);
    // A part came from `at`; and where the package is was looked up again.
    let (mut found, mut again) = (false, false);
    loop {
        let from = bytes.len() as u64;
        if !told(Some(from)) {
            return Err(Halt::Left);
        }
        if total == Some(from) {
            return Ok(bytes);
        }
        let time = left().map_or(limits.part, |left| left.min(limits.part));
        if time.is_zero() {
            return Err(too_long());
        }
        let wanted = total.map_or(size, |total: u64| size.min(total - from));
        let asked = Instant::now();
        let reply = match ask(&Ask { url: &at, part: Some((from, wanted)), time, most: wanted as usize }) {
            Ok(reply) => reply,
            Err(Refused::TooLarge) if from == 0 => return whole(at, ask, left().unwrap_or(WHOLE), limits.bytes, told),
            Err(Refused::TooLarge) => return Err(not_it()),
            Err(Refused::Failed(_)) if asked.elapsed() >= time => {
                // Its time was all that was left, which the next look says.
                if time == limits.part {
                    if wanted <= LEAST {
                        return Err(too_slow());
                    }
                    size = LEAST;
                }
                continue;
            }
            Err(Refused::Failed(reason)) => return Err(failed(reason)),
        };
        match reply.status {
            206 => {
                let (first, last, of) = reply.range.as_deref().and_then(range_of).ok_or_else(not_it)?;
                if of > limits.bytes as u64 {
                    return Err(too_large());
                }
                let end = (from + wanted).min(of);
                if total.is_some_and(|total| total != of) || first != from || last.checked_add(1) != Some(end) || reply.body.len() as u64 != end - from {
                    return Err(not_it());
                }
                bytes.extend_from_slice(&reply.body);
                (total, found) = (Some(of), true);
                let took = asked.elapsed();
                if took < QUICK {
                    size = (size * 2).min(MOST);
                } else if took > LONG {
                    size = (size / 2).max(LEAST);
                }
            }
            // It has no parts, and all of it fits in one.
            200 if from == 0 => (total, bytes) = (Some(reply.body.len() as u64), reply.body),
            // An address that is good for a while is not any more.
            300..=399 | 401 | 403 | 404 | 410 if found && !again => {
                (again, found, hops) = (true, false, 0);
                at = address.to_owned();
            }
            300..=399 if !found => {
                hops += 1;
                if hops == HOPS {
                    return Err(failed("The plugin repository redirected too many times.".into()));
                }
                at = crate::catalog::redirect_url(&at, reply.location.as_deref().unwrap_or(""))
                    .map_err(|_| failed("The catalog redirect is invalid.".into()))?;
            }
            _ => return Err(not_it()),
        }
    }
}

/// Somebody has a package come whole.
static COMING: AtomicBool = AtomicBool::new(false);

/// The turn to. One that was left keeps it until its request ends, so trying
/// again piles up neither threads nor connections.
struct Turn;

impl Turn {
    fn take() -> Option<Self> {
        if COMING.swap(true, Ordering::SeqCst) { None } else { Some(Turn) }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        COMING.store(false, Ordering::SeqCst);
    }
}

fn whole(
    at: String,
    ask: impl Fn(&Ask) -> Result<Reply, Refused> + Send + 'static,
    time: Duration,
    most: usize,
    told: &mut dyn FnMut(Option<u64>) -> bool,
) -> Result<Vec<u8>, Halt> {
    let limit = Instant::now() + time;
    let look = |told: &mut dyn FnMut(Option<u64>) -> bool| match told(None) {
        false => Err(Halt::Left),
        true if Instant::now() >= limit => Err(too_long()),
        true => Ok(()),
    };
    let turn = loop {
        look(told)?;
        if let Some(turn) = Turn::take() {
            break turn;
        }
        std::thread::sleep(LOOK);
    };
    let (tell, answer) = sync_channel(1);
    std::thread::Builder::new().name("chilpa-plugin-download".into()).spawn(move || {
        let reply = ask(&Ask { url: &at, part: None, time: limit.saturating_duration_since(Instant::now()), most });
        // Before it is told, for whoever tries again at once.
        drop(turn);
        let _ = tell.send(reply);
    }).map_err(|error| failed(error.to_string()))?;
    loop {
        look(told)?;
        match answer.recv_timeout(LOOK) {
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Ok(Reply { status: 200, body, .. })) => return Ok(body),
            Ok(Err(Refused::TooLarge)) => return Err(too_large()),
            Ok(Err(Refused::Failed(_))) if Instant::now() >= limit => return Err(too_long()),
            Ok(Err(Refused::Failed(reason))) => return Err(failed(reason)),
            Ok(Ok(_)) | Err(RecvTimeoutError::Disconnected) => return Err(not_it()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex, MutexGuard};

    const MIB: usize = 1024 * 1024;
    const HOME: &str = "https://example.org/one.zip";

    fn package(size: usize) -> Vec<u8> {
        (0..size).map(|at| (at % 251) as u8).collect()
    }

    fn part(of: &[u8], ask: &Ask) -> Reply {
        let (from, count) = ask.part.unwrap();
        let end = (from + count).min(of.len() as u64);
        Reply { status: 206, location: None, range: Some(format!("bytes {from}-{}/{}", end - 1, of.len())), body: of[from as usize..end as usize].to_vec() }
    }

    fn status(status: u16) -> Reply {
        Reply { status, ..Reply::default() }
    }

    fn to(location: &str) -> Reply {
        Reply { status: 302, location: Some(location.into()), ..Reply::default() }
    }

    type Asked = Arc<Mutex<Vec<(String, Option<(u64, u64)>)>>>;

    /// Downloads from a server that answers so, and what it was asked for.
    fn from(answer: impl Fn(usize, &Ask) -> Result<Reply, Refused> + Send + 'static) -> (Result<Vec<u8>, Halt>, Vec<(String, Option<(u64, u64)>)>) {
        let asked = Asked::default();
        let noted = asked.clone();
        let came = download(HOME, move |ask| {
            let turn = {
                let mut noted = noted.lock().unwrap();
                noted.push((ask.url.into(), ask.part));
                noted.len()
            };
            answer(turn, ask)
        }, Limits::package(), &mut |_| true);
        let asked = asked.lock().unwrap().clone();
        (came, asked)
    }

    /// The tests in which a package comes whole take turns.
    fn turns() -> MutexGuard<'static, ()> {
        static TURNS: Mutex<()> = Mutex::new(());
        TURNS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[test]
    fn it_comes_in_parts_that_grow_while_they_are_quick() {
        let whole = package(20 * MIB + 5);
        let served = whole.clone();
        let (came, asked) = from(move |_, ask| Ok(part(&served, ask)));
        assert!(came.unwrap() == whole);
        let sizes: Vec<u64> = asked.iter().map(|(_, part)| part.unwrap().1 / 1024).collect();
        assert_eq!(sizes, [256, 512, 1024, 2048, 4096, 4096, 4096, 4096, 256], "the last is what is left");
    }

    #[test]
    fn where_it_is_is_looked_up_once_and_once_more_when_that_expires() {
        for expired in [401, 403, 404, 410, 302] {
            let whole = package(3 * MIB);
            let served = whole.clone();
            let (came, asked) = from(move |turn, ask| Ok(match (ask.url, turn) {
                (HOME, 1) => to("/one"),
                (HOME, _) => to("https://two.example.org/"),
                ("https://example.org/one", 4..) if expired == 302 => to("/sign-in"),
                ("https://example.org/one", 4..) => status(expired),
                _ => part(&served, ask),
            }));
            assert!(came.unwrap() == whole, "{expired}");
            let homes = asked.iter().filter(|(url, _)| url == HOME).count();
            assert_eq!(homes, 2, "{asked:?}");
        }
        // Once: one that expires again is not looked up for ever.
        let (came, asked) = from(|_, ask| Ok(if ask.part.unwrap().0 == 0 { part(&package(MIB), ask) } else { status(403) }));
        assert_eq!((came, asked.len()), (Err(not_it()), 3));
        // Nor one that was never there.
        let (came, asked) = from(|_, _| Ok(status(404)));
        assert_eq!((came, asked.len()), (Err(not_it()), 1));
        let (came, asked) = from(|_, _| Ok(to("/again")));
        assert_eq!((came, asked.len()), (Err(failed("The plugin repository redirected too many times.".into())), 6));
        let (came, _) = from(|_, _| Ok(to("file:///etc/hostname")));
        assert_eq!(came, Err(failed("The catalog redirect is invalid.".into())));
    }

    #[test]
    fn a_part_that_is_not_the_one_asked_for_is_not_taken() {
        let wrong: [(&str, fn(&mut Reply)); 8] = [
            ("another place", |reply| reply.range = Some("bytes 0-524287/3145728".into())),
            ("another length", |reply| reply.range = Some("bytes 262144-262145/3145728".into())),
            ("another total", |reply| reply.range = Some("bytes 262144-786431/3145729".into())),
            ("no total", |reply| reply.range = Some("bytes 262144-786431/*".into())),
            ("no range", |reply| reply.range = None),
            ("nonsense", |reply| reply.range = Some(format!("bytes 262144-{}/3145728", u64::MAX))),
            ("a short body", |reply| { reply.body.pop(); }),
            ("everything", |reply| reply.status = 200),
        ];
        for (what, change) in wrong {
            let (came, asked) = from(move |turn, ask| {
                let mut reply = part(&package(3 * MIB), ask);
                if turn == 2 { change(&mut reply); }
                Ok(reply)
            });
            assert_eq!((came, asked.len()), (Err(not_it()), 2), "{what}");
        }
        let (came, _) = from(|turn, ask| if turn == 2 { Err(Refused::TooLarge) } else { Ok(part(&package(3 * MIB), ask)) });
        assert_eq!(came, Err(not_it()));
    }

    #[test]
    fn one_larger_than_a_package_may_be_is_not_read() {
        let (came, asked) = from(|_, ask| Ok(Reply { range: Some(format!("bytes 0-262143/{}", MAX_PACKAGE_BYTES + 1)), ..part(&package(MIB), ask) }));
        assert_eq!((came, asked.len()), (Err(too_large()), 1));
        let _turn = turns();
        let (came, asked) = from(|_, _| Err(Refused::TooLarge));
        assert_eq!((came, asked[1].1), (Err(too_large()), None));
    }

    #[test]
    fn a_server_without_parts_gives_it_whole() {
        let (came, asked) = from(|_, _| Ok(Reply { status: 200, body: package(9), ..Reply::default() }));
        assert_eq!((came, asked.len()), (Ok(package(9)), 1), "small enough to come at once");

        let _turn = turns();
        let mut shares = Vec::new();
        let large = |ask: &Ask| if ask.part.is_some() { Err(Refused::TooLarge) } else {
            std::thread::sleep(Duration::from_millis(150));
            Ok(Reply { status: 200, body: package(ask.most.min(MIB)), ..Reply::default() })
        };
        let came = download(HOME, large, Limits::package(), &mut |come| { shares.push(come); true });
        assert!(came.unwrap() == package(MIB));
        assert_eq!((shares[0], shares.last()), (Some(0), Some(&None)), "how much has come is not known");
    }

    #[test]
    fn whoever_leaves_one_that_comes_whole_does_not_wait_and_the_next_waits_for_its_turn() {
        let _turn = turns();
        let now = Arc::new(Mutex::new((0, 0)));
        let try_it = |patience: Duration| {
            let now = now.clone();
            let began = Instant::now();
            download(HOME, move |ask| {
                if ask.part.is_some() { return Err(Refused::TooLarge); }
                {
                    let mut now = now.lock().unwrap();
                    now.0 += 1;
                    now.1 = now.1.max(now.0);
                }
                std::thread::sleep(Duration::from_millis(900));
                now.lock().unwrap().0 -= 1;
                Ok(Reply { status: 200, body: vec![1], ..Reply::default() })
            }, Limits::package(), &mut |_| began.elapsed() < patience)
        };
        let began = Instant::now();
        for _ in 0..3 {
            assert_eq!(try_it(Duration::from_millis(50)), Err(Halt::Left));
        }
        assert!(began.elapsed() < Duration::from_millis(800), "{:?}", began.elapsed());
        assert_eq!(try_it(Duration::from_secs(20)), Ok(vec![1]));
        assert_eq!(*now.lock().unwrap(), (0, 1), "one at a time");
    }

    #[test]
    fn it_can_be_left_between_two_parts() {
        let asked = Arc::new(Mutex::new(0));
        let noted = asked.clone();
        let left = download(HOME, move |ask| {
            *noted.lock().unwrap() += 1;
            Ok(part(&package(9 * MIB), ask))
        }, Limits::package(), &mut |come| come == Some(0));
        assert_eq!((left, *asked.lock().unwrap()), (Err(Halt::Left), 1));
    }

    /// Answers `bytes` a second, and fails when that is not enough in time.
    fn slowly(bytes: u64) -> impl Fn(&Ask) -> Result<Reply, Refused> + Send + 'static {
        move |ask| {
            let needs = Duration::from_secs_f64(ask.part.unwrap().1 as f64 / bytes as f64);
            std::thread::sleep(needs.min(ask.time));
            if needs > ask.time { Err(Refused::Failed("the server took too long to answer".into())) } else { Ok(part(&package(MIB), ask)) }
        }
    }

    #[test]
    fn one_that_hardly_moves_is_given_up_and_says_so() {
        let limits = |total: Option<u64>| Limits { part: Duration::from_millis(300), total: total.map(Duration::from_millis), ..Limits::package() };
        // Too slow for the first part and not for the smallest.
        assert!(download(HOME, slowly(500 * 1024), limits(None), &mut |_| true).unwrap() == package(MIB));
        let began = Instant::now();
        assert_eq!(download(HOME, slowly(300 * 1024), limits(None), &mut |_| true), Err(too_slow()));
        assert!((600..1_500).contains(&began.elapsed().as_millis()), "{:?}", began.elapsed());
        let began = Instant::now();
        assert_eq!(download(HOME, slowly(500 * 1024), limits(Some(1_000)), &mut |_| true), Err(too_long()));
        assert!((1_000..1_600).contains(&began.elapsed().as_millis()), "{:?}", began.elapsed());
    }

    #[test]
    fn why_it_could_not_be_asked_for_is_said() {
        let (came, asked) = from(|_, _| Err(Refused::Failed("no such host".into())));
        assert_eq!((came, asked.len()), (Err(failed("no such host".into())), 1));
    }
}
