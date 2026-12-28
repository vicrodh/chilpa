//! Portraits of artists, found by their identity: a freely licensed one,
//! or the one fanart.tv has, through Chilpa's proxy.
//!
//! Visible portraits share two workers and a queue of at most 32 jobs.
//! Each mounted image owns a cancellation handle; there is no polling.
//! Network, disk and policy are the host's.
mod cache;
mod sweep;
pub use cache::Before;
pub use sweep::{Progress, Sweep};
use chilpa_meta::{fanart, portrait::{self, Portrait}, text::is_uuid, Http, Net, Reply};
use std::sync::{Arc, Mutex, Condvar, atomic::{AtomicBool, Ordering}};
use std::time::Duration;

#[derive(Default)]
pub struct PortraitImage { pub path: String, pub info: Portrait, pub outcome: Outcome }

/// Why there is a picture, or none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Outcome {
    Found,
    /// Nobody has one.
    #[default]
    Missing,
    /// A service did not answer.
    Silent,
    /// The listener does not let the services be asked.
    Off,
}

pub struct PortraitRequest(Arc<AtomicBool>);
impl Drop for PortraitRequest { fn drop(&mut self) { self.0.store(false, Ordering::Release); } }

/// What the application lends: its network, its picture cache, its policy.
pub trait Host: Send + Sync + 'static {
    /// Whether MusicBrainz and what it links to may be asked now.
    fn allowed(&self) -> bool;
    /// Whether Chilpa's proxy may be asked now.
    fn proxied(&self) -> bool;
    fn http(&self) -> Box<dyn Http>;
    /// The picture at that address if it is on disk already.
    fn kept(&self, address: &str) -> Option<String>;
    /// Downloads it into the cache, from one of `domains` only.
    fn keep(&self, address: &str, domains: &[String]) -> Option<String>;
    /// How long a sweep rests after each person, how long when the services
    /// stop answering, and how many of those rests in a row it takes.
    fn rests(&self) -> (Duration, Duration, usize) { (Duration::from_millis(1_500), Duration::from_secs(605), 6) }
    /// Where the index of identities lives.
    fn index(&self) -> std::path::PathBuf;
    /// Whether what is found stays known, instead of being asked again.
    fn lasting(&self) -> bool { false }
    /// What an index before this one says of a key this one does not know.
    fn known(&self, _key: &str) -> Option<Option<Portrait>> { None }
    /// A picture kept elsewhere for that person, which goes before any other.
    fn held(&self, _name: &str, _id: &str) -> Option<PortraitImage> { None }
    /// Told of each picture found, on the thread that found it.
    fn settled(&self, _name: &str, _image: &PortraitImage) {}
    /// Whose picture it is and where. An artist's, unless the host looks for
    /// something else.
    fn find(&self, search: &Search) -> (Option<Portrait>, Answer) { artist(search) }
}

/// What a worker is looking for, and what it may use.
pub struct Search<'a> {
    pub name: &'a str,
    /// Its MusicBrainz identity, or nothing.
    pub id: &'a str,
    pub http: &'a dyn Http,
    /// Whether Chilpa's proxy may be asked.
    pub proxied: bool,
    /// Says that nobody waits any more.
    pub stopped: &'a dyn Fn() -> bool,
}

/// How far a request goes for a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// The services are asked for what is not known yet.
    Asked,
    /// The listener asked for it: a "none" that is kept is asked again.
    Again,
}

struct Job {
    name: String, id: String, alive: Arc<AtomicBool>, reach: Reach,
    done: Box<dyn FnOnce(PortraitImage) + Send>,
}
impl Job {
    fn wanted(&self) -> bool { self.alive.load(Ordering::Acquire) }
    fn key(&self) -> String { format!("{}:{}", self.id, self.name.trim().to_lowercase()) }
}

