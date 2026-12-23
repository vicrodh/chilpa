//! Telling the library which plugins are on.
use std::{sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, time::Duration};

/// Each plugin by its id, and whether it is on.
pub type States = Vec<(String, bool)>;
type Read<H> = Box<dyn Fn(&H) -> Option<States> + Send + Sync>;
type Keep = Box<dyn Fn(&States) -> Result<bool, String> + Send + Sync>;

/// The library's mark can be refused while a scan holds it. What was refused
/// is told again until it is taken, always with the switches as they are then.
pub struct Teller<H> {
    /// Held from reading the switches to keeping them, so that an older
    /// answer never lands last.
    turn: Mutex<()>,
    /// Someone is already telling it again.
    again: AtomicBool,
    pause: Duration,
    read: Read<H>,
    /// Says whether the library changed.
    keep: Keep,
    /// The library changed after the command that asked for it had ended.
    changed: Arc<AtomicBool>,
}

impl<H: Send + Sync + 'static> Teller<H> {
    pub fn new(changed: Arc<AtomicBool>, pause: Duration, read: impl Fn(&H) -> Option<States> + Send + Sync + 'static,
        keep: impl Fn(&States) -> Result<bool, String> + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { turn: Mutex::new(()), again: AtomicBool::new(false), pause, read: Box::new(read), keep: Box::new(keep), changed })
    }

    fn once(&self, host: &H, first: impl FnOnce(&States)) -> Result<bool, String> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let Some(states) = (self.read)(host) else { return Ok(false) };
        first(&states);
        (self.keep)(&states)
    }

    /// Which plugins are on now: for `first`, at once, and for the library,
    /// which may take seconds to answer.
    pub fn tell(self: &Arc<Self>, host: &Arc<H>, first: impl FnOnce(&States)) {
        if let Err(error) = self.once(host, first) {
            eprintln!("plugins: the library was not told which are on, it is told again: {error}");
            self.until_kept(host);
        }
    }

    /// Tells the library alone, away from the caller, until it is kept or the
    /// host is gone.
    pub fn until_kept(self: &Arc<Self>, host: &Arc<H>) {
        if self.again.swap(true, Ordering::AcqRel) { return; }
        let (teller, host) = (self.clone(), Arc::downgrade(host));
        let started = std::thread::Builder::new().name("chilpa-plugin-on".into()).spawn(move || {
            while let Some(host) = host.upgrade() {
                // Before trying: a switch turned after this reads its own.
                teller.again.store(false, Ordering::Release);
                match teller.once(&host, |_| {}) {
                    Ok(changed) => { if changed { teller.changed.store(true, Ordering::Release); } return; }
                    Err(_) if teller.again.swap(true, Ordering::AcqRel) => return,
                    Err(_) => {}
                }
                drop(host);
                std::thread::sleep(teller.pause);
            }
        });
        if started.is_err() { self.again.store(false, Ordering::Release); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::atomic::AtomicUsize, time::Instant};

    fn wait(what: &str, ready: impl Fn() -> bool) {
        let until = Instant::now() + Duration::from_secs(20);
        while !ready() { assert!(Instant::now() < until, "{what}"); std::thread::sleep(Duration::from_millis(5)); }
    }

    #[test]
    fn a_mark_the_library_refused_is_told_again_until_it_is_kept() {
        let host = Arc::new(Mutex::new(vec![("guest".to_string(), false)]));
        let (changed, tries) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
        let (busy, kept) = (Arc::new(AtomicBool::new(true)), Arc::new(Mutex::new(States::new())));
        let (count, scanning, library) = (tries.clone(), busy.clone(), kept.clone());
        let teller = Teller::new(changed.clone(), Duration::from_millis(5), |host: &Mutex<States>| Some(host.lock().unwrap().clone()), move |states| {
            count.fetch_add(1, Ordering::AcqRel);
            if scanning.load(Ordering::Acquire) { return Err("database is locked".into()); }
            library.lock().unwrap().clone_from(states);
            Ok(true)
        });
        let mut first = States::new();
        teller.tell(&host, |states| first.clone_from(states));
        assert_eq!(first, [("guest".to_string(), false)], "said at once, whatever the library answers");
        wait("it was told once and forgotten", || tries.load(Ordering::Acquire) > 3);
        assert!(!changed.load(Ordering::Acquire), "nothing changed yet");
        // Turned on while the library is still busy: that is what it hears.
        host.lock().unwrap()[0].1 = true;
        let seen = tries.load(Ordering::Acquire);
        wait("it stopped trying", || tries.load(Ordering::Acquire) > seen + 1);
        busy.store(false, Ordering::Release);
        wait("the lists were never told to read again", || changed.load(Ordering::Acquire));
        assert_eq!(*kept.lock().unwrap(), [("guest".to_string(), true)]);
        let last = tries.load(Ordering::Acquire);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(tries.load(Ordering::Acquire), last, "kept, it is left alone");
        // The next refusal starts over, and it ends with the host.
        busy.store(true, Ordering::Release);
        teller.tell(&host, |_| {});
        drop(host);
        wait("it outlived the plugins", || Arc::strong_count(&teller) == 1);
    }
}