struct Network<'a> { alive: Arc<AtomicBool>, host: &'a dyn Host, http: Box<dyn Http> }
impl Http for Network<'_> {
    fn get(&self, url: &str, accept: &str, timeout: Duration, max_bytes: usize) -> Result<Reply, String> {
        if !self.alive.load(Ordering::Acquire) || !self.host.allowed() { return Err("portrait request cancelled".into()); }
        self.http.get(url, accept, timeout, max_bytes)
    }
}

/// How far an answer goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Every place said what it has.
    Known,
    /// One place was not asked, or does not list portraits yet: the answer
    /// is kept for a short time.
    Partial,
    /// One place did not answer.
    Silent,
}

/// Who the artist is, the free portrait of that identity and, without one,
/// the picture the proxy lists.
fn artist(&Search { name, id, http, proxied, stopped }: &Search) -> (Option<Portrait>, Answer) {
    let net = Net::musicbrainz(http);
    let id = if is_uuid(id) { Ok(Some(id.to_ascii_lowercase())) } else { portrait::identify(&net, name, stopped) };
    let id = match id { Ok(Some(id)) => id, Ok(None) => return (None, Answer::Known), Err(_) => return (None, Answer::Silent) };
    let free = portrait::lookup(&net, &id, stopped);
    let otherwise = if free.is_err() { Answer::Silent } else { Answer::Known };
    if let Ok(Some(info)) = free { return (Some(info), Answer::Known); }
    // With the proxy off nobody failed to answer, and it can be turned on.
    if stopped() || !proxied { return (None, if otherwise == Answer::Known { Answer::Partial } else { otherwise }); }
    match fanart::pictures(&Net::proxy(http), &id) {
        Ok(fanart::Pictures { portraits: None, .. }) => (None, Answer::Partial),
        Ok(found) => (found.portraits.into_iter().flatten().next().map(|image| Portrait {
            page: format!("https://fanart.tv/artist/{id}"), credit: "fanart.tv".into(), mbid: id, image, ..Default::default()
        }), otherwise),
        Err(()) => (None, Answer::Silent),
    }
}

/// The portrait of a job, and whether nobody could say now.
fn resolve(job: &Job, host: &dyn Host, cache: &cache::Cache) -> (PortraitImage, bool) {
    if let Some(held) = host.held(&job.name, &job.id) { return (held, false); }
    let key = job.key();
    let cached = known(&key, host, cache).filter(|info| info.is_some() || job.reach != Reach::Again || !host.allowed());
    let mut busy = false;
    let info = match cached {
        Some(info) => info,
        None if host.allowed() => {
            let http = Network { alive: job.alive.clone(), host, http: host.http() };
            let (info, answer) = host.find(&Search { name: &job.name, id: &job.id, http: &http, proxied: host.proxied(), stopped: &|| !job.wanted() });
            if !job.wanted() || !host.allowed() { return (PortraitImage::default(), true); }
            cache.put(&key, info.as_ref(), answer != Answer::Known);
            busy = answer == Answer::Silent && info.is_none();
            info
        }
        None => None,
    };
    let Some(info) = info else { return (PortraitImage::default(), busy); };
    if !job.wanted() { return (PortraitImage::default(), true); }
    let path = host.kept(&info.image).or_else(|| {
        host.allowed().then(|| host.keep(&info.image,
            &["upload.wikimedia.org".into(),"thumb.wikimedia.org".into(),fanart::DOMAIN.into()])).flatten()
    }).unwrap_or_default();
    let silent = path.is_empty();
    let image = PortraitImage { path, info, outcome: Outcome::Missing };
    if !silent { host.settled(&job.name, &image); }
    (image, silent)
}

/// What is known of `key` without asking anybody.
fn known(key: &str, host: &dyn Host, cache: &cache::Cache) -> Option<Option<Portrait>> {
    cache.get(key, !host.allowed()).or_else(|| {
        let before = host.known(key)?;
        // An absence may have been kept there for a few minutes only.
        if before.is_some() { cache.put(key, before.as_ref(), false); }
        Some(before)
    })
}

fn key_of(name: &str) -> String { format!(":{}", name.trim().to_lowercase()) }

struct Queue { jobs:Mutex<std::collections::VecDeque<Job>>, ready:Condvar }

/// The two workers and what waits for them.
pub struct Portraits { queue: Arc<Queue>, lent: Arc<Lent> }
type Lent = (Box<dyn Host>, cache::Cache);

impl Portraits {
    pub fn new(host: Box<dyn Host>) -> Self {
        let cache = cache::Cache::new(host.index(), host.lasting());
        let lent = Arc::new((host, cache));
        let queue = Arc::new(Queue { jobs:Mutex::new(std::collections::VecDeque::new()), ready:Condvar::new() });
        for index in 0..2 {
            let (queue, lent) = (queue.clone(), lent.clone());
            let _ = std::thread::Builder::new().name(format!("chilpa-portraits-{index}")).spawn(move || loop {
                let job = {
                    let mut jobs = queue.jobs.lock().unwrap_or_else(|error| error.into_inner());
                    while jobs.is_empty() { jobs = queue.ready.wait(jobs).unwrap_or_else(|error| error.into_inner()); }
                    jobs.pop_front().unwrap()
                };
                if !job.alive.load(Ordering::Acquire) { continue; }
                let (mut result, silent) = resolve(&job, lent.0.as_ref(), &lent.1);
                result.outcome = if !result.path.is_empty() { Outcome::Found } else if !lent.0.allowed() { Outcome::Off }
                    else if silent { Outcome::Silent } else { Outcome::Missing };
                if job.alive.load(Ordering::Acquire) { (job.done)(result); }
            });
        }
        Self { queue, lent }
    }

    /// The MusicBrainz artist an earlier search found under that name alone,
    /// from the index only.
    pub fn identity(&self, name: &str) -> Option<String> {
        let info = self.lent.1.get(&key_of(name), true)??;
        is_uuid(&info.mbid).then_some(info.mbid)
    }

    /// What the index says of a key: nothing, that there is none, or which.
    pub fn known(&self, key: &str) -> Option<Option<Portrait>> { self.lent.1.get(key, false) }

    /// The picture kept for a name, without asking anybody; none when `id`
    /// says it is somebody else.
    pub fn held(&self, name: &str, id: &str) -> Option<PortraitImage> {
        let info = self.lent.1.get(&key_of(name), true)??;
        if !id.is_empty() && !info.mbid.eq_ignore_ascii_case(id) { return None; }
        Some(PortraitImage { path: self.lent.0.kept(&info.image)?, info, outcome: Outcome::Found })
    }

    /// Keeps a picture found elsewhere as the one of that name.
    pub fn remember(&self, name: &str, info: &Portrait) {
        if self.lent.0.kept(&info.image).is_some() { self.lent.1.put(&key_of(name), Some(info), false); }
    }

    /// Asks for the portrait of an artist, as far as `reach` goes; `None` when
    /// the queue is full.
    pub fn request(&self, name: &str, id: &str, reach: Reach, done: impl FnOnce(PortraitImage) + Send + 'static) -> Option<PortraitRequest> {
        if name.trim().is_empty() || name.len() > 512 || id.len() > 36 { return None; }
        let alive = Arc::new(AtomicBool::new(true));
        let job = Job { name:name.trim().into(), id:id.into(), alive:alive.clone(), reach, done:Box::new(done) };
        push(&self.queue, job).then(|| PortraitRequest(alive))
    }
}

fn push(queue: &Queue, job: Job) -> bool {
    let mut jobs = queue.jobs.lock().unwrap_or_else(|error| error.into_inner());
    jobs.retain(|job| job.alive.load(Ordering::Acquire));
    if jobs.len() == 32 { return false; }
    jobs.push_back(job);
    queue.ready.notify_one();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portrait_queue_is_bounded_and_cancelled_rows_leave_room_for_the_new_viewport() {
        let queue = Queue { jobs:Mutex::new(std::collections::VecDeque::new()),ready:Condvar::new() };
        let job = || {
            let alive = Arc::new(AtomicBool::new(true));
            (Job { name:"Artist".into(),id:String::new(),alive:alive.clone(),reach:Reach::Asked,done:Box::new(|_| panic!("no worker in this test")) },PortraitRequest(alive))
        };
        let mut handles = Vec::new();
        for _ in 0..32 { let (job,handle) = job(); assert!(push(&queue,job)); handles.push(handle); }
        let (overflow,_) = job();
        assert!(!push(&queue,overflow));
        drop(handles);
        let (next,handle) = job();
        assert!(push(&queue,next));
        assert_eq!(queue.jobs.lock().unwrap().len(),1);
        drop(handle);
        assert!(!queue.jobs.lock().unwrap()[0].alive.load(Ordering::Acquire));
    }

    fn asked_for(reach: Reach) -> Job {
        Job { name: "Artist".into(), id: ID.into(), alive: Arc::new(AtomicBool::new(true)), reach, done: Box::new(|_| {}) }
    }
    const ID: &str = "ca891d65-d9b0-4258-89f7-e6ba29d83767";
    /// MusicBrainz knows the artist and no free portrait of them.
    struct Fake { proxied: bool, lists: bool, folder: std::path::PathBuf, asked: Arc<Mutex<Vec<String>>> }
    struct Wire(Arc<Mutex<Vec<String>>>, bool);
    impl Http for Wire {
        fn get(&self, url: &str, _: &str, _: Duration, _: usize) -> Result<Reply, String> {
            self.0.lock().unwrap().push(url.into());
            let body = if url.starts_with(fanart::PROXY) && !self.1 { r#"{"backgrounds":[]}"# } else if url.starts_with(fanart::PROXY) {
                r#"{"backgrounds":[{"url":"https://assets.fanart.tv/wide.jpg"}],"portraits":[{"url":"https://assets.fanart.tv/face.jpg"}]}"#
            } else { r#"{"relations":[]}"# };
            Ok(Reply { status: 200, headers: Default::default(), body: body.into() })
        }
    }
    impl Host for Fake {
        fn allowed(&self) -> bool { true }
        fn proxied(&self) -> bool { self.proxied }
        fn http(&self) -> Box<dyn Http> { Box::new(Wire(self.asked.clone(), self.lists)) }
        fn kept(&self, _: &str) -> Option<String> { None }
        fn keep(&self, address: &str, domains: &[String]) -> Option<String> {
            domains.contains(&fanart::DOMAIN.to_string()).then(|| address.into())
        }
        fn index(&self) -> std::path::PathBuf { self.folder.join("portraits.db") }
    }
    fn found(proxied: bool) -> (PortraitImage, Vec<String>, Vec<String>) {
        let (image, first, second, _, _) = told(proxied, true);
        (image, first, second)
    }
    /// The picture, what the first and the second time asked, whether nobody
    /// answered, and whether the answer is still kept in an hour.
    fn told(proxied: bool, lists: bool) -> (PortraitImage, Vec<String>, Vec<String>, bool, bool) {
        let folder = tempfile::tempdir().unwrap();
        let host = Fake { proxied, lists, folder: folder.path().into(), asked: Arc::default() };
        let cache = cache::Cache::new(host.index(), false);
        let job = asked_for(Reach::Asked);
        let (image, silent) = resolve(&job, &host, &cache);
        let first = std::mem::take(&mut *host.asked.lock().unwrap());
        resolve(&job, &host, &cache);
        let second = host.asked.lock().unwrap().clone();
        let lasts = cache.at(&format!("{ID}:artist"), false, cache::now() + 3600).is_some();
        (image, first, second, silent, lasts)
    }
    #[test]
    fn who_an_artist_is_stays_known_without_asking() {
        let folder = tempfile::tempdir().unwrap();
        let host = Fake { proxied: true, lists: true, folder: folder.path().into(), asked: Arc::default() };
        let asked = host.asked.clone();
        cache::Cache::new(host.index(), false).put(":opeth", Some(&Portrait { mbid: ID.into(), ..Default::default() }), false);
        let portraits = Portraits::new(Box::new(host));
        assert_eq!(portraits.identity(" Opeth ").as_deref(), Some(ID));
        assert_eq!(portraits.identity("Katatonia"), None);
        assert!(asked.lock().unwrap().is_empty());
    }
    #[test]
    fn a_proxy_that_is_off_or_older_is_no_outage_and_its_none_is_not_kept_for_long() {
        for (proxied, lists) in [(false, true), (true, false)] {
            let (image, _, _, silent, lasts) = told(proxied, lists);
            assert_eq!((image.path.as_str(), silent, lasts), ("", false, false), "proxied {proxied}, lists {lists}");
        }
        assert!(told(true, true).4);
    }
    #[test]
    fn an_artist_without_a_free_portrait_shows_the_one_the_proxy_lists() {
        let (image, first, second) = found(true);
        assert_eq!(image.path, "https://assets.fanart.tv/face.jpg");
        assert_eq!((image.info.credit.as_str(), image.info.page.as_str()), ("fanart.tv", format!("https://fanart.tv/artist/{ID}").as_str()));
        assert_eq!(first.len(), 2, "the identity's links and the proxy");
        assert!(second.is_empty(), "the answer is kept");
    }
    #[test]
    fn asked_for_by_the_listener_a_kept_none_is_looked_for_again() {
        let folder = tempfile::tempdir().unwrap();
        let host = Fake { proxied: true, lists: true, folder: folder.path().into(), asked: Arc::default() };
        let cache = cache::Cache::new(host.index(), false);
        cache.put(&asked_for(Reach::Asked).key(), None, false);
        assert_eq!(resolve(&asked_for(Reach::Asked), &host, &cache).0.path, "");
        assert_eq!(resolve(&asked_for(Reach::Again), &host, &cache).0.path, "https://assets.fanart.tv/face.jpg");
        assert_eq!(resolve(&asked_for(Reach::Asked), &host, &cache).0.path, "https://assets.fanart.tv/face.jpg", "and it is kept");
    }
    #[test]
    fn an_absence_of_another_index_is_not_kept_as_one_s_own() {
        struct Later(Fake, Option<Portrait>);
        impl Host for Later {
            fn allowed(&self) -> bool { true }
            fn proxied(&self) -> bool { true }
            fn http(&self) -> Box<dyn Http> { self.0.http() }
            fn kept(&self, _: &str) -> Option<String> { None }
            fn keep(&self, _: &str, _: &[String]) -> Option<String> { None }
            fn index(&self) -> std::path::PathBuf { self.0.index() }
            fn known(&self, _: &str) -> Option<Option<Portrait>> { Some(self.1.clone()) }
        }
        for before in [None, Some(Portrait::default())] {
            let folder = tempfile::tempdir().unwrap();
            let host = Later(Fake { proxied: true, lists: true, folder: folder.path().into(), asked: Arc::default() }, before.clone());
            let cache = cache::Cache::new(host.index(), true);
            assert_eq!(known("artist", &host, &cache).map(|info| info.is_some()), Some(before.is_some()));
            assert_eq!(cache.get("artist", false).is_some(), before.is_some());
        }
    }
    #[test]
    fn a_proxy_that_is_off_is_not_asked() {
        let (image, first, _) = found(false);
        assert_eq!(image.path, "");
        assert!(first.iter().all(|url| !url.starts_with(fanart::PROXY)));
    }
}
